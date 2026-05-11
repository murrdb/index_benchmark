//! Arena-backed hash map for byte-string keys.
//!
//! `ByteMap` stores all key bytes in a single contiguous buffer and uses a sparse
//! hash table with packed high-hash-bits for fast rejection — inspired by
//! [Lucene's `BytesRefHash`](https://github.com/apache/lucene/blob/main/lucene/core/src/java/org/apache/lucene/util/BytesRefHash.java).
//!
//! Compared to `HashMap<String, V>`, this avoids per-key heap allocation and
//! reduces RAM usage by ~60% while building ~20x faster for large key sets.

pub mod arena;

use std::fmt;
use std::hash::{BuildHasher, Hasher};

use arena::Arena;
use rustc_hash::FxBuildHasher;

const EMPTY: u32 = u32::MAX;
const TOMBSTONE: u32 = u32::MAX - 1;
const DEAD_ENTRY: u32 = u32::MAX;

#[derive(Clone)]
struct Entry<V> {
    offset: u32,
    len: u32,
    value: V,
}

impl<V> Entry<V> {
    fn is_alive(&self) -> bool {
        self.len != DEAD_ENTRY
    }
}

/// Arena-backed hash map for byte-string keys.
///
/// Keys are anything that implements `AsRef<[u8]>` (`&str`, `String`, `&[u8]`,
/// `Vec<u8>`, etc.). All key bytes are packed into a single contiguous buffer
/// with no per-key heap allocation.
///
/// Values are stored in a dense `Vec<V>` alongside key metadata.
///
/// # Hash Table Design
///
/// The sparse `ids` table stores `u32` slots where each slot packs:
/// - **High bits** (`hash_code & high_mask`): used for fast rejection without
///   touching the byte buffer.
/// - **Low bits** (`entry_index & mask`): index into the dense entries array.
///
/// This is the same trick used by Lucene's `BytesRefHash`. On lookup, high-bit
/// mismatch skips the expensive byte comparison entirely.
///
/// # Example
///
/// ```
/// use bytemap::ByteMap;
///
/// let mut map = ByteMap::new();
/// map.insert("hello", 1u64);
/// map.insert("world", 2u64);
///
/// assert_eq!(map.get("hello"), Some(&1));
/// assert_eq!(map.get("world"), Some(&2));
/// assert_eq!(map.get("missing"), None);
/// assert_eq!(map.len(), 2);
/// ```
pub struct ByteMap<V, S = FxBuildHasher> {
    ids: Vec<u32>,
    entries: Vec<Entry<V>>,
    buffer: Arena,
    mask: u32,
    high_mask: u32,
    live_count: usize,
    tombstone_count: usize,
    hash_builder: S,
}

impl<V> ByteMap<V> {
    /// Creates an empty `ByteMap` with default hasher (FxHash).
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Creates a `ByteMap` with pre-allocated capacity for `n` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_capacity_and_hasher(capacity, FxBuildHasher)
    }
}

