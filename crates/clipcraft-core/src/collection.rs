//! Collections: named groups of history entries.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    /// Ids of its entries, in the order they were added.
    pub entries: Vec<i64>,
}
