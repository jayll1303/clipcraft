//! Collections in the history file. Entries in one are kept by clean-up.

use clipcraft_core::Collection;
use rusqlite::{Connection, ErrorCode, params};

use crate::{Result, Store, StoreError, clean_label};

impl Store {
    /// Every collection by name, its entries in the order they were added.
    pub fn collections(&self) -> Result<Vec<Collection>> {
        read_collections(&self.db)
    }

    /// Returns the new collection's id. The name is trimmed and cut like a
    /// label; case does not tell names apart.
    pub fn create_collection(&self, name: &str, now: i64) -> Result<i64> {
        let name = clean_label(name).ok_or(StoreError::NoName)?;
        let created = self.db.execute("INSERT INTO collections (name, created_at) VALUES (?1, ?2)", params![name, now]);
        created.map_err(name_taken)?;
        Ok(self.db.last_insert_rowid())
    }

    /// Creates a collection that starts with the entry, or, on an error, none.
    pub fn create_collection_with(&self, name: &str, entry: i64, now: i64) -> Result<i64> {
        let transaction = self.db.unchecked_transaction()?;
        let collection = self.create_collection(name, now)?;
        self.set_collected(collection, entry, true)?;
        transaction.commit()?;
        Ok(collection)
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_label(name).ok_or(StoreError::NoName)?;
        self.db.execute("UPDATE collections SET name = ?2 WHERE id = ?1", params![id, name]).map_err(name_taken)?;
        Ok(())
    }

    /// Deletes the collection; its entries stay in the history.
    pub fn delete_collection(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM collections WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Puts the entry at the end of the collection, or takes it out.
    pub fn set_collected(&self, collection: i64, entry: i64, collected: bool) -> Result<()> {
        let sql = if collected {
            "INSERT INTO collection_entries (collection_id, entry_id, position)
             SELECT ?1, ?2, coalesce(max(position), 0) + 1 FROM collection_entries WHERE collection_id = ?1
             ON CONFLICT (collection_id, entry_id) DO NOTHING"
        } else {
            "DELETE FROM collection_entries WHERE collection_id = ?1 AND entry_id = ?2"
        };
        self.db.execute(sql, [collection, entry])?;
        Ok(())
    }
}

fn name_taken(e: rusqlite::Error) -> StoreError {
    if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) { StoreError::NameTaken } else { e.into() }
}