impl<V, S: BuildHasher> ByteMap<V, S> {
    /// Creates a `ByteMap` with the given capacity and hasher.
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: S) -> Self {
        let table_size = (capacity * 2).next_power_of_two().max(8);
        let mask = (table_size - 1) as u32;
        Self {
            ids: vec![EMPTY; table_size],
            entries: Vec::with_capacity(capacity),
            buffer: Arena::with_capacity(capacity * 16),
            mask,
            high_mask: !mask,
            live_count: 0,
            tombstone_count: 0,
            hash_builder,
        }
    }

    fn hash_key(&self, key: &[u8]) -> u32 {
        let mut hasher = self.hash_builder.build_hasher();
        hasher.write(key);
        hasher.finish() as u32
    }

    /// Find the slot for `key`. Returns `(slot_index, found)`.
    /// If `found` is true, `ids[slot_index]` contains the matching entry.
    /// If `found` is false, `ids[slot_index]` is EMPTY or TOMBSTONE — the insertion point.
    fn find_slot(&self, key: &[u8], hash_code: u32) -> (usize, bool) {
        let high_bits = hash_code & self.high_mask;
        let mut pos = hash_code & self.mask;
        let mut first_tombstone: Option<usize> = None;

        loop {
            let id = self.ids[pos as usize];
            if id == EMPTY {
                // Return the first tombstone we saw (better for insertion) or this empty slot.
                let insert_pos = first_tombstone.unwrap_or(pos as usize);
                return (insert_pos, false);
            }
            if id == TOMBSTONE {
                if first_tombstone.is_none() {
                    first_tombstone = Some(pos as usize);
                }
                pos = (pos + 1) & self.mask;
                continue;
            }
            if (id & self.high_mask) == high_bits {
                let entry = &self.entries[(id & self.mask) as usize];
                if entry.is_alive() {
                    let stored_key = self.buffer.read_bytes(entry.offset, entry.len);
                    if stored_key == key {
                        return (pos as usize, true);
                    }
                }
            }
            pos = (pos + 1) & self.mask;
        }
    }

    /// Inserts a key-value pair. Returns the previous value if the key already existed.
    pub fn insert(&mut self, key: impl AsRef<[u8]>, value: V) -> Option<V> {
        let key = key.as_ref();
        let hash_code = self.hash_key(key);
        let (slot, found) = self.find_slot(key, hash_code);

        if found {
            let entry_idx = (self.ids[slot] & self.mask) as usize;
            let old = std::mem::replace(&mut self.entries[entry_idx].value, value);
            return Some(old);
        }

        // Append key bytes and entry.
        let buf_offset = self.buffer.write_bytes(key);

        let entry_idx = self.entries.len() as u32;
        self.entries.push(Entry {
            offset: buf_offset,
            len: key.len() as u32,
            value,
        });

        self.ids[slot] = (hash_code & self.high_mask) | entry_idx;
        self.live_count += 1;

        // Rehash at 50% load (counting live + tombstones as occupied).
        if self.live_count + self.tombstone_count >= self.ids.len() / 2 {
            self.rehash();
        }

        None
    }

    /// Returns a reference to the value for the given key.
    pub fn get(&self, key: impl AsRef<[u8]>) -> Option<&V> {
        let key = key.as_ref();
        let hash_code = self.hash_key(key);
        let (slot, found) = self.find_slot(key, hash_code);
        if found {
            let entry_idx = (self.ids[slot] & self.mask) as usize;
            Some(&self.entries[entry_idx].value)
        } else {
            None
        }
    }

    /// Returns a mutable reference to the value for the given key.
    pub fn get_mut(&mut self, key: impl AsRef<[u8]>) -> Option<&mut V> {
        let key = key.as_ref();
        let hash_code = self.hash_key(key);
        let (slot, found) = self.find_slot(key, hash_code);
        if found {
            let entry_idx = (self.ids[slot] & self.mask) as usize;
            Some(&mut self.entries[entry_idx].value)
        } else {
            None
        }
    }

    /// Returns `true` if the map contains the given key.
    pub fn contains_key(&self, key: impl AsRef<[u8]>) -> bool {
        let key = key.as_ref();
        let hash_code = self.hash_key(key);
        self.find_slot(key, hash_code).1
    }

    /// Removes a key from the map, returning its value if it existed.
    pub fn remove(&mut self, key: impl AsRef<[u8]>) -> Option<V>
    where
        V: Default,
    {
        let key = key.as_ref();
        let hash_code = self.hash_key(key);
        let (slot, found) = self.find_slot(key, hash_code);
        if !found {
            return None;
        }

        let entry_idx = (self.ids[slot] & self.mask) as usize;
        self.ids[slot] = TOMBSTONE;

        // Mark entry as dead and extract value.
        let entry = &mut self.entries[entry_idx];
        entry.len = DEAD_ENTRY;
        let value = std::mem::take(&mut entry.value);

        self.live_count -= 1;
        self.tombstone_count += 1;

        // Compact if tombstones dominate.
        if self.tombstone_count > self.entries.len() / 2 && self.tombstone_count > 8 {
            self.rehash();
        }

        Some(value)
    }

    /// Number of live entries.
    pub fn len(&self) -> usize {
        self.live_count
    }

    /// Returns `true` if the map contains no entries.
    pub fn is_empty(&self) -> bool {
        self.live_count == 0
    }

    /// Maximum number of entries before the next rehash.
    pub fn capacity(&self) -> usize {
        self.ids.len() / 2
    }

    /// Iterates over all key-value pairs in insertion order (skipping removed entries).
    pub fn iter(&self) -> impl Iterator<Item = (&[u8], &V)> {
        self.entries.iter().filter(|e| e.is_alive()).map(|e| {
            let key = self.buffer.read_bytes(e.offset, e.len);
            (key, &e.value)
        })
    }

    /// Iterates over all keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &[u8]> {
        self.entries.iter().filter(|e| e.is_alive()).map(|e| {
            self.buffer.read_bytes(e.offset, e.len)
        })
    }

    /// Iterates over all values in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries
            .iter()
            .filter(|e| e.is_alive())
            .map(|e| &e.value)
    }

    /// Shrinks internal `entries` and `buffer` vecs to fit their contents.
    /// Does not touch the `ids` table, so collision probability is unchanged.
    pub fn compact(&mut self) {
        self.entries.shrink_to_fit();
        self.buffer.shrink_to_fit();
    }

    /// Rebuild the ids table, compacting dead entries out of entries/buffer.
    fn rehash(&mut self) {
        // Compute new table size based on live entries only.
        let new_table_size = (self.live_count * 2).next_power_of_two().max(8);
        let new_mask = (new_table_size - 1) as u32;
        let new_high_mask = !new_mask;

        let mut new_ids = vec![EMPTY; new_table_size];
        let mut new_entries: Vec<Entry<V>> = Vec::with_capacity(self.live_count);
        let mut new_buffer = Arena::with_capacity(self.buffer.len());

        // Take ownership of old entries/buffer to avoid borrow conflicts.
        let old_entries = std::mem::take(&mut self.entries);
        let old_buffer = self.buffer.take();

        for entry in old_entries {
            if !entry.is_alive() {
                continue;
            }

            let old_key = old_buffer.read_bytes(entry.offset, entry.len);
            let new_offset = new_buffer.write_bytes(old_key);

            let new_entry_idx = new_entries.len() as u32;
            new_entries.push(Entry {
                offset: new_offset,
                len: entry.len,
                value: entry.value,
            });

            // Re-hash from the original key bytes.
            let hash_code = self.hash_key(old_key);
            let mut pos = hash_code & new_mask;
            while new_ids[pos as usize] != EMPTY {
                pos = (pos + 1) & new_mask;
            }
            new_ids[pos as usize] = (hash_code & new_high_mask) | new_entry_idx;
        }

        self.ids = new_ids;
        self.entries = new_entries;
        self.buffer = new_buffer;
        self.mask = new_mask;
        self.high_mask = new_high_mask;
        self.tombstone_count = 0;
    }
}

