//! Backups: one SQLite file that holds a copy of the history and, in the
//! table `backup`, the settings and when and by which version it was made.

use std::path::{Path, PathBuf};

use clipcraft_core::{EntryKind, EntryState, RestoreChange, RestorePlan, RestoreSummary, Retention, limit_label, plan_restore};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};

use crate::{Result, SCHEMA_VERSION, Store, StoreError};

/// What a backup holds besides the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    /// Unix seconds.
    pub made_at: i64,
    pub app_version: String,
    /// The text of the settings file.
    pub settings: String,
    pub theme: String,
}

/// A backup file that was checked and can be restored.
pub struct Backup {
    db: Connection,
    pub path: PathBuf,
    pub info: BackupInfo,
}

impl Backup {
    /// Opens and checks a backup without changing the file.
    pub fn open(path: &Path) -> Result<Backup> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        // The file may come from anywhere: run no code its schema may hold.
        db.pragma_update(None, "trusted_schema", false)?;
        let tables = "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name IN ('entries', 'backup')";
        match db.query_row(tables, [], |row| row.get::<_, i64>(0)) {
            Ok(2) => {}
            Ok(_) => return Err(StoreError::NotABackup),
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::NotADatabase) => return Err(StoreError::NotABackup),
            Err(e) => return Err(e.into()),
        }
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::NewerBackup);
        }
        let check: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if check != "ok" {
            return Err(StoreError::DamagedBackup);
        }
        let value = |key: &str| -> Result<String> {
            let value = db.query_row("SELECT value FROM backup WHERE key = ?1", [key], |row| row.get(0)).optional()?;
            value.ok_or(StoreError::DamagedBackup)
        };
        let info = BackupInfo {
            made_at: value("made_at")?.parse().map_err(|_| StoreError::DamagedBackup)?,
            app_version: value("app_version")?,
            settings: value("settings")?,
            theme: value("theme")?,
        };
        Ok(Backup { db, path: path.to_owned(), info })
    }
}

impl Store {
    /// Writes the whole history and `info` to one file. A file already at
    /// `path` is replaced only once the backup is complete. Returns how many
    /// entries it holds.
    pub fn back_up(&self, path: &Path, info: &BackupInfo) -> Result<usize> {
        let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
        if self.db.path().is_some_and(|own| same(Path::new(own), path)) {
            return Err(StoreError::OwnHistory);
        }
        let mut part = path.as_os_str().to_owned();
        part.push(format!(".{}.part", std::process::id()));
        let part = PathBuf::from(part);
        let written = self.write_backup(&part, info).and_then(|count| {
            std::fs::rename(&part, path)?;
            Ok(count)
        });
        if written.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        written
    }

    fn write_backup(&self, path: &Path, info: &BackupInfo) -> Result<usize> {
        let name = path.to_str().ok_or(StoreError::BadPath)?;
        self.db.execute("VACUUM INTO ?1", [name])?;
        let db = Connection::open(path)?;
        db.execute_batch("BEGIN; CREATE TABLE backup (key TEXT PRIMARY KEY, value TEXT NOT NULL)")?;
        let made_at = info.made_at.to_string();
        for (key, value) in [
            ("made_at", &made_at),
            ("app_version", &info.app_version),
            ("settings", &info.settings),
            ("theme", &info.theme),
        ] {
            db.execute("INSERT INTO backup (key, value) VALUES (?1, ?2)", [key, value])?;
        }
        db.execute_batch("COMMIT")?;
        let count: i64 = db.query_row("SELECT count(*) FROM entries", [], |row| row.get(0))?;
        db.close().map_err(|(_, e)| e)?;
        Ok(usize::try_from(count).unwrap_or_default())
    }

    /// What [`Store::restore`] would do now. Changes nothing.
    pub fn plan_restore(&self, backup: &Backup, retention: &Retention, now: i64) -> Result<RestorePlan> {
        Ok(plan_restore(&states(&self.db)?, &states(&backup.db)?, retention, now))
    }

