//! Backups: one SQLite file that holds a copy of the history and, in the
//! table `backup`, the settings, when and by which version it was made, and a
//! checksum of it all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use clipcraft_core::{
    Captured, Collection, CollectionState, EntryKind, EntryState, HistoryState, RestoreChange, RestorePlan, RestoreSummary, Retention,
    RgbaImage, plan_restore,
};
use image::ImageFormat;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, Row, params};

use crate::collections::read_collections;
use crate::image_texts::{has_image_texts, image_text_of};
use crate::{Result, SCHEMA_VERSION, Store, StoreError, clean_label};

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
    /// Opens a backup and checks all of its content, without changing the file.
    /// Takes a while with many images.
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
        if value("checksum")? != checksum(&db)? {
            return Err(StoreError::DamagedBackup);
        }
        check_entries(&db)?;
        check_collections(&db)?;
        check_image_texts(&db)?;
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
        replace_file(path, |part| self.write_backup(part, info))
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
        db.execute("INSERT INTO backup (key, value) VALUES ('checksum', ?1)", [checksum(&db)?])?;
        db.execute_batch("COMMIT")?;
        let count: i64 = db.query_row("SELECT count(*) FROM entries", [], |row| row.get(0))?;
        db.close().map_err(|(_, e)| e)?;
        Ok(usize::try_from(count).unwrap_or_default())
    }

    /// What [`Store::restore`] would do now. Changes nothing.
    pub fn plan_restore(&self, backup: &Backup, retention: &Retention, now: i64) -> Result<RestorePlan> {
        Ok(plan_restore(&state(&self.db)?, &state(&backup.db)?, retention, now))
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
                RestoreChange::MarkPrivate { id } => self.note_image(*id, true)?,
                RestoreChange::AddCollection { name } => {
                    self.create_collection(name, now)?;
                }
                RestoreChange::Collect { collection, hash } => {
                    let entry = self.db.query_row("SELECT id FROM entries WHERE hash = ?1", [&hash[..]], |row| row.get(0))?;
                    let sql = "SELECT id FROM collections WHERE name = ?1";
                    let collection = self.db.query_row(sql, [collection], |row| row.get(0))?;
                    self.set_collected(collection, entry, true)?;
                }
            }
        }
        transaction.commit()?;
        Ok(plan.summary)
    }

    fn add_from(&self, backup: &Backup, id: i64, used_at: i64) -> Result<()> {
        let mut statement = backup.db.prepare_cached(&format!("SELECT {BACKUP_COLUMNS} FROM entries WHERE id = ?1"))?;
        let mut rows = statement.query([id])?;
        let entry = BackupEntry::read(rows.next()?.ok_or(StoreError::DamagedBackup)?)?;
        self.db.execute(
            "INSERT INTO entries
             (kind, text, label, pinned, hash, created_at, used_at, width, height, png, thumb, html, restored)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1)",
            params![
                entry.kind.code(),
                entry.text,
                entry.label.as_deref().and_then(clean_label),
                entry.pinned,
                entry.hash,
                entry.created_at,
                used_at,
                entry.size.map(|(width, _)| width),
                entry.size.map(|(_, height)| height),
                entry.png,
                entry.thumb,
                entry.html,
            ],
        )?;
        if let Some(row) = image_text_of(&backup.db, id)? {
            self.add_image_text(self.db.last_insert_rowid(), &row)?;
        }
        Ok(())
    }

    /// The day in the computer's time zone, as "2026-01-31".
    pub fn local_date(&self, unix_secs: i64) -> Result<String> {
        let sql = "SELECT coalesce(strftime('%Y-%m-%d', ?1, 'unixepoch', 'localtime'), '')";
        Ok(self.db.query_row(sql, [unix_secs], |row| row.get(0))?)
    }
}

/// What [`BackupEntry::read`] reads.
const BACKUP_COLUMNS: &str = "kind, text, label, pinned, hash, created_at, width, height, png, thumb, html";

/// One entry of a backup with everything it holds.
struct BackupEntry {
    kind: EntryKind,
    text: String,
    label: Option<String>,
    pinned: bool,
    hash: [u8; 32],
    created_at: i64,
    size: Option<(u32, u32)>,
    png: Option<Vec<u8>>,
    thumb: Option<Vec<u8>>,
    html: Option<String>,
}

