use frozen_collections::FzStringMap;

use super::HashMapLike;

pub struct Frozen(FzStringMap<Box<str>, u64>);

impl HashMapLike for Frozen {
    fn name() -> &'static str {
        "frozen"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let entries: Vec<(String, u64)> = keys.iter().zip(values).map(|(k, &v)| (k.clone(), v)).collect();
        Self(FzStringMap::new(entries))
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
