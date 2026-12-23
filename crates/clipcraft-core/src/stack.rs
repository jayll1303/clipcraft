//! The paste stack: entries waiting to be pasted one by one, first added
//! first. It is active while it holds an entry and lives only in memory.

/// Entry ids in the order they will be pasted, each at most once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasteStack {
    ids: Vec<i64>,
    /// The entry pasted last. Programs that sync the clipboard can hand it
    /// back as a new copy, which must not queue it again.
    last_pasted: Option<i64>,
}

impl PasteStack {
    pub fn is_active(&self) -> bool {
        !self.ids.is_empty()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The entry pasted next.
    pub fn next(&self) -> Option<i64> {
        self.ids.first().copied()
    }

    /// 1 for the entry pasted next, 2 for the one after it, and so on.
    pub fn position(&self, id: i64) -> Option<usize> {
        self.ids.iter().position(|queued| *queued == id).map(|index| index + 1)
    }

    /// Adds the entry at the end, starting a stack if there is none, or
    /// takes it out if it is already queued.
    pub fn toggle(&mut self, id: i64) {
        if self.position(id).is_some() {
            self.retain(|queued| queued != id);
        } else {
            self.ids.push(id);
        }
    }

    /// Adds a new copy at the end of an active stack.
    pub fn add_copy(&mut self, id: i64) {
        if self.is_active() && self.position(id).is_none() && self.last_pasted != Some(id) {
            self.ids.push(id);
        }
    }

    /// The next entry was pasted: the one after it is next.
    pub fn advance(&mut self) {
        if self.is_active() {
            self.last_pasted = Some(self.ids.remove(0));
        }
        self.end_if_empty();
    }

    /// Drops entries that are gone from the history.
    pub fn retain(&mut self, exists: impl Fn(i64) -> bool) {
        self.ids.retain(|id| exists(*id));
        self.last_pasted = self.last_pasted.filter(|id| exists(*id));
        self.end_if_empty();
    }

    /// Cancels the stack.
    pub fn clear(&mut self) {
        *self = PasteStack::default();
    }

    fn end_if_empty(&mut self) {
        if self.ids.is_empty() {
            self.last_pasted = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PasteStack;

    fn stack(ids: &[i64]) -> PasteStack {
        let mut stack = PasteStack::default();
        ids.iter().for_each(|id| stack.toggle(*id));
        stack
    }

    #[test]
    fn entries_are_pasted_in_the_order_they_were_added() {
        let mut stack = stack(&[5, 3, 9]);
        assert_eq!([5, 3, 9, 1].map(|id| stack.position(id)), [Some(1), Some(2), Some(3), None]);
        for id in [5, 3, 9] {
            assert_eq!(stack.next(), Some(id));
            stack.advance();
        }
        assert!(!stack.is_active());
        stack.advance();
        assert_eq!(stack, PasteStack::default());
    }

    #[test]
    fn toggling_a_queued_entry_takes_it_out() {
        let mut stack = stack(&[5, 3, 9]);
        stack.toggle(3);
        assert_eq!((stack.position(9), stack.len()), (Some(2), 2));
        stack.toggle(3);
        assert_eq!(stack.position(3), Some(3), "added again at the end");
    }

    #[test]
    fn copies_join_only_an_active_stack_and_only_once() {
        let mut stack = PasteStack::default();
        stack.add_copy(1);
        assert!(!stack.is_active());
        stack.toggle(1);
        stack.add_copy(2);
        stack.add_copy(1);
        assert_eq!((stack.position(1), stack.position(2), stack.len()), (Some(1), Some(2), 2));
    }

    #[test]
    fn the_entry_just_pasted_does_not_come_back_as_a_copy() {
        let mut stack = stack(&[1, 2]);
        stack.advance();
        stack.add_copy(1);
        assert_eq!((stack.next(), stack.len()), (Some(2), 1));
        stack.toggle(1);
        assert_eq!(stack.position(1), Some(2), "unless the user adds it");
    }

    #[test]
    fn deleted_entries_leave_and_the_rest_move_up() {
        let mut stack = stack(&[1, 2, 3]);
        stack.retain(|id| id != 1);
        assert_eq!((stack.next(), stack.position(3)), (Some(2), Some(2)));
        stack.retain(|_| false);
        assert!(!stack.is_active());
    }

    #[test]
    fn cancelling_empties_the_stack() {
        let mut stack = stack(&[1, 2]);
        stack.advance();
        stack.clear();
        assert_eq!(stack, PasteStack::default());
    }
}