impl BackupEntry {
    fn read(row: &Row<'_>) -> Result<BackupEntry> {
        let (width, height): (Option<u32>, Option<u32>) = (row.get(6)?, row.get(7)?);
        Ok(BackupEntry {
            kind: EntryKind::from_code(row.get(0)?).ok_or(StoreError::DamagedBackup)?,
            text: row.get(1)?,
            label: row.get(2)?,
            pinned: row.get(3)?,
            hash: row.get(4)?,
            created_at: row.get(5)?,
            size: width.zip(height),
            png: row.get(8)?,
            thumb: row.get(9)?,
            html: row.get(10)?,
        })
    }

    /// Whether the content is what the hash stands for. Otherwise copying the
    /// real content later would only bring back this entry.
    ///
    /// Whether a text is a colour is not compared: that may depend on the
    /// version that copied it.
    fn matches_hash(self) -> bool {
        if self.kind != EntryKind::Image {
            let is_text = self.png.is_none() && self.thumb.is_none() && self.size.is_none();
            return is_text && Captured::Text(self.text).content_hash() == self.hash;
        }
        let decode = |png: Option<Vec<u8>>| Some(image::load_from_memory_with_format(&png?, ImageFormat::Png).ok()?.to_rgba8());
        let (Some(image), Some(_), Some(size)) = (decode(self.png), decode(self.thumb), self.size) else { return false };
        let (width, height) = image.dimensions();
        let content = Captured::Image(RgbaImage { width, height, rgba: image.into_raw() });
        size == (width, height) && self.text.is_empty() && content.content_hash() == self.hash
    }
}

/// Reads every entry as a restore would, so that a bad file is refused before
/// anything is said about it.
fn check_entries(db: &Connection) -> Result<()> {
    let mut statement = db.prepare(&format!("SELECT {BACKUP_COLUMNS}, id, used_at FROM entries")).map_err(damaged)?;
    let mut rows = statement.query([]).map_err(damaged)?;
    let mut hashes = HashSet::new();
    while let Some(row) = rows.next().map_err(damaged)? {
        row.get::<_, i64>(11).and(row.get::<_, i64>(12)).map_err(damaged)?;
        let entry = BackupEntry::read(row).map_err(|e| match e {
            StoreError::Sqlite(e) => damaged(e),
            e => e,
        })?;
        if !hashes.insert(entry.hash) || !entry.matches_hash() {
            return Err(StoreError::DamagedBackup);
        }
    }
    Ok(())
}

