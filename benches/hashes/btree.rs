use std::collections::BTreeMap;

use super::HashMapLike;

pub struct BTree(BTreeMap<String, u64>);

impl HashMapLike for BTree {
    fn name() -> &'static str {
        "btree"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = BTreeMap::new();
        for (k, &v) in keys.iter().zip(values) {
            m.insert(k.clone(), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }
}
