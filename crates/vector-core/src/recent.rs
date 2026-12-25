//! A cache that forgets what has not been used for a while.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

/// Values by key, each with the room it takes. They lie in two halves: when the new one is full
/// it becomes the old one, and what is left in the old one goes. A value asked for moves to the new
/// half, so all that is used again and again stays as long as it fits in one half, and what a drawing
/// no longer has is forgotten.
pub struct Recent<K, V> {
    new: HashMap<K, (V, usize)>,
    old: HashMap<K, (V, usize)>,
    /// The room of one half, and how much of the new one is used.
    room: usize,
    used: usize,
}

impl<K: Hash + Eq, V> Recent<K, V> {
    pub fn new(room: usize) -> Self {
        Recent { new: HashMap::new(), old: HashMap::new(), room, used: 0 }
    }

    pub fn get<Q: Hash + Eq + ?Sized>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        if !self.new.contains_key(key) {
            let (k, (v, size)) = self.old.remove_entry(key)?;
            self.put(k, v, size);
        }
        self.new.get(key).map(|(v, _)| v)
    }

    pub fn put(&mut self, key: K, value: V, size: usize) {
        if self.used >= self.room {
            self.old = std::mem::take(&mut self.new);
            self.used = 0;
        }
        self.used += size;
        if let Some((_, before)) = self.new.insert(key, (value, size)) {
            self.used -= before;
        }
    }

    pub fn clear(&mut self) {
        self.new.clear();
        self.old.clear();
        self.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_use_stays() {
        let mut c: Recent<String, usize> = Recent::new(10);
        c.put("kept".into(), 1, 1);
        for i in 0..100 {
            c.put(format!("passing {i}"), i, 1);
            assert_eq!(c.get("kept"), Some(&1), "after {i} others");
        }
        // the ones not asked for again are gone, but for the last few
        assert_eq!(c.get("passing 0"), None);
        assert_eq!(c.get("passing 99"), Some(&99));
        assert!(c.new.len() + c.old.len() <= 21, "{} + {}", c.new.len(), c.old.len());
    }

    #[test]
    fn a_new_value_takes_the_place_of_the_old_one() {
        let mut c: Recent<u64, &str> = Recent::new(10);
        c.put(1, "a", 4);
        c.put(1, "b", 5);
        assert_eq!(c.get(&1), Some(&"b"));
        assert_eq!(c.used, 5);
        // also when the old one lies in the other half
        c.put(2, "fills the half", 6);
        c.put(3, "in the next one", 1);
        c.put(1, "c", 1);
        assert_eq!(c.get(&1), Some(&"c"));
        c.clear();
        assert!((1..=3).all(|k| c.get(&k).is_none()));
    }
}
