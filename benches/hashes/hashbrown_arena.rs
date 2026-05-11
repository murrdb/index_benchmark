use std::hash::{BuildHasher, Hasher};

use bytemap::arena::Arena;
use hashbrown::HashTable;
use rustc_hash::FxBuildHasher;

use super::HashMapLike;

struct Slot {
    offset: u32,
    len: u32,
    value: u64,
}

pub struct HashbrownArena {
    table: HashTable<Slot>,
    buffer: Arena,
    hash_builder: FxBuildHasher,
}

impl HashbrownArena {
    fn hash_key(hash_builder: &FxBuildHasher, key: &[u8]) -> u64 {
        let mut hasher = hash_builder.build_hasher();
        hasher.write(key);
        hasher.finish()
    }
}

impl HashMapLike for HashbrownArena {
    fn name() -> &'static str {
        "hashbrown_arena"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let hash_builder = FxBuildHasher;
        let mut buffer = Arena::with_capacity(keys.len() * 8);
        let mut table = HashTable::with_capacity(keys.len());

        for (k, &v) in keys.iter().zip(values) {
            let kb = k.as_bytes();
            let offset = buffer.write_bytes(kb);
            let len = kb.len() as u32;
            let hash = Self::hash_key(&hash_builder, kb);

            table.insert_unique(hash, Slot { offset, len, value: v }, |slot| {
                Self::hash_key(&hash_builder, buffer.read_bytes(slot.offset, slot.len))
            });
        }

        Self {
            table,
            buffer,
            hash_builder,
        }
    }

    fn get(&self, key: &str) -> Option<u64> {
        let kb = key.as_bytes();
        let hash = Self::hash_key(&self.hash_builder, kb);
        self.table
            .find(hash, |slot| self.buffer.read_bytes(slot.offset, slot.len) == kb)
            .map(|slot| slot.value)
    }
}
