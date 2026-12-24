//! Which entries to delete so the history stays within its count, age and
//! image-size limits. Pinned entries and those in a collection are never
//! removed and do not count.

use std::cmp::Reverse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// Most entries kept besides pinned ones and those in a collection. The other
    /// limits leave out the same ones.
    pub max_items: usize,
    /// Entries not used for this many seconds are removed.
    pub max_age_secs: i64,
    /// Total PNG bytes of images kept.
    pub max_image_bytes: u64,
}

impl Default for Retention {
    fn default() -> Self {
        Retention { max_items: 500, max_age_secs: 30 * 24 * 60 * 60, max_image_bytes: 256 * 1024 * 1024 }
    }
}

/// The facts about an entry that retention looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PruneCandidate {
    pub id: i64,
    /// Pinned or in a collection.
    pub kept: bool,
    /// Added by a restore and not used since. Goes before the user's own
    /// entries when there are too many.
    pub restored: bool,
    pub used_at: i64,
    pub image_bytes: u64,
}

impl Retention {
    /// Ids to delete. `entries` may be in any order; newer entries win,
    /// after those of the user.
    pub fn select_for_pruning(&self, entries: &[PruneCandidate], now: i64) -> Vec<i64> {
        let mut loose: Vec<&PruneCandidate> = entries.iter().filter(|e| !e.kept).collect();
        loose.sort_by_key(|e| (e.restored, Reverse(e.used_at), Reverse(e.id)));

        let mut kept = 0usize;
        let mut image_bytes = 0u64;
        let mut doomed = Vec::new();
        for entry in loose {
            let too_old = now - entry.used_at > self.max_age_secs;
            let over_count = kept >= self.max_items;
            let over_bytes = entry.image_bytes > 0 && image_bytes + entry.image_bytes > self.max_image_bytes;
            if too_old || over_count || over_bytes {
                doomed.push(entry.id);
            } else {
                kept += 1;
                image_bytes += entry.image_bytes;
            }
        }
        doomed
    }
}

#[cfg(test)]
mod tests {
    use super::{PruneCandidate, Retention};

    fn candidate(id: i64, used_at: i64, image_bytes: u64) -> PruneCandidate {
        PruneCandidate { id, kept: false, restored: false, used_at, image_bytes }
    }

    #[test]
    fn keeps_newest_within_count() {
        let retention = Retention { max_items: 2, ..Retention::default() };
        let entries = [candidate(1, 10, 0), candidate(2, 30, 0), candidate(3, 20, 0)];
        assert_eq!(retention.select_for_pruning(&entries, 30), [1]);
    }

    #[test]
    fn drops_entries_past_max_age() {
        let retention = Retention { max_age_secs: 100, ..Retention::default() };
        let entries = [candidate(1, 0, 0), candidate(2, 950, 0)];
        assert_eq!(retention.select_for_pruning(&entries, 1000), [1]);
    }

    #[test]
    fn image_budget_keeps_newer_images_and_all_text() {
        let retention = Retention { max_image_bytes: 100, ..Retention::default() };
        let entries = [candidate(1, 3, 60), candidate(2, 2, 60), candidate(3, 1, 0)];
        assert_eq!(retention.select_for_pruning(&entries, 3), [2]);
    }

    #[test]
    fn restored_entries_make_room_before_the_users_own() {
        let retention = Retention { max_items: 2, max_age_secs: 100, max_image_bytes: 60 };
        let restored = |id, used_at, bytes| PruneCandidate { restored: true, ..candidate(id, used_at, bytes) };
        let entries = [restored(1, 90, 0), candidate(2, 10, 60), restored(3, 95, 60), candidate(4, 5, 0)];
        assert_eq!(retention.select_for_pruning(&entries, 100), [3, 1]);
        assert_eq!(retention.select_for_pruning(&[restored(1, 0, 0)], 101), [1], "they age like the others");
    }

    #[test]
    fn never_prunes_what_is_kept() {
        let retention = Retention { max_items: 0, max_age_secs: 0, max_image_bytes: 0 };
        let kept = PruneCandidate { kept: true, ..candidate(1, 0, 500) };
        assert!(retention.select_for_pruning(&[kept], 1_000_000).is_empty());
    }
}
