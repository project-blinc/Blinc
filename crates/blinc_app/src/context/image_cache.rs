//! A least-recently-used cache that is bounded by its entry count and by the bytes its entries
//! hold.

use std::num::NonZeroUsize;

use lru::LruCache;

/// Bytes the decoded-image cache may hold unless `BLINC_IMAGE_CACHE_MB` says otherwise.
#[cfg(any(target_os = "ios", target_os = "android"))]
const DEFAULT_BUDGET_MB: usize = 256;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
const DEFAULT_BUDGET_MB: usize = 512;

/// The byte budget of the decoded-image cache. `BLINC_IMAGE_CACHE_MB` sets it in megabytes, and
/// `0` leaves only the entry count as the bound.
pub(super) fn default_budget() -> usize {
    let mb = std::env::var("BLINC_IMAGE_CACHE_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_BUDGET_MB);
    mb.saturating_mul(1024 * 1024)
}

/// Entries keyed by string, the least recently used leaving first. A `put` that takes the cache
/// over its byte budget evicts from the old end until it is under it again, but never the entry
/// just put, so a single entry larger than the budget is still held.
pub(super) struct ByteLru<V> {
    entries: LruCache<String, (V, usize)>,
    bytes: usize,
    /// Zero for no byte bound.
    budget: usize,
    size_of: fn(&V) -> usize,
}

impl<V> ByteLru<V> {
    pub(super) fn new(capacity: usize, budget: usize, size_of: fn(&V) -> usize) -> Self {
        Self {
            entries: LruCache::new(NonZeroUsize::new(capacity.max(1)).unwrap()),
            bytes: 0,
            budget,
            size_of,
        }
    }

    /// Hold `value` under `key` as the most recently used entry. Returns the keys of the other
    /// entries that left to make room.
    pub(super) fn put(&mut self, key: String, value: V) -> Vec<String> {
        let size = (self.size_of)(&value);
        let mut evicted = Vec::new();
        if let Some((old_key, (_, old_size))) = self.entries.push(key.clone(), (value, size)) {
            self.bytes = self.bytes.saturating_sub(old_size);
            if old_key != key {
                evicted.push(old_key);
            }
        }
        self.bytes += size;
        while self.budget > 0 && self.bytes > self.budget && self.entries.len() > 1 {
            let Some((old_key, (_, old_size))) = self.entries.pop_lru() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(old_size);
            evicted.push(old_key);
        }
        evicted
    }

    /// The entry under `key`, made the most recently used.
    pub(super) fn get(&mut self, key: &str) -> Option<&V> {
        self.entries.get(key).map(|(value, _)| value)
    }

    /// The entry under `key`, with its place in the order unchanged.
    pub(super) fn peek(&self, key: &str) -> Option<&V> {
        self.entries.peek(key).map(|(value, _)| value)
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.entries.contains(key)
    }

    pub(super) fn pop(&mut self, key: &str) -> Option<V> {
        let (value, size) = self.entries.pop(key)?;
        self.bytes = self.bytes.saturating_sub(size);
        Some(value)
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes the entries hold now.
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.entries.iter().map(|(key, (value, _))| (key, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(capacity: usize, budget: usize) -> ByteLru<Vec<u8>> {
        ByteLru::new(capacity, budget, |v| v.len())
    }

    fn blob(n: usize) -> Vec<u8> {
        vec![0; n]
    }

    #[test]
    fn the_oldest_entries_leave_when_the_bytes_pass_the_budget() {
        let mut c = cache(10, 100);
        assert!(c.put("a".into(), blob(40)).is_empty());
        assert!(c.put("b".into(), blob(40)).is_empty());
        assert_eq!(c.put("c".into(), blob(40)), ["a"]);
        assert_eq!(c.bytes(), 80);
        assert!(!c.contains("a") && c.contains("b") && c.contains("c"));
    }

    #[test]
    fn a_get_makes_an_entry_the_last_to_leave() {
        let mut c = cache(10, 100);
        c.put("a".into(), blob(40));
        c.put("b".into(), blob(40));
        c.get("a");
        assert_eq!(c.put("c".into(), blob(40)), ["b"]);
        assert!(c.contains("a"));
    }

    #[test]
    fn a_peek_leaves_the_order_alone() {
        let mut c = cache(10, 100);
        c.put("a".into(), blob(40));
        c.put("b".into(), blob(40));
        c.peek("a");
        assert_eq!(c.put("c".into(), blob(40)), ["a"]);
    }

    #[test]
    fn an_entry_larger_than_the_budget_is_held_alone() {
        let mut c = cache(10, 100);
        c.put("a".into(), blob(40));
        assert_eq!(c.put("big".into(), blob(500)), ["a"]);
        assert_eq!(c.len(), 1);
        assert_eq!(c.bytes(), 500);
        assert!(c.contains("big"));
    }

    #[test]
    fn the_entry_count_still_bounds_the_cache() {
        let mut c = cache(2, 1000);
        c.put("a".into(), blob(1));
        c.put("b".into(), blob(1));
        assert_eq!(c.put("c".into(), blob(1)), ["a"]);
        assert_eq!(c.len(), 2);
        assert_eq!(c.bytes(), 2);
    }

    #[test]
    fn a_put_over_a_key_replaces_it_and_counts_its_bytes_once() {
        let mut c = cache(10, 100);
        c.put("a".into(), blob(40));
        assert!(c.put("a".into(), blob(10)).is_empty());
        assert_eq!(c.len(), 1);
        assert_eq!(c.bytes(), 10);
    }

    #[test]
    fn pop_and_clear_give_their_bytes_back() {
        let mut c = cache(10, 100);
        c.put("a".into(), blob(30));
        c.put("b".into(), blob(20));
        assert_eq!(c.pop("a").map(|v| v.len()), Some(30));
        assert_eq!(c.bytes(), 20);
        c.clear();
        assert_eq!((c.bytes(), c.len()), (0, 0));
        assert!(c.is_empty());
    }

    #[test]
    fn a_zero_budget_bounds_only_the_count() {
        let mut c = cache(10, 0);
        for i in 0..5 {
            assert!(c.put(i.to_string(), blob(1_000_000)).is_empty());
        }
        assert_eq!(c.len(), 5);
    }

    #[test]
    fn iter_walks_the_entries_most_recent_first() {
        let mut c = cache(10, 0);
        c.put("a".into(), blob(1));
        c.put("b".into(), blob(2));
        let seen: Vec<_> = c.iter().map(|(k, v)| (k.clone(), v.len())).collect();
        assert_eq!(seen, [("b".to_string(), 2), ("a".to_string(), 1)]);
    }
}