    /// Adds what the backup holds to the history, all of it or, on an error,
    /// nothing.
    pub fn restore(&self, backup: &Backup, retention: &Retention, now: i64) -> Result<RestoreSummary> {
        let transaction = self.db.unchecked_transaction()?;
        let plan = self.plan_restore(backup, retention, now)?;
        for change in &plan.changes {
            match change {
                RestoreChange::Add { backup_id, used_at } => self.add_from(backup, *backup_id, *used_at)?,
                RestoreChange::Update { id, pinned, label } => {
                    self.set_pinned(*id, *pinned)?;
                    self.set_label(*id, label.as_deref())?;
                }
            }
        }
        transaction.commit()?;
        Ok(plan.summary)
    }

    fn add_from(&self, backup: &Backup, id: i64, used_at: i64) -> Result<()> {
        let mut statement = backup.db.prepare_cached(
            "SELECT kind, text, label, pinned, hash, created_at, width, height, png, thumb, html FROM entries WHERE id = ?1",
        )?;
        let mut rows = statement.query([id])?;
        let row = rows.next()?.ok_or(StoreError::DamagedBackup)?;
        let kind = EntryKind::from_code(row.get(0)?).ok_or(StoreError::DamagedBackup)?;
        let size: (Option<u32>, Option<u32>) = (row.get(6)?, row.get(7)?);
        let (png, thumb): (Option<Vec<u8>>, Option<Vec<u8>>) = (row.get(8)?, row.get(9)?);
        let complete = size.0.is_some() && size.1.is_some() && png.is_some() && thumb.is_some();
        if kind == EntryKind::Image && !complete {
            return Err(StoreError::DamagedBackup);
        }
        self.db.execute(
            "INSERT INTO entries (kind, text, label, pinned, hash, created_at, used_at, width, height, png, thumb, html)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                kind.code(),
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?.as_deref().and_then(clean_label),
                row.get::<_, bool>(3)?,
                row.get::<_, Vec<u8>>(4)?,
                row.get::<_, i64>(5)?,
                used_at,
                size.0,
                size.1,
                png,
                thumb,
                row.get::<_, Option<String>>(10)?,
            ],
        )?;
        Ok(())
    }

    /// The day in the computer's time zone, as "2026-01-31".
    pub fn local_date(&self, unix_secs: i64) -> Result<String> {
        let sql = "SELECT coalesce(strftime('%Y-%m-%d', ?1, 'unixepoch', 'localtime'), '')";
        Ok(self.db.query_row(sql, [unix_secs], |row| row.get(0))?)
    }
}

/// The label as [`Store::set_label`] keeps it.
fn clean_label(label: &str) -> Option<&str> {
    Some(limit_label(label.trim()).trim_end()).filter(|label| !label.is_empty())
}

