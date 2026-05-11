use compact_str::CompactString;
use hashbrown::HashMap;
use rustc_hash::FxBuildHasher;

use super::HashMapLike;

pub struct HashbrownCompact(HashMap<CompactString, u64, FxBuildHasher>);

impl HashMapLike for HashbrownCompact {
    fn name() -> &'static str {
        "hashbrown_compact"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = HashMap::with_hasher(FxBuildHasher);
        for (k, &v) in keys.iter().zip(values) {
            m.insert(CompactString::from(k.as_str()), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
