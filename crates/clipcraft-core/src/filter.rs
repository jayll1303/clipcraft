//! Tabs and search over the history, matching the Win+V Panel Tweaks search:
//! a case-insensitive substring over the entry's text and label. Words read in
//! images are compared without accents too, as reading mistakes them most.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::entry::{Entry, EntryKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    All,
    Pinned,
    /// The entries of one collection, which the caller chooses.
    Collection,
    Images,
    Colors,
    Text,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::All, Tab::Pinned, Tab::Collection, Tab::Images, Tab::Colors, Tab::Text];

    pub fn title(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Pinned => "Pinned",
            Tab::Collection => "Collections",
            Tab::Images => "Images",
            Tab::Colors => "Colors",
            Tab::Text => "Text",
        }
    }

    pub fn next(self) -> Tab {
        let index = Tab::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Tab::ALL[(index + 1) % Tab::ALL.len()]
    }

    pub fn accepts(self, entry: &Entry) -> bool {
        match self {
            Tab::All | Tab::Collection => true,
            Tab::Pinned => entry.pinned,
            Tab::Images => entry.kind == EntryKind::Image,
            Tab::Colors => entry.kind == EntryKind::Color,
            Tab::Text => entry.kind == EntryKind::Text,
        }
    }
}

/// Lower case without accents: "Đỏ đậm" becomes "do dam".
pub fn fold(text: &str) -> String {
    let plain = text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase);
    plain.map(|c| if c == 'đ' { 'd' } else { c }).collect()
}

/// The entries the tab and query show, in their given order. Every
/// whitespace-separated word of the query must occur in the entry.
pub fn filter_entries<'a>(entries: impl IntoIterator<Item = &'a Entry>, tab: Tab, query: &str) -> Vec<&'a Entry> {
    let words: Vec<(String, String)> = query.split_whitespace().map(|word| (word.to_lowercase(), fold(word))).collect();
    entries
        .into_iter()
        .filter(|entry| tab.accepts(entry))
        .filter(|entry| {
            if words.is_empty() {
                return true;
            }
            let haystack = entry.search_text();
            words.iter().all(|(word, folded)| haystack.contains(word) || entry.image_text.contains(folded))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Tab, filter_entries, fold};
    use crate::entry::{Captured, Entry};

    fn entry(id: i64, text: &str, pinned: bool) -> Entry {
        Entry {
            id,
            kind: Captured::Text(text.to_owned()).kind(),
            text: text.to_owned(),
            label: None,
            pinned,
            created_at: 0,
            used_at: 0,
            image: None,
            rich: false,
            image_text: String::new(),
        }
    }

    fn ids(entries: Vec<&Entry>) -> Vec<i64> {
        entries.into_iter().map(|e| e.id).collect()
    }

    #[test]
    fn search_is_case_insensitive_and_needs_every_word() {
        let entries = [entry(1, "Cinematic lighting, soft shadow", false), entry(2, "soft pastel", false)];
        assert_eq!(ids(filter_entries(&entries, Tab::All, "SOFT")), [1, 2]);
        assert_eq!(ids(filter_entries(&entries, Tab::All, "soft  cinematic")), [1]);
        assert_eq!(ids(filter_entries(&entries, Tab::All, "   ")), [1, 2]);
    }

    #[test]
    fn search_matches_labels() {
        let mut labelled = entry(1, "sk-proj-xyz", false);
        labelled.label = Some("Staging key".into());
        assert_eq!(ids(filter_entries(&[labelled], Tab::All, "staging")), [1]);
    }

    #[test]
    fn words_in_images_match_without_accents() {
        assert_eq!(fold("Đường Trần HƯNG Đạo 1.250.000"), "duong tran hung dao 1.250.000");
        let image = Entry { label: Some("Bill".into()), image_text: fold("Hoá đơn"), ..entry(1, "", false) };
        let entries = [image, entry(2, "hoá đơn", false)];
        assert_eq!(ids(filter_entries(&entries, Tab::All, "HÓA đơn")), [1]);
        assert_eq!(ids(filter_entries(&entries, Tab::All, "hoa bill")), [1], "text and label together");
        assert_eq!(ids(filter_entries(&entries, Tab::All, "hoá")), [1, 2]);
        assert!(filter_entries(&entries, Tab::All, "phiếu").is_empty());
    }

    #[test]
    fn tabs_filter_by_kind_and_pin() {
        let entries = [entry(1, "#FF6842", true), entry(2, "hello", false)];
        assert_eq!(ids(filter_entries(&entries, Tab::Pinned, "")), [1]);
        assert_eq!(ids(filter_entries(&entries, Tab::Colors, "")), [1]);
        assert_eq!(ids(filter_entries(&entries, Tab::Text, "")), [2]);
        assert!(filter_entries(&entries, Tab::Images, "").is_empty());
        assert_eq!(Tab::Text.next(), Tab::All);
    }
}