/// A checksum of every value in every table, except the checksum itself. Finds
/// damage where nothing else would, such as in a label or a setting.
fn checksum(db: &Connection) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    let mut tables = db.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")?;
    let tables = tables.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    for table in tables {
        let but_itself = if table == "backup" { "WHERE key <> 'checksum'" } else { "" };
        let sql = format!("SELECT * FROM \"{}\" {but_itself} ORDER BY 1, 2", table.replace('"', "\"\""));
        let mut statement = db.prepare(&sql)?;
        let columns = statement.column_count();
        let mut rows = statement.query([])?;
        let mut add = |tag: u8, bytes: &[u8]| {
            hasher.update(&[tag]);
            hasher.update(&(bytes.len() as u64).to_le_bytes());
            hasher.update(bytes);
        };
        add(0, table.as_bytes());
        while let Some(row) = rows.next()? {
            for column in 0..columns {
                match row.get_ref(column)? {
                    ValueRef::Null => add(1, &[]),
                    ValueRef::Integer(value) => add(2, &value.to_le_bytes()),
                    ValueRef::Real(value) => add(3, &value.to_le_bytes()),
                    ValueRef::Text(value) => add(4, value),
                    ValueRef::Blob(value) => add(5, value),
                }
            }
        }
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Lets `write` fill a new file beside `path` and then puts it in the place of
/// `path`, so a failure leaves the file that was there.
pub fn replace_file<T>(path: &Path, write: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.part", std::process::id()));
    let part = PathBuf::from(part);
    let written = write(&part).and_then(|value| {
        std::fs::rename(&part, path)?;
        Ok(value)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// The collections of a history or a backup. Backups from before there were
/// collections have no table for them.
fn collections_in(db: &Connection) -> Result<Vec<Collection>> {
    let exists = db.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'collections'")?.exists([])?;
    if exists { read_collections(db) } else { Ok(Vec::new()) }
}

/// Refuses names that the history would not take.
fn check_collections(db: &Connection) -> Result<()> {
    let collections = collections_in(db).map_err(|e| match e {
        StoreError::Sqlite(e) => damaged(e),
        e => e,
    })?;
    let mut names = HashSet::new();
    let fits = |name: &str| clean_label(name) == Some(name);
    if collections.iter().all(|c| fits(&c.name) && names.insert(c.name.to_ascii_lowercase())) {
        Ok(())
    } else {
        Err(StoreError::DamagedBackup)
    }
}

/// Refuses a table that a restore could not read.
fn check_image_texts(db: &Connection) -> Result<()> {
    if !has_image_texts(db)? {
        return Ok(());
    }
    let mut statement = db.prepare("SELECT entry_id, private, text FROM image_texts").map_err(damaged)?;
    let mut rows = statement.query([]).map_err(damaged)?;
    while let Some(row) = rows.next().map_err(damaged)? {
        let read = (row.get::<_, i64>(0), row.get::<_, bool>(1), row.get::<_, Option<String>>(2));
        read.0.and(read.1).and(read.2).map_err(damaged)?;
    }
    Ok(())
}

/// Anything SQLite could not read as expected, except when the disk failed.
fn damaged(e: rusqlite::Error) -> StoreError {
    match e.sqlite_error_code() {
        Some(ErrorCode::SystemIoFailure) => e.into(),
        _ => StoreError::DamagedBackup,
    }
}

fn state(db: &Connection) -> Result<HistoryState> {
    let private = if has_image_texts(db)? {
        "png IS NOT NULL AND coalesce((SELECT private FROM image_texts WHERE entry_id = entries.id), 0)"
    } else {
        "0"
    };
    let sql = format!(
        "SELECT id, hash, pinned, label, used_at, coalesce(length(png), 0), {private}
         FROM entries ORDER BY used_at DESC, id DESC"
    );
    let mut statement = db.prepare(&sql)?;
    let rows = statement.query_map([], |row| {
        Ok(EntryState {
            id: row.get(0)?,
            hash: row.get(1)?,
            pinned: row.get(2)?,
            label: row.get::<_, Option<String>>(3)?.as_deref().and_then(clean_label).map(str::to_owned),
            used_at: row.get(4)?,
            image_bytes: row.get::<_, i64>(5)?.max(0).unsigned_abs(),
            private: row.get(6)?,
        })
    })?;
    let entries = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let collections = collections_in(db)?;
    let collections = collections.into_iter().map(|c| CollectionState { name: c.name, entries: c.entries }).collect();
    Ok(HistoryState { entries, collections })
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
        store.set_image_text(&picture().content_hash(), Some("Ảnh chụp")).unwrap();
        let brand = store.create_collection("Brand", NOW).unwrap();
        store.set_collected(brand, ids[2], true).unwrap();
        store.set_collected(brand, ids[1], true).unwrap();
        store
    }

    /// Everything about the entries except their ids.
    fn contents(store: &Store) -> Vec<(Entry, Option<Captured>, Option<Vec<u8>>)> {
        let entries = store.list().unwrap().into_iter();
        entries.map(|e| (Entry { id: 0, ..e.clone() }, store.content(e.id).unwrap(), store.thumbnail(e.id).unwrap())).collect()
    }

    /// The collections with the texts of their entries.
    fn collections(store: &Store) -> Vec<(String, Vec<String>)> {
        let entries = store.list().unwrap();
        let text = |id: &i64| entries.iter().find(|e| e.id == *id).unwrap().text.clone();
        let collections = store.collections().unwrap().into_iter();
        collections.map(|c| (c.name, c.entries.iter().map(text).collect())).collect()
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
        assert_eq!(restore(&fresh, &backup), RestoreSummary { added: 4, added_images: 1, collections: 1, ..Default::default() });
        assert_eq!(contents(&fresh), contents(&store));
        assert_eq!(collections(&fresh), [("Brand".to_owned(), vec!["#FF6842".to_owned(), "bold".to_owned()])]);
        assert_eq!(collections(&fresh), collections(&store));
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
        assert_eq!(summary, RestoreSummary { added: 1, pinned: 1, labelled: 1, relabelled: 1, collected: 1, ..Default::default() });
        assert_eq!(collections(&store), [("Brand".to_owned(), vec!["bold".to_owned(), "#FF6842".to_owned()])]);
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

    /// Changes a backup as another program could, checksum included.
    fn forge(path: &std::path::Path, sql: &str) {
        let db = rusqlite::Connection::open(path).unwrap();
        db.pragma_update(None, "foreign_keys", false).unwrap();
        db.execute_batch(sql).unwrap();
        let checksum = super::checksum(&db).unwrap();
        db.execute("UPDATE backup SET value = ?1 WHERE key = 'checksum'", [checksum]).unwrap();
    }

    #[test]
    fn a_backup_from_before_there_were_collections_still_restores() {
        let folder = Folder::new("backup-version-three");
        let path = folder.0.join("a.clipcraft");
        filled().back_up(&path, &info()).unwrap();
        forge(&path, "DROP TABLE collection_entries; DROP TABLE collections; PRAGMA user_version = 3;");
        let store = Store::open_in_memory().unwrap();
        store.create_collection("Mine", NOW).unwrap();
        assert_eq!(restore(&store, &Backup::open(&path).unwrap()).added, 4);
        assert_eq!(collections(&store), [("Mine".to_owned(), vec![])]);
    }

    #[test]
    fn a_backup_keeps_which_images_may_be_read() {
        let folder = Folder::new("backup-private-image");
        let path = folder.0.join("a.clipcraft");
        let store = Store::open_in_memory().unwrap();
        store.record_private(&picture(), NOW).unwrap();
        store.back_up(&path, &info()).unwrap();
        let fresh = Store::open_in_memory().unwrap();
        restore(&fresh, &Backup::open(&path).unwrap());
        assert_eq!(fresh.next_unread_image().unwrap(), None, "still private");

        // Already here, but copied without the mark and read.
        let read = Store::open_in_memory().unwrap();
        read.record(&picture(), NOW).unwrap();
        read.set_image_text(&picture().content_hash(), Some("secret")).unwrap();
        let backup = Backup::open(&path).unwrap();
        assert_eq!(restore(&read, &backup), RestoreSummary { made_private: 1, ..Default::default() });
        assert_eq!(read.list().unwrap()[0].image_text, "");
        assert_eq!(read.next_unread_image().unwrap(), None);
        assert!(restore(&read, &backup).changes_nothing(), "a second time");

        // From before images were read, when the mark was not kept.
        forge(&path, "DROP TABLE image_texts; PRAGMA user_version = 4;");
        let fresh = Store::open_in_memory().unwrap();
        assert_eq!(restore(&fresh, &Backup::open(&path).unwrap()).added, 1);
        assert_eq!(fresh.next_unread_image().unwrap(), None);
    }

    #[test]
    fn content_the_history_would_not_hold_is_refused() {
        let folder = Folder::new("backup-forged");
        let path = folder.0.join("a.clipcraft");
        for sql in [
            "UPDATE entries SET text = 'Xin chao' WHERE text = 'Xin chào'",
            "UPDATE entries SET png = x'01020304' WHERE kind = 2",
            "UPDATE entries SET png = NULL WHERE kind = 2",
            "UPDATE entries SET thumb = x'01' WHERE kind = 2",
            "UPDATE entries SET width = 3 WHERE kind = 2",
            "UPDATE entries SET width = -1 WHERE kind = 2",
            "UPDATE entries SET kind = 0 WHERE kind = 2",
            "UPDATE entries SET kind = 9 WHERE kind = 0",
            "UPDATE entries SET text = CAST(text AS BLOB)",
            "UPDATE entries SET hash = x'00' WHERE text = 'bold'",
            "UPDATE entries SET used_at = 'yesterday'",
            "ALTER TABLE entries DROP COLUMN html",
             "UPDATE collections SET name = ' '",
            "UPDATE collections SET name = x'00'",
            "ALTER TABLE collections RENAME TO other; CREATE TABLE collections AS SELECT * FROM other;
             INSERT INTO collections SELECT id + 1, upper(name), created_at FROM other;",
            "DROP TABLE collection_entries",
            "UPDATE image_texts SET text = x'00'",
            "UPDATE image_texts SET private = 'no'",
            // The same entry twice, which the history itself does not allow.
            "CREATE TABLE copy AS SELECT * FROM entries; DROP TABLE entries; ALTER TABLE copy RENAME TO entries;
             INSERT INTO entries SELECT * FROM entries; UPDATE entries SET id = rowid;",
        ] {
            filled().back_up(&path, &info()).unwrap();
            forge(&path, "");
            assert!(Backup::open(&path).is_ok());
            forge(&path, sql);
            assert!(matches!(Backup::open(&path), Err(StoreError::DamagedBackup)), "{sql}");
        }
        // Older versions knew fewer ways to write a colour.
        filled().back_up(&path, &info()).unwrap();
        forge(&path, "UPDATE entries SET kind = 0 WHERE kind = 1");
        assert!(Backup::open(&path).is_ok());
    }

    #[test]
    fn a_changed_byte_anywhere_is_noticed() {
        let folder = Folder::new("backup-damaged");
        let path = folder.0.join("a.clipcraft");
        filled().back_up(&path, &info()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        for value in ["Đậm", "<b>bold</b>", "win_v = true", "paper", "Xin chào"] {
            let at = bytes.windows(value.len()).position(|part| part == value.as_bytes()).unwrap();
            let mut changed = bytes.clone();
            changed[at + value.len() - 1] ^= 1;
            std::fs::write(&path, changed).unwrap();
            assert!(matches!(Backup::open(&path), Err(StoreError::DamagedBackup)), "{value}");
        }
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        assert!(Backup::open(&path).is_err());
    }

    #[test]
    fn a_restore_that_fails_half_way_changes_nothing() {
        let folder = Folder::new("backup-half-way");
        let path = folder.0.join("a.clipcraft");
        filled().back_up(&path, &info()).unwrap();
        let backup = Backup::open(&path).unwrap();
        // Another program changes the file after it was checked.
        forge(&path, "UPDATE entries SET kind = 9 WHERE text = '#FF6842'");
        let store = Store::open_in_memory().unwrap();
        store.record(&Captured::Text("mine".into()), NOW).unwrap();
        let before = contents(&store);
        assert!(matches!(store.restore(&backup, &Retention::default(), NOW), Err(StoreError::DamagedBackup)));
        assert_eq!(contents(&store), before);
    }

    #[test]
    fn restored_entries_make_room_before_the_users_own() {
        let folder = Folder::new("backup-room");
        let path = folder.0.join("a.clipcraft");
        let old = Store::open_in_memory().unwrap();
        for i in 0..4 {
            old.record(&Captured::Text(format!("old {i}")), NOW - 365 * DAY + i).unwrap();
        }
        old.back_up(&path, &info()).unwrap();
        let store = Store::open_in_memory().unwrap();
        store.record(&Captured::Text("mine".into()), NOW - 20 * DAY).unwrap();
        let retention = Retention { max_items: 5, ..Retention::default() };
        assert_eq!(store.restore(&Backup::open(&path).unwrap(), &retention, NOW).unwrap().added, 4);
        let id = store.list().unwrap().iter().find(|e| e.text == "old 0").unwrap().id;
        store.touch(id, NOW).unwrap();
        for i in 0..3 {
            store.record(&Captured::Text(format!("new {i}")), NOW + 1 + i).unwrap();
            store.prune(&retention, NOW + 1 + i).unwrap();
        }
        let texts: Vec<String> = store.list().unwrap().into_iter().map(|e| e.text).collect();
        assert_eq!(texts, ["new 2", "new 1", "new 0", "old 0", "mine"], "a restored one that was used counts as the user's");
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
