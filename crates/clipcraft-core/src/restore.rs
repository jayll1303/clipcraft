//! What restoring a backup changes in the history. A restore only adds
//! entries, pins, labels and collections: nothing in the history is deleted,
//! unpinned or taken out of a collection.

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
    /// An image whose text must not be read.
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionState {
    /// Names that differ only in the case of the letters A to Z are the same.
    pub name: String,
    /// Ids of its entries, in order.
    pub entries: Vec<i64>,
}

/// A history, here or in a backup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryState {
    pub entries: Vec<EntryState>,
    pub collections: Vec<CollectionState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreChange {
    /// Add the backup's entry with this id.
    Add { backup_id: i64, used_at: i64 },
    /// Give the entry that is already here this pin and label.
    Update { id: i64, pinned: bool, label: Option<String> },
    /// Never read the text in the image that is already here.
    MarkPrivate { id: i64 },
    AddCollection { name: String },
    /// Put the entry with this content at the end of the collection.
    Collect { collection: String, hash: [u8; 32] },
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
    /// Images already here that become private.
    pub made_private: usize,
    /// New collections.
    pub collections: usize,
    /// Entries put in a collection that is already here.
    pub collected: usize,
    /// Entries the history has no room for.
    pub left_out: usize,
}

impl RestoreSummary {
    /// Whether the history stays exactly as it is.
    pub fn changes_nothing(&self) -> bool {
        self.added + self.pinned + self.labelled + self.made_private + self.collections + self.collected == 0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestorePlan {
    /// To be made in this order. Added entries are ordered oldest first.
    pub changes: Vec<RestoreChange>,
    pub summary: RestoreSummary,
}

/// Compares the history with a backup.
///
/// Entries that are neither pinned nor in a collection are added, newest first,
/// only while they fit the limits of `retention`, so the next clean-up removes
/// nothing to make room for them. Entries that are old by now count as used half
/// the maximum age ago, or that clean-up would remove what was just restored.
pub fn plan_restore(here: &HistoryState, backup: &HistoryState, retention: &Retention, now: i64) -> RestorePlan {
    let mut plan = RestorePlan::default();
    let here_by_hash: HashMap<&[u8; 32], &EntryState> = here.entries.iter().map(|e| (&e.hash, e)).collect();
    let mut kept = kept_hashes(here);
    kept.extend(kept_hashes(backup));

    let mut missing = Vec::new();
    for entry in &backup.entries {
        match here_by_hash.get(&entry.hash) {
            Some(existing) => plan_update(&mut plan, existing, entry),
            None => missing.push(entry),
        }
    }

    let loose = here.entries.iter().filter(|e| !kept.contains(&e.hash));
    let (mut count, mut image_bytes) = loose.fold((0, 0), |(count, bytes), e| (count + 1, bytes + e.image_bytes));
    missing.sort_by(|a, b| b.used_at.cmp(&a.used_at).then(b.id.cmp(&a.id)));
    let oldest = now - retention.max_age_secs / 2;
    let mut additions = Vec::new();
    for entry in missing {
        if !kept.contains(&entry.hash) {
            let too_many = count >= retention.max_items;
            let too_big = entry.image_bytes > 0 && image_bytes + entry.image_bytes > retention.max_image_bytes;
            if too_many || too_big {
                plan.summary.left_out += 1;
                continue;
            }
            count += 1;
            image_bytes += entry.image_bytes;
        }
        plan.summary.added += 1;
        plan.summary.added_images += usize::from(entry.image_bytes > 0);
        additions.push(RestoreChange::Add { backup_id: entry.id, used_at: entry.used_at.clamp(oldest, now) });
    }
    plan.changes.extend(additions.into_iter().rev());
    plan_collections(&mut plan, here, backup);
    plan
}

/// The entries that no limit applies to.
fn kept_hashes(history: &HistoryState) -> HashSet<[u8; 32]> {
    let collected: HashSet<i64> = history.collections.iter().flat_map(|c| c.entries.iter().copied()).collect();
    history.entries.iter().filter(|e| e.pinned || collected.contains(&e.id)).map(|e| e.hash).collect()
}

/// The pin, label and private mark that an entry already here gets from the
/// backup.
fn plan_update(plan: &mut RestorePlan, existing: &EntryState, entry: &EntryState) {
    let pins = entry.pinned && !existing.pinned;
    let labels = entry.label.is_some() && entry.label != existing.label;
    plan.summary.pinned += usize::from(pins);
    if labels {
        plan.summary.labelled += 1;
        plan.summary.relabelled += usize::from(existing.label.is_some());
    }
    if pins || labels {
        let label = entry.label.clone().or_else(|| existing.label.clone());
        plan.changes.push(RestoreChange::Update { id: existing.id, pinned: existing.pinned || pins, label });
    }
    if entry.private && !existing.private {
        plan.summary.made_private += 1;
        plan.changes.push(RestoreChange::MarkPrivate { id: existing.id });
    }
}

fn plan_collections(plan: &mut RestorePlan, here: &HistoryState, backup: &HistoryState) {
    let hashes = |history: &HistoryState| -> HashMap<i64, [u8; 32]> {
        history.entries.iter().map(|e| (e.id, e.hash)).collect()
    };
    let (here_hashes, backup_hashes) = (hashes(here), hashes(backup));
    for collection in &backup.collections {
        let existing = here.collections.iter().find(|c| c.name.eq_ignore_ascii_case(&collection.name));
        let name = existing.map_or(&collection.name, |c| &c.name);
        if existing.is_none() {
            plan.summary.collections += 1;
            plan.changes.push(RestoreChange::AddCollection { name: name.clone() });
        }
        let inside: HashSet<&[u8; 32]> =
            existing.into_iter().flat_map(|c| &c.entries).filter_map(|id| here_hashes.get(id)).collect();
        for hash in collection.entries.iter().filter_map(|id| backup_hashes.get(id)).filter(|hash| !inside.contains(hash)) {
            plan.summary.collected += usize::from(existing.is_some());
            plan.changes.push(RestoreChange::Collect { collection: name.clone(), hash: *hash });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CollectionState, EntryState, HistoryState, RestoreChange, RestorePlan, RestoreSummary};
    use crate::Retention;

    const DAY: i64 = 24 * 60 * 60;
    const NOW: i64 = 1000 * DAY;

    /// Without collections.
    fn plan_restore(here: &[EntryState], backup: &[EntryState], retention: &Retention, now: i64) -> RestorePlan {
        let history = |entries: &[EntryState]| HistoryState { entries: entries.into(), collections: vec![] };
        super::plan_restore(&history(here), &history(backup), retention, now)
    }

    fn entry(id: i64, content: u8) -> EntryState {
        EntryState { id, hash: [content; 32], pinned: false, label: None, used_at: NOW - id, image_bytes: 0, private: false }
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
                _ => None,
            })
            .collect();
        assert_eq!(added, [6, 4], "pinned ones always fit");
        assert_eq!(plan.summary, RestoreSummary { added: 2, added_images: 1, left_out: 2, ..Default::default() });
    }

    #[test]
    fn collections_are_added_or_completed_and_their_entries_always_fit() {
        let full = Retention { max_items: 0, ..Retention::default() };
        let collection = |name: &str, entries: &[i64]| CollectionState { name: name.into(), entries: entries.into() };
        let here = HistoryState {
            entries: vec![entry(1, 1), entry(2, 2)],
            collections: vec![collection("Brand", &[1]), collection("Mine", &[2])],
        };
        let backup = HistoryState {
            entries: vec![entry(11, 1), entry(12, 2), entry(13, 3), entry(14, 4)],
            collections: vec![collection("brand", &[13, 11, 12]), collection("New", &[13]), collection("Empty", &[])],
        };
        let plan = super::plan_restore(&here, &backup, &full, NOW);
        let add = |name: &str| RestoreChange::AddCollection { name: name.into() };
        let collect = |name: &str, content| RestoreChange::Collect { collection: name.into(), hash: [content; 32] };
        assert_eq!(plan.changes, [
            RestoreChange::Add { backup_id: 13, used_at: NOW - 13 },
            collect("Brand", 3),
            collect("Brand", 2),
            add("New"),
            collect("New", 3),
            add("Empty"),
        ]);
        let summary = RestoreSummary { added: 1, collections: 2, collected: 2, left_out: 1, ..Default::default() };
        assert_eq!(plan.summary, summary);
        assert!(super::plan_restore(&backup, &backup, &full, NOW).summary.changes_nothing());
    }

    #[test]
    fn entries_in_a_collection_take_no_room() {
        let retention = Retention { max_items: 1, ..Retention::default() };
        let collections = vec![CollectionState { name: "Mine".into(), entries: vec![1] }];
        let here = HistoryState { entries: vec![entry(1, 1)], collections };
        let backup = HistoryState { entries: vec![entry(12, 2)], collections: vec![] };
        assert_eq!(super::plan_restore(&here, &backup, &retention, NOW).summary.added, 1);
    }
}
