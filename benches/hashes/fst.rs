use fst::{Map as FstMap, MapBuilder};

use super::HashMapLike;

pub struct Fst(FstMap<Vec<u8>>);

impl HashMapLike for Fst {
    fn name() -> &'static str {
        "fst"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut builder = MapBuilder::memory();
        for (k, &v) in keys.iter().zip(values) {
            builder.insert(k.as_bytes(), v).unwrap();
        }
        Self(builder.into_map())
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key)
    }
}
