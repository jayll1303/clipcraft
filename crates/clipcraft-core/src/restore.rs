//! What restoring a backup changes in the history. A restore only adds
//! entries, pins and labels: nothing in the history is deleted or unpinned.

use std::collections::{HashMap, HashSet};

use crate::Retention;

/// The facts about an entry, here or in a backup, that a restore looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryState {
    pub id: i64,
    /// Equal for the same content; see [`crate::Captured::content_hash`].
    pub hash: [u8; 32],
    pub pinned: bool,
    pub label: Option<String>,
    pub used_at: i64,
    /// Bytes of the stored PNG; 0 for text.
    pub image_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreChange {
    /// Add the backup's entry with this id.
    Add { backup_id: i64, used_at: i64 },
    /// Give the entry that is already here this pin and label.
    Update { id: i64, pinned: bool, label: Option<String> },
}

/// What a restore does, in numbers of entries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    pub added: usize,
    /// How many of the added ones are images.
    pub added_images: usize,
    /// Entries already here that become pinned.
    pub pinned: usize,
    /// Entries already here that get the backup's label.
    pub labelled: usize,
    /// How many of those had another label.
    pub relabelled: usize,
    /// Unpinned entries the history has no room for.
    pub left_out: usize,
}

impl RestoreSummary {
    /// Whether the history stays exactly as it is.
    pub fn changes_nothing(&self) -> bool {
        self.added + self.pinned + self.labelled == 0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestorePlan {
    /// Additions are ordered oldest first.
    pub changes: Vec<RestoreChange>,
    pub summary: RestoreSummary,
}

/// Compares the history with a backup.
///
/// Unpinned entries are added, newest first, only while they fit the limits of
/// `retention`, so the next clean-up removes nothing to make room for them.
/// Entries that are old by now count as used half the maximum age ago, or that
/// clean-up would remove what was just restored.
pub fn plan_restore(here: &[EntryState], backup: &[EntryState], retention: &Retention, now: i64) -> RestorePlan {
    let mut plan = RestorePlan::default();
    let pinned: HashSet<&[u8; 32]> = here.iter().chain(backup).filter(|e| e.pinned).map(|e| &e.hash).collect();
    let unpinned_here = here.iter().filter(|e| !pinned.contains(&e.hash));
    let (mut unpinned, mut image_bytes) = unpinned_here.fold((0, 0), |(count, bytes), e| (count + 1, bytes + e.image_bytes));

    let by_hash: HashMap<&[u8; 32], &EntryState> = here.iter().map(|e| (&e.hash, e)).collect();
    let mut missing = Vec::new();
    for entry in backup {
        let Some(existing) = by_hash.get(&entry.hash) else {
            missing.push(entry);
            continue;
        };
        let pins = entry.pinned && !existing.pinned;
        let labels = entry.label.is_some() && entry.label != existing.label;
        if pins {
            plan.summary.pinned += 1;
        }
        if labels {
            plan.summary.labelled += 1;
            plan.summary.relabelled += usize::from(existing.label.is_some());
        }
        if pins || labels {
            let label = entry.label.clone().or_else(|| existing.label.clone());
            plan.changes.push(RestoreChange::Update { id: existing.id, pinned: existing.pinned || pins, label });
        }
    }

    missing.sort_by(|a, b| b.used_at.cmp(&a.used_at).then(b.id.cmp(&a.id)));
    let oldest = now - retention.max_age_secs / 2;
    let mut additions = Vec::new();
    for entry in missing {
        if !entry.pinned {
            let too_many = unpinned >= retention.max_items;
            let too_big = entry.image_bytes > 0 && image_bytes + entry.image_bytes > retention.max_image_bytes;
            if too_many || too_big {
                plan.summary.left_out += 1;
                continue;
            }
            unpinned += 1;
            image_bytes += entry.image_bytes;
        }
        plan.summary.added += 1;
        plan.summary.added_images += usize::from(entry.image_bytes > 0);
        additions.push(RestoreChange::Add { backup_id: entry.id, used_at: entry.used_at.clamp(oldest, now) });
    }
    plan.changes.extend(additions.into_iter().rev());
    plan
}

#[cfg(test)]
mod tests {
    use super::{EntryState, RestoreChange, RestoreSummary, plan_restore};
    use crate::Retention;

    const DAY: i64 = 24 * 60 * 60;
    const NOW: i64 = 1000 * DAY;

    fn entry(id: i64, content: u8) -> EntryState {
        EntryState { id, hash: [content; 32], pinned: false, label: None, used_at: NOW - id, image_bytes: 0 }
    }

    fn labelled(id: i64, content: u8, label: &str) -> EntryState {
        EntryState { label: Some(label.into()), ..entry(id, content) }
    }

    #[test]
    fn the_same_history_changes_nothing() {
        let entries = [entry(1, 1), EntryState { pinned: true, ..labelled(2, 2, "Two") }];
        let plan = plan_restore(&entries, &entries, &Retention::default(), NOW);
        assert_eq!(plan, Default::default());
        assert!(plan.summary.changes_nothing());
    }

    #[test]
    fn pins_and_labels_come_back_and_none_go() {
        let here = [entry(1, 1), labelled(2, 2, "New"), EntryState { pinned: true, ..labelled(3, 3, "Mine") }, entry(4, 4)];
        let backup = [EntryState { pinned: true, ..entry(11, 1) }, labelled(12, 2, "Old"), entry(13, 3), labelled(14, 4, "Four")];
        let plan = plan_restore(&here, &backup, &Retention::default(), NOW);
        let update = |id, pinned, label: Option<&str>| RestoreChange::Update { id, pinned, label: label.map(Into::into) };
        assert_eq!(plan.changes, [update(1, true, None), update(2, false, Some("Old")), update(4, false, Some("Four"))]);
        assert_eq!(plan.summary, RestoreSummary { pinned: 1, labelled: 2, relabelled: 1, ..Default::default() });
    }

    #[test]
    fn missing_entries_are_added_oldest_first_and_old_ones_stay_a_while() {
        let backup = [entry(1, 1), EntryState { used_at: NOW - 400 * DAY, image_bytes: 9, ..entry(2, 2) }];
        let retention = Retention::default();
        let plan = plan_restore(&[], &backup, &retention, NOW);
        let used_at = NOW - retention.max_age_secs / 2;
        assert_eq!(plan.changes, [
            RestoreChange::Add { backup_id: 2, used_at },
            RestoreChange::Add { backup_id: 1, used_at: NOW - 1 },
        ]);
        assert_eq!(plan.summary, RestoreSummary { added: 2, added_images: 1, ..Default::default() });
        let future = [EntryState { used_at: NOW + DAY, ..entry(3, 3) }];
        let plan = plan_restore(&[], &future, &retention, NOW);
        assert_eq!(plan.changes, [RestoreChange::Add { backup_id: 3, used_at: NOW }]);
    }

    #[test]
    fn unpinned_entries_fill_only_the_room_that_is_left() {
        let retention = Retention { max_items: 3, max_image_bytes: 100, ..Retention::default() };
        let here = [entry(1, 1), EntryState { image_bytes: 60, ..entry(2, 2) }];
        let image = |id, content| EntryState { image_bytes: 60, ..entry(id, content) };
        let backup = [image(3, 3), entry(4, 4), entry(5, 5), EntryState { pinned: true, ..image(6, 6) }];
        let plan = plan_restore(&here, &backup, &retention, NOW);
        let added: Vec<i64> = plan
            .changes
            .iter()
            .filter_map(|change| match change {
                RestoreChange::Add { backup_id, .. } => Some(*backup_id),
                RestoreChange::Update { .. } => None,
            })
            .collect();
        assert_eq!(added, [6, 4], "pinned ones always fit");
        assert_eq!(plan.summary, RestoreSummary { added: 2, added_images: 1, left_out: 2, ..Default::default() });
    }
}
