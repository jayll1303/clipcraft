//! The text read in the images of the history, and which images may be read.

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, Store};

/// An image whose text was not read yet. The hash names it: SQLite may give the
/// id of a deleted entry to the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadImage {
    pub hash: [u8; 32],
    pub png: Vec<u8>,
}

/// One row of `image_texts` without its entry.
pub(crate) struct ImageText {
    pub private: bool,
    pub text: Option<String>,
}

impl Store {
    /// The most recent image whose text was not read yet. Leaves out images
    /// marked private and those from before the mark was kept.
    pub fn next_unread_image(&self) -> Result<Option<UnreadImage>> {
        // Chosen first: sorting rows that hold the PNG would load every one.
        let sql = "SELECT hash, png FROM entries WHERE id = (
                       SELECT id FROM image_texts JOIN entries ON id = entry_id
                       WHERE NOT private AND image_texts.text IS NULL AND png IS NOT NULL
                       ORDER BY used_at DESC, id DESC LIMIT 1)";
        let read = |row: &rusqlite::Row<'_>| Ok(UnreadImage { hash: row.get(0)?, png: row.get(1)? });
        Ok(self.db.query_row(sql, [], read).optional()?)
    }

    /// Keeps the text read in an image, or with `None` marks it as not read.
    /// Does nothing if the image was deleted or marked private meanwhile.
    pub fn set_image_text(&self, hash: &[u8; 32], text: Option<&str>) -> Result<()> {
        self.db.execute(
            "UPDATE image_texts SET text = ?2
             WHERE NOT private AND entry_id = (SELECT id FROM entries WHERE hash = ?1)",
            params![&hash[..], text],
        )?;
        Ok(())
    }

    /// Notes that an image was copied. Once copied as private it stays private,
    /// and what was read in it is forgotten.
    pub(crate) fn note_image(&self, entry: i64, private: bool) -> Result<()> {
        self.db.execute(
            "INSERT INTO image_texts (entry_id, private) VALUES (?1, ?2)
             ON CONFLICT (entry_id) DO UPDATE SET
             private = private OR excluded.private, text = CASE WHEN excluded.private THEN NULL ELSE text END",
            params![entry, private],
        )?;
        Ok(())
    }

    pub(crate) fn add_image_text(&self, entry: i64, row: &ImageText) -> Result<()> {
        let sql = "INSERT INTO image_texts (entry_id, private, text) VALUES (?1, ?2, ?3)";
        self.db.execute(sql, params![entry, row.private, row.text])?;
        Ok(())
    }
}

/// Whether a backup is from a version that read images.
pub(crate) fn has_image_texts(db: &Connection) -> Result<bool> {
    Ok(db.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'image_texts'")?.exists([])?)
}

/// Reads the row of one entry of a backup.
pub(crate) fn image_text_of(db: &Connection, entry: i64) -> Result<Option<ImageText>> {
    if !has_image_texts(db)? {
        return Ok(None);
    }
    let mut statement = db.prepare_cached("SELECT private, text FROM image_texts WHERE entry_id = ?1")?;
    let row = statement.query_row([entry], |row| Ok(ImageText { private: row.get(0)?, text: row.get(1)? }));
    Ok(row.optional()?)
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, RgbaImage, Tab, filter_entries};

    use crate::Store;

    fn image(shade: u8) -> Captured {
        Captured::Image(RgbaImage { width: 1, height: 1, rgba: vec![shade, 0, 0, 255] })
    }

    fn unread(store: &Store) -> Option<[u8; 32]> {
        store.next_unread_image().unwrap().map(|image| image.hash)
    }

    #[test]
    fn an_image_is_found_by_its_text_with_or_without_accents() {
        let store = Store::open_in_memory().unwrap();
        store.record(&Captured::Text("hoá đơn".into()), 1).unwrap();
        assert_eq!(unread(&store), None, "text is not read");
        store.record(&image(1), 2).unwrap();
        store.record(&image(2), 3).unwrap();
        let next = store.next_unread_image().unwrap().unwrap();
        assert_eq!(next.hash, image(2).content_hash(), "newest first");
        assert_eq!(image::load_from_memory(&next.png).unwrap().width(), 1);
        store.set_image_text(&next.hash, Some("Tổng cộng\nĐường Trần Hưng Đạo")).unwrap();
        assert_eq!(unread(&store), Some(image(1).content_hash()));
        store.set_image_text(&image(1).content_hash(), Some("")).unwrap();
        assert_eq!(unread(&store), None, "one without text is not read again");

        let entries = store.list().unwrap();
        let found = |query| filter_entries(&entries, Tab::All, query).iter().map(|e| e.used_at).collect::<Vec<_>>();
        for query in ["tổng cộng", "TONG CONG", "đường đạo", "duong", "tồng"] {
            assert_eq!(found(query), [3], "{query}");
        }
        assert_eq!(found("tổng khác"), [0; 0]);
        assert_eq!(found("hoa don"), [0; 0], "copied text is searched as before");
        assert_eq!(found("hoá"), [1]);
    }

    #[test]
    fn a_private_image_is_never_handed_out() {
        let store = Store::open_in_memory().unwrap();
        let hash = image(1).content_hash();
        store.record_private(&image(1), 1).unwrap();
        assert_eq!(unread(&store), None);
        store.set_image_text(&hash, Some("secret")).unwrap();
        assert_eq!(store.list().unwrap()[0].image_text, "");
        store.record(&image(1), 2).unwrap();
        assert_eq!(unread(&store), None, "still private when copied again without the mark");
    }

    #[test]
    fn a_private_copy_makes_an_image_forget_its_text() {
        let store = Store::open_in_memory().unwrap();
        let hash = image(1).content_hash();
        store.record(&image(1), 1).unwrap();
        store.set_image_text(&hash, Some("secret")).unwrap();
        store.record(&image(1), 2).unwrap();
        assert_eq!(store.list().unwrap()[0].image_text, "secret", "an ordinary copy keeps it");
        store.record_private(&image(1), 3).unwrap();
        assert_eq!(store.list().unwrap()[0].image_text, "");
        assert_eq!(unread(&store), None);
    }

    #[test]
    fn text_of_a_deleted_image_does_not_reach_the_next_one() {
        let store = Store::open_in_memory().unwrap();
        let old = store.record(&image(1), 1).unwrap();
        let hash = unread(&store).unwrap();
        store.delete(old).unwrap();
        assert_eq!(store.record(&image(2), 2).unwrap(), old, "SQLite uses the id again");
        store.set_image_text(&hash, Some("old")).unwrap();
        assert_eq!(store.list().unwrap()[0].image_text, "");
        assert_eq!(unread(&store), Some(image(2).content_hash()));
    }

    #[test]
    fn images_from_before_the_mark_was_kept_are_read_only_once_copied_again() {
        let store = Store::open_in_memory().unwrap();
        store.record(&image(1), 1).unwrap();
        store.db.execute("DELETE FROM image_texts", []).unwrap();
        assert_eq!(unread(&store), None);
        store.record(&image(1), 2).unwrap();
        assert_eq!(unread(&store), Some(image(1).content_hash()));
    }
}
