//! A map for GPU caches that nothing else trims. Every entry carries the tick of its last use, so
//! the oldest can be dropped to meet a count or a cost, or once it has sat idle.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

pub(super) struct UsedMap<K, V> {
    entries: HashMap<K, (V, u64)>,
    now: u64,
}

impl<K: Eq + Hash + Clone, V> UsedMap<K, V> {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::new(),
            now: 0,
        }
    }

    /// Starts a new tick. An entry used from here on is newer than every entry used before.
    pub(super) fn advance(&mut self) {
        self.now += 1;
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.contains_key(key)
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.values().map(|(value, _)| value)
    }

    /// Reads an entry without counting it as used.
    pub(super) fn peek<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.get(key).map(|(value, _)| value)
    }

    /// Reads an entry and counts it as used in the current tick.
    pub(super) fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let now = self.now;
        self.entries.get_mut(key).map(|(value, used)| {
            *used = now;
            &*value
        })
    }

    /// Counts an entry as used in the current tick, if it is there.
    pub(super) fn touch<Q>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get(key).is_some()
    }

    pub(super) fn insert(&mut self, key: K, value: V) {
        self.entries.insert(key, (value, self.now));
    }

    /// The entry for `key`, made by `make` when it is not there, counted as used in this tick.
    pub(super) fn get_or_insert_with(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let now = self.now;
        let (value, used) = self.entries.entry(key).or_insert_with(|| (make(), now));
        *used = now;
        value
    }

    /// Removes and returns the entry used longest ago.
    pub(super) fn pop_oldest(&mut self) -> Option<V> {
        let key = self
            .entries
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(key, _)| key.clone())?;
        self.entries.remove(&key).map(|(value, _)| value)
    }

    /// Drops the oldest entries until at most `max` remain.
    pub(super) fn trim_to_len(&mut self, max: usize) {
        while self.entries.len() > max {
            self.pop_oldest();
        }
    }

    /// Drops the oldest entries until the costs add up to at most `max`. The newest entry stays,
    /// even when it alone costs more.
    pub(super) fn trim_to_cost(&mut self, max: u64, cost: impl Fn(&V) -> u64) {
        let mut total: u64 = self.values().map(&cost).sum();
        while total > max && self.entries.len() > 1 {
            if let Some(value) = self.pop_oldest() {
                total = total.saturating_sub(cost(&value));
            }
        }
    }

    /// Drops the entries last used more than `ticks` ticks ago.
    pub(super) fn drop_idle(&mut self, ticks: u64) {
        let now = self.now;
        self.entries
            .retain(|_, (_, used)| now.saturating_sub(*used) <= ticks);
    }
}

#[cfg(test)]
mod tests {
    use super::UsedMap;

    fn map_of(keys: &[&str]) -> UsedMap<String, u64> {
        let mut map = UsedMap::new();
        for (i, key) in keys.iter().enumerate() {
            map.advance();
            map.insert(key.to_string(), i as u64 + 1);
        }
        map
    }

    #[test]
    fn the_oldest_entry_goes_first() {
        let mut map = map_of(&["a", "b", "c"]);
        assert_eq!(map.pop_oldest(), Some(1));
        assert_eq!(map.pop_oldest(), Some(2));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn a_read_makes_an_entry_newer() {
        let mut map = map_of(&["a", "b", "c"]);
        map.advance();
        assert!(map.get("a").is_some());
        map.trim_to_len(1);
        assert!(map.contains_key("a"), "the entry just read stays");
        assert!(!map.contains_key("b") && !map.contains_key("c"));
    }

    #[test]
    fn a_peek_does_not_make_an_entry_newer() {
        let mut map = map_of(&["a", "b"]);
        map.advance();
        assert_eq!(map.peek("a"), Some(&1));
        map.trim_to_len(1);
        assert!(!map.contains_key("a"), "a peek leaves the entry the oldest");
    }

    #[test]
    fn a_trim_by_cost_keeps_the_newest_even_when_it_is_over() {
        let mut map = map_of(&["a", "b", "c"]);
        map.trim_to_cost(2, |v| *v * 10);
        assert_eq!(map.len(), 1);
        assert!(map.contains_key("c"));
    }

    #[test]
    fn a_trim_by_cost_stops_once_the_total_fits() {
        let mut map = map_of(&["a", "b", "c"]);
        map.trim_to_cost(5, |v| *v);
        assert!(!map.contains_key("a") && map.contains_key("b") && map.contains_key("c"));
    }

    #[test]
    fn an_entry_left_idle_is_dropped_and_a_touched_one_is_not() {
        let mut map = map_of(&["a", "b"]);
        for _ in 0..5 {
            map.advance();
            map.touch("b");
        }
        map.drop_idle(3);
        assert!(!map.contains_key("a"));
        assert!(map.contains_key("b"));
    }

    #[test]
    fn get_or_insert_with_makes_an_entry_once() {
        let mut map: UsedMap<u32, u32> = UsedMap::new();
        let mut made = 0;
        for _ in 0..3 {
            map.get_or_insert_with(7, || {
                made += 1;
                9
            });
        }
        assert_eq!(made, 1);
        assert_eq!(map.len(), 1);
    }
}