fn states(db: &Connection) -> Result<Vec<EntryState>> {
    let sql = "SELECT id, hash, pinned, label, used_at, coalesce(length(png), 0) FROM entries ORDER BY used_at DESC, id DESC";
    let mut statement = db.prepare(sql)?;
    let rows = statement.query_map([], |row| {
        Ok(EntryState {
            id: row.get(0)?,
            hash: row.get(1)?,
            pinned: row.get(2)?,
            label: row.get::<_, Option<String>>(3)?.as_deref().and_then(clean_label).map(str::to_owned),
            used_at: row.get(4)?,
            image_bytes: row.get::<_, i64>(5)?.max(0).unsigned_abs(),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use clipcraft_core::{Captured, Entry, RestoreSummary, Retention, RgbaImage};

    use super::{Backup, BackupInfo};
    use crate::{Store, StoreError};

    const DAY: i64 = 24 * 60 * 60;
    const NOW: i64 = 1000 * DAY;

    /// A folder of the test's own.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("clipcraft-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }

        fn files(&self) -> Vec<String> {
            let names = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
            names.collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn info() -> BackupInfo {
        BackupInfo { made_at: NOW, app_version: "0.3.0".into(), settings: "win_v = true\n".into(), theme: "paper".into() }
    }

    fn picture() -> Captured {
        Captured::Image(RgbaImage { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 128] })
    }

    /// Text, formatted text, a colour and an image, some pinned or labelled.
    fn filled() -> Store {
        let store = Store::open_in_memory().unwrap();
        let rich = Captured::Rich { text: "bold".into(), html: "<b>bold</b>".into() };
        let contents = [Captured::Text("Xin chào".into()), rich, Captured::Text("#FF6842".into()), picture()];
        let ids: Vec<i64> = (0..).zip(&contents).map(|(i, content)| store.record(content, NOW - 100 + i).unwrap()).collect();
        store.set_pinned(ids[1], true).unwrap();
        store.set_label(ids[1], Some("Đậm")).unwrap();
        store.set_pinned(ids[3], true).unwrap();
        store
    }

    /// Everything about the entries except their ids.
    fn contents(store: &Store) -> Vec<(Entry, Option<Captured>, Option<Vec<u8>>)> {
        let entries = store.list().unwrap().into_iter();
        entries.map(|e| (Entry { id: 0, ..e.clone() }, store.content(e.id).unwrap(), store.thumbnail(e.id).unwrap())).collect()
    }

    fn restore(store: &Store, backup: &Backup) -> RestoreSummary {
        let before = contents(store);
        let planned = store.plan_restore(backup, &Retention::default(), NOW).unwrap().summary;
        assert_eq!(contents(store), before, "planning changes nothing");
        assert_eq!(store.restore(backup, &Retention::default(), NOW).unwrap(), planned, "does what it said");
        planned
    }

    #[test]
    fn a_backup_brings_everything_back_into_an_empty_history() {
        let folder = Folder::new("backup-round-trip");
        let path = folder.0.join("it's a backup.clipcraft");
        let store = filled();
        assert_eq!(store.back_up(&path, &info()).unwrap(), 4);
        assert_eq!(folder.files(), ["it's a backup.clipcraft"], "one file");

        let backup = Backup::open(&path).unwrap();
        assert_eq!(backup.info, info());
        let fresh = Store::open_in_memory().unwrap();
        assert_eq!(restore(&fresh, &backup), RestoreSummary { added: 4, added_images: 1, ..Default::default() });
        assert_eq!(contents(&fresh), contents(&store));
        assert_eq!(fresh.prune(&Retention::default(), NOW).unwrap(), 0);

        assert!(restore(&fresh, &backup).changes_nothing(), "a second time");
        let id = fresh.record(&picture(), NOW).unwrap();
        assert_eq!(fresh.list().unwrap().len(), 4, "a new copy is still recognised");
        assert!(fresh.list().unwrap()[0].id == id);
    }

    #[test]
    fn restoring_over_a_changed_history_keeps_what_is_new() {
        let folder = Folder::new("backup-changed");
        let path = folder.0.join("a.clipcraft");
        let store = filled();
        store.back_up(&path, &info()).unwrap();
        let id = |text: &str| store.list().unwrap().iter().find(|e| e.text == text).unwrap().id;
        store.delete(id("#FF6842")).unwrap();
        store.set_pinned(id("bold"), false).unwrap();
        store.set_label(id("bold"), Some("Changed")).unwrap();
        store.set_label(id("Xin chào"), Some("Mine")).unwrap();
        store.record(&Captured::Text("new".into()), NOW).unwrap();

        let summary = restore(&store, &Backup::open(&path).unwrap());
        assert_eq!(summary, RestoreSummary { added: 1, pinned: 1, labelled: 1, relabelled: 1, ..Default::default() });
        let entries = store.list().unwrap();
        let shown: Vec<_> = entries.iter().map(|e| (e.text.as_str(), e.label.as_deref(), e.pinned)).collect();
        assert_eq!(shown, [
            ("new", None, false),
            ("", None, true),
            ("#FF6842", None, false),
            ("bold", Some("Đậm"), true),
            ("Xin chào", Some("Mine"), false),
        ]);
    }

    #[test]
    fn an_old_backup_survives_the_next_clean_up() {
        let folder = Folder::new("backup-old");
        let path = folder.0.join("a.clipcraft");
        let store = filled();
        store.back_up(&path, &info()).unwrap();
        let (backup, retention, later) = (Backup::open(&path).unwrap(), Retention::default(), NOW + 365 * DAY);
        let fresh = Store::open_in_memory().unwrap();
        fresh.restore(&backup, &retention, later).unwrap();
        assert_eq!(fresh.prune(&retention, later + DAY).unwrap(), 0);
        let texts = |store: &Store| store.list().unwrap().into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texts(&fresh), texts(&store), "in the same order");
    }

    #[test]
    fn other_files_are_refused() {
        let folder = Folder::new("backup-refused");
        let path = folder.0.join("a");
        let open = || Backup::open(&path).err().unwrap();
        for bytes in [&b""[..], b"just some text that is long enough to be looked at by SQLite as a header"] {
            std::fs::write(&path, bytes).unwrap();
            assert!(matches!(open(), StoreError::NotABackup));
        }
        std::fs::remove_file(&path).unwrap();
        assert!(Backup::open(&path).is_err(), "no such file");
        drop(Store::open(&path).unwrap());
        assert!(matches!(open(), StoreError::NotABackup), "a history is not a backup");
        std::fs::remove_file(&path).unwrap();

        filled().back_up(&path, &info()).unwrap();
        rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(open(), StoreError::NewerBackup));
    }

    #[test]
    fn a_damaged_backup_changes_nothing() {
        let folder = Folder::new("backup-damaged");
        let path = folder.0.join("a.clipcraft");
        filled().back_up(&path, &info()).unwrap();
        rusqlite::Connection::open(&path).unwrap().execute("UPDATE entries SET png = NULL", []).unwrap();
        let store = Store::open_in_memory().unwrap();
        store.record(&Captured::Text("mine".into()), NOW).unwrap();
        let before = contents(&store);
        let result = store.restore(&Backup::open(&path).unwrap(), &Retention::default(), NOW);
        assert!(matches!(result, Err(StoreError::DamagedBackup)));
        assert_eq!(contents(&store), before);

        let mut bytes = std::fs::read(&path).unwrap();
        bytes.truncate(bytes.len() / 2);
        std::fs::write(&path, bytes).unwrap();
        assert!(Backup::open(&path).is_err());
    }

    #[test]
    fn a_failed_backup_keeps_the_file_that_was_there() {
        let folder = Folder::new("backup-failed");
        let history = folder.0.join("history.sqlite3");
        let store = Store::open(&history).unwrap();
        store.record(&Captured::Text("kept".into()), NOW).unwrap();
        assert!(matches!(store.back_up(&history, &info()), Err(StoreError::OwnHistory)));
        assert_eq!(store.list().unwrap().len(), 1);

        let path = folder.0.join("a.clipcraft");
        store.back_up(&path, &info()).unwrap();
        store.back_up(&path, &BackupInfo { theme: "oled".into(), ..info() }).unwrap();
        assert_eq!(Backup::open(&path).unwrap().info.theme, "oled", "replaced");
        // A folder cannot be replaced by the finished file.
        let taken = folder.0.join("folder");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(store.back_up(&taken, &info()).is_err());
        assert!(taken.join("inside").exists());
        assert!(!folder.files().iter().any(|name| name.ends_with(".part")), "nothing is left behind");
    }

    #[test]
    fn a_backup_can_be_made_while_the_app_has_the_history_open() {
        let folder = Folder::new("backup-open");
        let history = folder.0.join("history.sqlite3");
        let app = Store::open(&history).unwrap();
        app.record(&Captured::Text("not yet in the main file".into()), NOW).unwrap();
        let path = folder.0.join("a.clipcraft");
        assert_eq!(Store::open(&history).unwrap().back_up(&path, &info()).unwrap(), 1);
    }

    #[test]
    fn dates_are_written_year_first() {
        let store = Store::open_in_memory().unwrap();
        // Noon in UTC may already be the next day elsewhere.
        let date = store.local_date(1_798_113_600).unwrap();
        assert!(["2026-12-24", "2026-12-25"].contains(&date.as_str()), "{date}");
    }
}
