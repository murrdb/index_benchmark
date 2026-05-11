use hashbrown::HashMap;
use lean_string::LeanString;
use rustc_hash::FxBuildHasher;

use super::HashMapLike;

pub struct HashbrownLean(HashMap<LeanString, u64, FxBuildHasher>);

impl HashMapLike for HashbrownLean {
    fn name() -> &'static str {
        "hashbrown_lean"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = HashMap::with_hasher(FxBuildHasher);
        for (k, &v) in keys.iter().zip(values) {
            m.insert(LeanString::from(k.as_str()), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
