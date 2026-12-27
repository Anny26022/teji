use std::collections::HashMap;
use std::hash::Hash;

/// Rows the user changed that no refresh has shown yet, and whether the change was
/// answered. A form filled from such a row would undo the change.
#[derive(Debug, Clone)]
pub(super) struct RecentWrites<K>(HashMap<K, bool>);

impl<K> Default for RecentWrites<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Eq + Hash> RecentWrites<K> {
    pub(super) fn sent(&mut self, row: K) {
        self.0.insert(row, false);
    }

    /// Also after an error: the change may still have been made. The app sends one
    /// change to a book at a time, except for alerts.
    pub(super) fn answered(&mut self, is_row: impl Fn(&K) -> bool) {
        for (row, answered) in &mut self.0 {
            *answered |= is_row(row);
        }
    }

    /// These rows were read after every answer so far.
    pub(super) fn refreshed(&mut self, is_fresh: impl Fn(&K) -> bool) {
        self.0.retain(|row, answered| !*answered || !is_fresh(row));
    }

    /// The row on screen already has the change.
    pub(super) fn shown(&mut self, row: &K) {
        self.0.remove(row);
    }

    pub(super) fn contains(&self, row: &K) -> bool {
        self.0.contains_key(row)
    }
}
