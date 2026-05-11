use std::collections::HashMap;

use rustc_hash::FxBuildHasher;

use super::HashMapLike;

pub struct HashMapFx(HashMap<String, u64, FxBuildHasher>);

impl HashMapLike for HashMapFx {
    fn name() -> &'static str {
        "hashmap_fx"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = HashMap::with_hasher(FxBuildHasher);
        for (k, &v) in keys.iter().zip(values) {
            m.insert(k.clone(), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