pub(crate) fn read_collections(db: &Connection) -> Result<Vec<Collection>> {
    let mut statement = db.prepare("SELECT id, name FROM collections ORDER BY name COLLATE NOCASE")?;
    let mut entries =
        db.prepare("SELECT entry_id FROM collection_entries WHERE collection_id = ?1 ORDER BY position, entry_id")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut collections = Vec::new();
    for row in rows {
        let (id, name) = row?;
        let entries = entries.query_map([id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        collections.push(Collection { id, name, entries });
    }
    Ok(collections)
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, Collection, Retention, RgbaImage};

    use crate::{Store, StoreError};

    fn store_with(texts: &[&str]) -> (Store, Vec<i64>) {
        let store = Store::open_in_memory().unwrap();
        let ids = texts.iter().map(|text| store.record(&Captured::Text((*text).into()), 1).unwrap()).collect();
        (store, ids)
    }

    #[test]
    fn entries_can_be_added_to_and_removed_from_collections() {
        let (store, ids) = store_with(&["a", "b", "c"]);
        let brand = store.create_collection("  Brand ", 1).unwrap();
        let ads = store.create_collection_with("ads", ids[0], 1).unwrap();
        for id in [ids[2], ids[0], ids[2]] {
            store.set_collected(brand, id, true).unwrap();
        }
        let collection = |id, name: &str, entries: &[i64]| Collection { id, name: name.into(), entries: entries.into() };
        assert_eq!(store.collections().unwrap(), [
            collection(ads, "ads", &[ids[0]]),
            collection(brand, "Brand", &[ids[2], ids[0]]),
        ]);
        store.set_collected(brand, ids[2], false).unwrap();
        assert_eq!(store.record(&Captured::Text("a".into()), 5).unwrap(), ids[0], "copied again: still the same entry");
        store.set_collected(brand, ids[1], true).unwrap();
        assert_eq!(store.collections().unwrap()[1].entries, [ids[0], ids[1]]);
        store.delete(ids[0]).unwrap();
        assert_eq!(store.collections().unwrap()[1].entries, [ids[1]], "deleted everywhere");
        assert_eq!(store.collections().unwrap()[0].entries, [0; 0]);
    }

    #[test]
    fn names_are_unique_and_never_empty() {
        let (store, ids) = store_with(&["a"]);
        let brand = store.create_collection("Brand", 1).unwrap();
        let other = store.create_collection("Other", 1).unwrap();
        assert!(matches!(store.create_collection_with("brand", ids[0], 1), Err(StoreError::NameTaken)));
        assert!(matches!(store.create_collection(" ", 1), Err(StoreError::NoName)));
        assert!(matches!(store.rename_collection(other, "BRAND"), Err(StoreError::NameTaken)));
        assert!(matches!(store.rename_collection(other, ""), Err(StoreError::NoName)));
        store.rename_collection(brand, "BRAND").unwrap();
        let names: Vec<String> = store.collections().unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["BRAND", "Other"]);
        assert!(store.create_collection_with("New", 999, 1).is_err(), "no such entry");
        assert_eq!(store.collections().unwrap().len(), 2, "nor a collection without it");
    }

    #[test]
    fn clean_up_keeps_what_is_in_a_collection_until_it_is_taken_out() {
        let store = Store::open_in_memory().unwrap();
        let image = Captured::Image(RgbaImage { width: 2, height: 1, rgba: vec![9; 8] });
        let ids = [Captured::Text("snippet".into()), image, Captured::Text("loose".into())]
            .map(|content| store.record(&content, 1).unwrap());
        let brand = store.create_collection("Brand", 1).unwrap();
        store.set_collected(brand, ids[0], true).unwrap();
        store.set_collected(brand, ids[1], true).unwrap();
        let left = || store.list().unwrap().iter().rev().map(|e| e.id).collect::<Vec<_>>();

        let one = Retention { max_items: 1, max_image_bytes: 0, ..Retention::default() };
        assert_eq!(store.prune(&one, 2).unwrap(), 0, "they do not count towards the limits");
        let nothing = Retention { max_items: 0, max_age_secs: 0, max_image_bytes: 0 };
        assert_eq!(store.prune(&nothing, 1_000_000).unwrap(), 1);
        assert_eq!(left(), ids[..2]);
        assert_eq!(store.clear_unpinned().unwrap(), 0);

        store.delete_collection(brand).unwrap();
        assert_eq!((store.collections().unwrap(), left()), (vec![], ids[..2].to_vec()), "its entries stay for now");
        assert_eq!(store.prune(&nothing, 1_000_000).unwrap(), 2, "and are cleaned up like any other");
    }

    #[test]
    fn a_version_two_history_gains_collections_and_loses_nothing() {
        let dir = std::env::temp_dir().join(format!("clipcraft-version-two-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.sqlite3");
        // As ClipCraft 0.3.0 creates it.
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE entries (id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, text TEXT NOT NULL, label TEXT,
                 pinned INTEGER NOT NULL DEFAULT 0, hash BLOB NOT NULL UNIQUE, created_at INTEGER NOT NULL,
                 used_at INTEGER NOT NULL, width INTEGER, height INTEGER, png BLOB, thumb BLOB, html TEXT);
                 CREATE INDEX entries_used_at ON entries (used_at DESC);
                 INSERT INTO entries VALUES (5, 0, 'old', 'Label', 1, x'05', 1, 2, NULL, NULL, NULL, NULL, '<b>old</b>');
                 INSERT INTO entries VALUES (6, 1, '#FF6842', NULL, 0, x'06', 3, 4, NULL, NULL, NULL, NULL, NULL);
                 INSERT INTO entries VALUES (7, 2, '', NULL, 0, x'07', 5, 6, 8, 9, x'AA', x'BB', NULL);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let entries = store.list().unwrap();
            let shown: Vec<_> = entries.iter().map(|e| (e.id, e.text.as_str(), e.label.as_deref(), e.pinned, e.rich)).collect();
            assert_eq!(shown, [(7, "", None, false, false), (6, "#FF6842", None, false, false), (5, "old", Some("Label"), true, true)]);
            assert_eq!((entries[2].created_at, entries[2].used_at), (1, 2));
            assert_eq!((store.image_png(7).unwrap(), store.thumbnail(7).unwrap()), (Some(vec![0xAA]), Some(vec![0xBB])));
            let version: i64 = store.db.pragma_query_value(None, "user_version", |row| row.get(0)).unwrap();
            assert_eq!(version, crate::SCHEMA_VERSION);
            assert_eq!(store.next_unread_image().unwrap(), None, "nobody knows whether it was private");
            if store.collections().unwrap().is_empty() {
                store.create_collection_with("Brand", 6, 7).unwrap();
            }
            assert_eq!(store.collections().unwrap()[0].entries, [6], "still there when opened again");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
