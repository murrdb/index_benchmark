use ahash::AHashMap;

use super::HashMapLike;

pub struct AHash(AHashMap<String, u64>);

impl HashMapLike for AHash {
    fn name() -> &'static str {
        "ahashmap"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = AHashMap::with_capacity(keys.len());
        for (k, &v) in keys.iter().zip(values) {
            m.insert(k.clone(), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
