//! Stable model indices for rows: a row keeps its slot for life, so Slint animates
//! its `y` instead of recreating it. Freed slots are reused.

use crate::layout::RowKey;
use std::collections::HashMap;

#[derive(Default)]
pub struct SlotMap {
    by_key: HashMap<RowKey, usize>,
    keys: Vec<Option<RowKey>>,
}

impl SlotMap {
    pub fn slot(&mut self, k: RowKey) -> usize {
        if let Some(&s) = self.by_key.get(&k) { return s; }
        let s = match self.keys.iter().position(|x| x.is_none()) {
            Some(free) => { self.keys[free] = Some(k); free }
            None => { self.keys.push(Some(k)); self.keys.len() - 1 }
        };
        self.by_key.insert(k, s);
        s
    }
    pub fn release(&mut self, k: RowKey) {
        if let Some(s) = self.by_key.remove(&k) { self.keys[s] = None; }
    }
    /// Slot already assigned to `k`, without allocating.
    pub fn slot_of(&self, k: RowKey) -> Option<usize> {
        self.by_key.get(&k).copied()
    }
    pub fn key(&self, slot: usize) -> Option<RowKey> {
        self.keys.get(slot).copied().flatten()
    }
    /// Number of slots ever allocated (model length).
    pub fn len(&self) -> usize {
        self.keys.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::RowKey;

    #[test]
    fn slots_stable_and_reused() {
        let mut m = SlotMap::default();
        let a = m.slot(RowKey::Task(1));
        let b = m.slot(RowKey::Header(2));
        assert_ne!(a, b);
        assert_eq!(m.slot(RowKey::Task(1)), a);
        assert_eq!(m.key(b), Some(RowKey::Header(2)));
        assert_eq!(m.slot_of(RowKey::Header(2)), Some(b));
        assert_eq!(m.slot_of(RowKey::NewSection), None);
        m.release(RowKey::Task(1));
        assert_eq!(m.key(a), None);
        assert_eq!(m.slot(RowKey::Task(7)), a);
        assert_eq!(m.len(), 2);
    }
}