impl<V, S: BuildHasher + Default> Default for ByteMap<V, S> {
    fn default() -> Self {
        Self::with_capacity_and_hasher(0, S::default())
    }
}

impl<V: fmt::Debug, S> fmt::Debug for ByteMap<V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        for entry in &self.entries {
            if entry.is_alive() {
                let key = self.buffer.read_bytes(entry.offset, entry.len);
                map.entry(&key, &entry.value);
            }
        }
        map.finish()
    }
}

impl<V, S: BuildHasher> std::ops::Index<&[u8]> for ByteMap<V, S> {
    type Output = V;

    fn index(&self, key: &[u8]) -> &V {
        self.get(key).expect("key not found in ByteMap")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_is_empty() {
        let map: ByteMap<u64> = ByteMap::new();
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);
    }

    #[test]
    fn test_insert_and_get() {
        let mut map = ByteMap::new();
        assert_eq!(map.insert("hello", 42u64), None);
        assert_eq!(map.get("hello"), Some(&42));
    }

    #[test]
    fn test_insert_overwrite() {
        let mut map = ByteMap::new();
        assert_eq!(map.insert("key", 1u64), None);
        assert_eq!(map.insert("key", 2u64), Some(1));
        assert_eq!(map.get("key"), Some(&2));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn test_get_missing() {
        let mut map = ByteMap::new();
        map.insert("a", 1u64);
        assert_eq!(map.get("b"), None);
    }

    #[test]
    fn test_contains_key() {
        let mut map = ByteMap::new();
        map.insert("present", 1u64);
        assert!(map.contains_key("present"));
        assert!(!map.contains_key("absent"));
    }

    #[test]
    fn test_get_mut() {
        let mut map = ByteMap::new();
        map.insert("key", 10u64);
        *map.get_mut("key").unwrap() = 20;
        assert_eq!(map.get("key"), Some(&20));
    }

    #[test]
    fn test_str_keys() {
        let mut map = ByteMap::new();
        let key: &str = "test";
        map.insert(key, 1u64);
        assert_eq!(map.get(key), Some(&1));
    }

    #[test]
    fn test_string_keys() {
        let mut map = ByteMap::new();
        let key = String::from("test");
        map.insert(&key, 1u64);
        assert_eq!(map.get(&key), Some(&1));
    }

    #[test]
    fn test_byte_slice_keys() {
        let mut map = ByteMap::new();
        let key: &[u8] = &b"binary\x00key"[..];
        map.insert(key, 99u64);
        assert_eq!(map.get(key), Some(&99));
    }

    #[test]
    fn test_vec_u8_keys() {
        let mut map = ByteMap::new();
        let key = vec![1u8, 2, 3, 4];
        map.insert(&key, 42u64);
        assert_eq!(map.get(&key), Some(&42));
    }

    #[test]
    fn test_many_inserts() {
        let mut map = ByteMap::with_capacity(100);
        for i in 0u64..10_000 {
            let key = i.to_string();
            map.insert(&key, i);
        }
        assert_eq!(map.len(), 10_000);
        for i in 0u64..10_000 {
            let key = i.to_string();
            assert_eq!(map.get(&key), Some(&i), "missing key {key}");
        }
    }

    #[test]
    fn test_empty_key() {
        let mut map = ByteMap::new();
        map.insert(&b""[..], 1u64);
        assert_eq!(map.get(&b""[..]), Some(&1));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn test_long_key() {
        let mut map = ByteMap::new();
        let key = vec![b'x'; 100_000];
        map.insert(&key, 7u64);
        assert_eq!(map.get(&key), Some(&7));
    }

    #[test]
    fn test_binary_keys() {
        let mut map = ByteMap::new();
        // Non-UTF8 bytes
        let k1: &[u8] = &[0xFF, 0xFE, 0x00, 0x01];
        let k2: &[u8] = &[0xFF, 0xFE, 0x00, 0x02];
        map.insert(k1, 1u64);
        map.insert(k2, 2u64);
        assert_eq!(map.get(k1), Some(&1));
        assert_eq!(map.get(k2), Some(&2));
    }

    #[test]
    fn test_remove_basic() {
        let mut map = ByteMap::new();
        map.insert("a", 1u64);
        map.insert("b", 2u64);
        assert_eq!(map.remove("a"), Some(1));
        assert_eq!(map.get("a"), None);
        assert_eq!(map.get("b"), Some(&2));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn test_remove_missing() {
        let mut map = ByteMap::new();
        map.insert("a", 1u64);
        assert_eq!(map.remove("b"), None);
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn test_insert_after_remove() {
        let mut map = ByteMap::new();
        map.insert("key", 1u64);
        map.remove("key");
        map.insert("key", 2u64);
        assert_eq!(map.get("key"), Some(&2));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn test_remove_and_reinsert_many() {
        let mut map = ByteMap::with_capacity(100);
        // Insert 1000 entries.
        for i in 0u64..1000 {
            map.insert(i.to_string(), i);
        }
        // Remove all even entries.
        for i in (0u64..1000).step_by(2) {
            assert_eq!(map.remove(i.to_string()), Some(i));
        }
        assert_eq!(map.len(), 500);
        // Verify odd entries still present.
        for i in (1u64..1000).step_by(2) {
            assert_eq!(map.get(i.to_string()), Some(&i), "missing key {i}");
        }
        // Re-insert evens with new values.
        for i in (0u64..1000).step_by(2) {
            map.insert(i.to_string(), i + 1000);
        }
        assert_eq!(map.len(), 1000);
        for i in (0u64..1000).step_by(2) {
            assert_eq!(map.get(i.to_string()), Some(&(i + 1000)));
        }
    }

    #[test]
    fn test_iter() {
        let mut map = ByteMap::new();
        map.insert("a", 1u64);
        map.insert("b", 2u64);
        map.insert("c", 3u64);
        let pairs: Vec<_> = map.iter().collect();
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], (&b"a"[..], &1));
        assert_eq!(pairs[1], (&b"b"[..], &2));
        assert_eq!(pairs[2], (&b"c"[..], &3));
    }

    #[test]
    fn test_keys_and_values() {
        let mut map = ByteMap::new();
        map.insert("x", 10u64);
        map.insert("y", 20u64);
        let keys: Vec<_> = map.keys().collect();
        let values: Vec<_> = map.values().collect();
        assert_eq!(keys, vec![&b"x"[..], &b"y"[..]]);
        assert_eq!(values, vec![&10, &20]);
    }

    #[test]
    fn test_iter_skips_removed() {
        let mut map = ByteMap::new();
        map.insert("a", 1u64);
        map.insert("b", 2u64);
        map.insert("c", 3u64);
        map.remove("b");
        let pairs: Vec<_> = map.iter().collect();
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], (&b"a"[..], &1));
        assert_eq!(pairs[1], (&b"c"[..], &3));
    }

    #[test]
    fn test_custom_hasher() {
        use std::collections::hash_map::RandomState;
        let mut map = ByteMap::with_capacity_and_hasher(0, RandomState::new());
        map.insert("hello", 1u64);
        assert_eq!(map.get("hello"), Some(&1));
    }

    #[test]
    fn test_default() {
        let map: ByteMap<u64> = ByteMap::default();
        assert!(map.is_empty());
    }

    #[test]
    fn test_index_trait() {
        let mut map = ByteMap::new();
        map.insert(&b"key"[..], 42u64);
        assert_eq!(map[&b"key"[..]], 42);
    }

    #[test]
    #[should_panic(expected = "key not found")]
    fn test_index_trait_missing() {
        let map: ByteMap<u64> = ByteMap::new();
        let _ = map[&b"nope"[..]];
    }

    #[test]
    fn test_debug() {
        let mut map = ByteMap::new();
        map.insert(&b"k"[..], 1u64);
        let s = format!("{:?}", map);
        assert!(s.contains("1"));
    }

    #[test]
    fn test_capacity() {
        let map: ByteMap<u64> = ByteMap::with_capacity(100);
        assert!(map.capacity() >= 100);
    }
}
