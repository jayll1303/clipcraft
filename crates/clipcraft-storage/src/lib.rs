//! The clipboard history on disk: one SQLite file holding text, colours and
//! images (as PNG plus a small thumbnail), deduplicated by content hash.

mod backup;
mod collections;
mod image_texts;

use std::io::Cursor;
use std::path::Path;

use clipcraft_core::{Captured, Entry, EntryKind, ImageMeta, PruneCandidate, Retention, RgbaImage, fold, limit_label};
use image::imageops::FilterType;
use image::{ImageFormat, RgbaImage as Buffer};
use rusqlite::{Connection, OptionalExtension, params};

pub use backup::{Backup, BackupInfo, replace_file};
pub use image_texts::UnreadImage;

/// Longest side of a stored thumbnail, in pixels.
pub const THUMBNAIL_SIZE: u32 = 400;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("image: {0}")]
    Image(#[from] image::ImageError),
    #[error("image data does not match its {0} × {1} size")]
    BadImage(u32, u32),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("this file name cannot be used")]
    BadPath,
    #[error("this is the file ClipCraft keeps its history in; choose another name")]
    OwnHistory,
    #[error("this file is not a ClipCraft backup")]
    NotABackup,
    #[error("this backup was made by a newer ClipCraft; update ClipCraft first")]
    NewerBackup,
    #[error("this backup is damaged")]
    DamagedBackup,
    #[error("a collection needs a name")]
    NoName,
    #[error("you already have a collection with this name")]
    NameTaken,
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entries (
    id INTEGER PRIMARY KEY,
    kind INTEGER NOT NULL,
    text TEXT NOT NULL,
    label TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    used_at INTEGER NOT NULL,
    width INTEGER,
    height INTEGER,
    png BLOB,
    thumb BLOB,
    html TEXT,
    restored INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS entries_used_at ON entries (used_at DESC);
CREATE TABLE IF NOT EXISTS collections (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS collection_entries (
    collection_id INTEGER NOT NULL REFERENCES collections (id) ON DELETE CASCADE,
    entry_id INTEGER NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (collection_id, entry_id)
);
CREATE INDEX IF NOT EXISTS collection_entries_entry ON collection_entries (entry_id);
CREATE TABLE IF NOT EXISTS image_texts (
    entry_id INTEGER PRIMARY KEY REFERENCES entries (id) ON DELETE CASCADE,
    private INTEGER NOT NULL,
    text TEXT
);
";

/// Version 2 added the `html` column for formatted text, version 3 the
/// `restored` column for entries a restore added that were not used since,
/// version 4 the collections, version 5 the text in images.
const SCHEMA_VERSION: i64 = 5;

/// Holds for entries that no limit applies to.
const KEPT: &str = "(pinned OR id IN (SELECT entry_id FROM collection_entries))";

const ENTRY_COLUMNS: &str =
    "id, kind, text, label, pinned, created_at, used_at, width, height, length(png), html IS NOT NULL, \
     (SELECT image_texts.text FROM image_texts WHERE entry_id = entries.id)";

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        Store::init(db)
    }

    pub fn open_in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Store> {
        // Deleting an entry or a collection also deletes what refers to it.
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch(SCHEMA)?;
        migrate(&db)?;
        Ok(Store { db })
    }

    /// Adds captured content, or moves the identical existing entry to the
    /// top. Returns the entry's id.
    pub fn record(&self, captured: &Captured, now: i64) -> Result<i64> {
        self.record_as(captured, false, now)
    }

    /// Like [`Store::record`], for content that another app marked as private
    /// and the user keeps all the same. The text in such an image is never read.
    pub fn record_private(&self, captured: &Captured, now: i64) -> Result<i64> {
        self.record_as(captured, true, now)
    }

    fn record_as(&self, captured: &Captured, private: bool, now: i64) -> Result<i64> {
        let hash = captured.content_hash();
        let existing: Option<i64> =
            self.db.query_row("SELECT id FROM entries WHERE hash = ?1", [&hash[..]], |row| row.get(0)).optional()?;
        let html = match captured {
            Captured::Rich { html, .. } => Some(html.as_str()),
            _ => None,
        };
        if let Some(id) = existing {
            self.touch(id, now)?;
            if matches!(captured, Captured::Image(_)) {
                self.note_image(id, private)?;
            } else {
                self.db.execute("UPDATE entries SET html = ?2 WHERE id = ?1", params![id, html])?;
            }
            return Ok(id);
        }
        let kind = captured.kind().code();
        match captured {
            Captured::Text(text) | Captured::Rich { text, .. } => {
                self.db.execute(
                    "INSERT INTO entries (kind, text, hash, created_at, used_at, html) VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                    params![kind, text, &hash[..], now, html],
                )?;
            }
            Captured::Image(image) => {
                let (png, thumb) = encode_image(image)?;
                self.db.execute(
                    "INSERT INTO entries (kind, text, hash, created_at, used_at, width, height, png, thumb)
                     VALUES (?1, '', ?2, ?3, ?3, ?4, ?5, ?6, ?7)",
                    params![kind, &hash[..], now, image.width, image.height, png, thumb],
                )?;
                let id = self.db.last_insert_rowid();
                self.note_image(id, private)?;
                return Ok(id);
            }
        }
        Ok(self.db.last_insert_rowid())
    }

    /// Every entry, most recently used first, without image data.
    pub fn list(&self) -> Result<Vec<Entry>> {
        let sql = format!("SELECT {ENTRY_COLUMNS} FROM entries ORDER BY used_at DESC, id DESC");
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map([], row_to_entry)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().flatten().collect())
    }

    /// The content to put back on the clipboard, with its formatting.
    pub fn content(&self, id: i64) -> Result<Option<Captured>> {
        let row: Option<ContentRow> = self
            .db
            .query_row("SELECT kind, text, png, html FROM entries WHERE id = ?1", [id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .optional()?;
        let Some((kind, text, png, html)) = row else { return Ok(None) };
        if let (Some(EntryKind::Text | EntryKind::Color), Some(html)) = (EntryKind::from_code(kind), html) {
            return Ok(Some(Captured::Rich { text, html }));
        }
        match (EntryKind::from_code(kind), png) {
            (Some(EntryKind::Image), Some(png)) => {
                let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png)?.to_rgba8();
                let (width, height) = decoded.dimensions();
                Ok(Some(Captured::Image(RgbaImage { width, height, rgba: decoded.into_raw() })))
            }
            (Some(EntryKind::Text | EntryKind::Color), _) => Ok(Some(Captured::Text(text))),
            _ => Ok(None),
        }
    }

    /// The full PNG of an image entry.
    pub fn image_png(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let png = self.db.query_row("SELECT png FROM entries WHERE id = ?1", [id], |row| row.get(0)).optional()?;
        Ok(png.flatten())
    }

    /// The PNG thumbnail of an image entry.
    pub fn thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let thumb = self.db.query_row("SELECT thumb FROM entries WHERE id = ?1", [id], |row| row.get(0)).optional()?;
        Ok(thumb.flatten())
    }

    pub fn touch(&self, id: i64, now: i64) -> Result<()> {
        self.db.execute("UPDATE entries SET used_at = ?2, restored = 0 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE entries SET pinned = ?2 WHERE id = ?1", params![id, pinned])?;
        Ok(())
    }

    /// Sets or, with `None` or blank text, clears the label. Labels longer
    /// than [`clipcraft_core::MAX_LABEL_CHARS`] are cut. The copied content
    /// itself never changes.
    pub fn set_label(&self, id: i64, label: Option<&str>) -> Result<()> {
        let label = label.and_then(clean_label);
        self.db.execute("UPDATE entries SET label = ?2 WHERE id = ?1", params![id, label])?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM entries WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Deletes every entry that is neither pinned nor in a collection; returns
    /// how many went.
    pub fn clear_unpinned(&self) -> Result<usize> {
        Ok(self.db.execute(&format!("DELETE FROM entries WHERE NOT {KEPT}"), [])?)
    }

    /// Applies the retention limits; returns how many entries went.
    pub fn prune(&self, retention: &Retention, now: i64) -> Result<usize> {
        let sql = format!("SELECT id, {KEPT}, used_at, coalesce(length(png), 0), restored FROM entries");
        let mut statement = self.db.prepare(&sql)?;
        let candidates = statement
            .query_map([], |row| {
                Ok(PruneCandidate {
                    id: row.get(0)?,
                    kept: row.get(1)?,
                    restored: row.get(4)?,
                    used_at: row.get(2)?,
                    image_bytes: row.get::<_, i64>(3)?.max(0).unsigned_abs(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let doomed = retention.select_for_pruning(&candidates, now);
        for id in &doomed {
            self.delete(*id)?;
        }
        Ok(doomed.len())
    }
}

/// A label or name without space around it, cut to the longest kept; `None` if
/// nothing is left.
fn clean_label(label: &str) -> Option<&str> {
    Some(limit_label(label.trim()).trim_end()).filter(|label| !label.is_empty())
}

/// Kind, text, PNG and HTML of one entry.
type ContentRow = (i64, String, Option<Vec<u8>>, Option<String>);

/// Brings a history file from an older ClipCraft up to [`SCHEMA_VERSION`]
/// without touching its entries.
fn migrate(db: &Connection) -> Result<()> {
    for (column, definition) in [("html", "TEXT"), ("restored", "INTEGER NOT NULL DEFAULT 0")] {
        let exists = db.prepare("SELECT 1 FROM pragma_table_info('entries') WHERE name = ?1")?.exists([column])?;
        if !exists {
            db.execute_batch(&format!("ALTER TABLE entries ADD COLUMN {column} {definition}"))?;
        }
    }
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Entry>> {
    let Some(kind) = EntryKind::from_code(row.get(1)?) else { return Ok(None) };
    let width: Option<u32> = row.get(7)?;
    let height: Option<u32> = row.get(8)?;
    let bytes: Option<u64> = row.get::<_, Option<i64>>(9)?.map(|b| b.max(0).unsigned_abs());
    let image = match (width, height, bytes) {
        (Some(width), Some(height), Some(bytes)) => Some(ImageMeta { width, height, bytes }),
        _ => None,
    };
    Ok(Some(Entry {
        id: row.get(0)?,
        kind,
        text: row.get(2)?,
        label: row.get(3)?,
        pinned: row.get(4)?,
        created_at: row.get(5)?,
        used_at: row.get(6)?,
        image,
        rich: row.get(10)?,
        image_text: row.get::<_, Option<String>>(11)?.as_deref().map(fold).unwrap_or_default(),
    }))
}

fn encode_image(image: &RgbaImage) -> Result<(Vec<u8>, Vec<u8>)> {
    let buffer = Buffer::from_raw(image.width, image.height, image.rgba.clone())
        .ok_or(StoreError::BadImage(image.width, image.height))?;
    let thumb = image::DynamicImage::ImageRgba8(buffer.clone()).resize(
        THUMBNAIL_SIZE,
        THUMBNAIL_SIZE,
        FilterType::Triangle,
    );
    Ok((png_bytes(&image::DynamicImage::ImageRgba8(buffer))?, png_bytes(&thumb)?))
}

fn png_bytes(image: &image::DynamicImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, ColorFormat, EntryKind, PasteAs, Retention, RgbaImage, TextAction};

    use super::Store;

    fn text(value: &str) -> Captured {
        Captured::Text(value.to_owned())
    }

    fn checker(width: u32, height: u32) -> RgbaImage {
        let rgba = (0..width * height).flat_map(|i| if i % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 128] }).collect();
        RgbaImage { width, height, rgba }
    }

    #[test]
    fn records_and_lists_newest_first() {
        let store = Store::open_in_memory().unwrap();
        store.record(&text("first"), 1).unwrap();
        store.record(&text("#FF6842"), 2).unwrap();
        let entries = store.list().unwrap();
        assert_eq!(entries.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["#FF6842", "first"]);
        assert_eq!(entries[0].kind, EntryKind::Color);
    }

    #[test]
    fn same_content_bumps_instead_of_duplicating() {
        let store = Store::open_in_memory().unwrap();
        let id = store.record(&text("again"), 1).unwrap();
        store.record(&text("other"), 2).unwrap();
        assert_eq!(store.record(&text("again"), 3).unwrap(), id);
        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, id);
        assert_eq!(entries[0].created_at, 1);
    }

    #[test]
    fn images_round_trip_with_thumbnail() {
        let store = Store::open_in_memory().unwrap();
        let original = checker(800, 400);
        let id = store.record(&Captured::Image(original.clone()), 1).unwrap();
        let entry = &store.list().unwrap()[0];
        let meta = entry.image.unwrap();
        assert_eq!((meta.width, meta.height), (800, 400));
        assert!(meta.bytes > 0);
        assert_eq!(store.content(id).unwrap(), Some(Captured::Image(original)));
        let thumb = image::load_from_memory(&store.thumbnail(id).unwrap().unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (400, 200));
        let full = image::load_from_memory(&store.image_png(id).unwrap().unwrap()).unwrap();
        assert_eq!((full.width(), full.height()), (800, 400));
    }

    #[test]
    fn rejects_image_with_wrong_buffer_size() {
        let store = Store::open_in_memory().unwrap();
        let broken = RgbaImage { width: 10, height: 10, rgba: vec![0; 4] };
        assert!(store.record(&Captured::Image(broken), 1).is_err());
    }

    #[test]
    fn pin_label_and_delete_persist() {
        let store = Store::open_in_memory().unwrap();
        let id = store.record(&text("secret prompt"), 1).unwrap();
        store.set_pinned(id, true).unwrap();
        store.set_label(id, Some("  Prompt  ")).unwrap();
        let entry = &store.list().unwrap()[0];
        assert!(entry.pinned);
        assert_eq!(entry.label.as_deref(), Some("Prompt"));
        assert_eq!(entry.text, "secret prompt");
        store.set_label(id, Some("   ")).unwrap();
        assert_eq!(store.list().unwrap()[0].label, None);
        store.delete(id).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn prune_and_clear_keep_pinned() {
        let store = Store::open_in_memory().unwrap();
        let pinned = store.record(&text("keep"), 1).unwrap();
        store.set_pinned(pinned, true).unwrap();
        for (i, value) in ["a", "b", "c"].iter().enumerate() {
            store.record(&text(value), 2 + i as i64).unwrap();
        }
        let retention = Retention { max_items: 2, ..Retention::default() };
        assert_eq!(store.prune(&retention, 10).unwrap(), 1);
        let left: Vec<String> = store.list().unwrap().into_iter().map(|e| e.text).collect();
        assert_eq!(left, ["c", "b", "keep"]);
        assert_eq!(store.clear_unpinned().unwrap(), 2);
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn formatted_text_keeps_its_html_until_copied_plain() {
        let store = Store::open_in_memory().unwrap();
        let rich = Captured::Rich { text: "bold".into(), html: "<b>bold</b>".into() };
        let id = store.record(&rich, 1).unwrap();
        assert!(store.list().unwrap()[0].rich);
        assert_eq!(store.content(id).unwrap(), Some(rich.clone()));
        assert_eq!(store.record(&text("bold"), 2).unwrap(), id);
        assert!(!store.list().unwrap()[0].rich);
        assert_eq!(store.content(id).unwrap(), Some(text("bold")));
        store.record(&rich, 3).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.content(id).unwrap(), Some(rich));
    }

    #[test]
    fn pasting_a_colour_in_another_format_leaves_the_entry_as_copied() {
        let store = Store::open_in_memory().unwrap();
        let id = store.record(&text("#ff684280"), 1).unwrap();
        let before = store.list().unwrap();
        let pasted = store.content(id).unwrap().unwrap().into_pasted(PasteAs::Color(ColorFormat::Rgb));
        assert_eq!(pasted, text("rgba(255, 104, 66, 0.5)"));
        assert_eq!(store.list().unwrap(), before);
        assert_eq!(store.content(id).unwrap(), Some(text("#ff684280")));
    }

    #[test]
    fn pasting_through_an_action_leaves_the_entry_as_copied() {
        let store = Store::open_in_memory().unwrap();
        for (copied, action, wanted) in [
            ("https://a.com/?utm_source=x", TextAction::CleanLink, "https://a.com/"),
            ("https://a.com/", TextAction::MarkdownLink, "[a.com](https://a.com/)"),
            ("[1, 2]", TextAction::FormatJson, "[\n  1,\n  2\n]"),
            ("{ }", TextAction::MinifyJson, "{}"),
        ] {
            let rich = Captured::Rich { text: copied.into(), html: "<a>x</a>".into() };
            let id = store.record(&rich, 1).unwrap();
            let before = store.list().unwrap();
            let pasted = store.content(id).unwrap().unwrap().into_pasted(PasteAs::Changed(action));
            assert_eq!(pasted, text(wanted));
            assert_eq!(store.list().unwrap(), before);
            assert_eq!(store.content(id).unwrap(), Some(rich));
        }
    }

    #[test]
    fn long_labels_are_cut() {
        let store = Store::open_in_memory().unwrap();
        let id = store.record(&text("x"), 1).unwrap();
        store.set_label(id, Some(&"a".repeat(500))).unwrap();
        assert_eq!(store.list().unwrap()[0].label.as_deref().map(str::len), Some(clipcraft_core::MAX_LABEL_CHARS));
    }

    #[test]
    fn opens_a_version_one_history() {
        let dir = std::env::temp_dir().join(format!("clipcraft-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.sqlite3");
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE entries (id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, text TEXT NOT NULL, label TEXT,
                 pinned INTEGER NOT NULL DEFAULT 0, hash BLOB NOT NULL UNIQUE, created_at INTEGER NOT NULL,
                 used_at INTEGER NOT NULL, width INTEGER, height INTEGER, png BLOB, thumb BLOB);
                 INSERT INTO entries (kind, text, label, pinned, hash, created_at, used_at)
                 VALUES (0, 'old', 'Old label', 1, x'00', 1, 1);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        let entry = &store.list().unwrap()[0];
        assert_eq!((entry.text.as_str(), entry.label.as_deref(), entry.pinned, entry.rich), ("old", Some("Old label"), true, false));
        let version: i64 = store.db.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        drop(store);
        assert!(Store::open(&path).is_ok(), "migrating twice is harmless");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reopening_the_file_keeps_history() {
        let dir = std::env::temp_dir().join(format!("clipcraft-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.sqlite3");
        {
            let store = Store::open(&path).unwrap();
            let id = store.record(&text("persisted"), 1).unwrap();
            store.set_pinned(id, true).unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert!(store.list().unwrap()[0].pinned);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
