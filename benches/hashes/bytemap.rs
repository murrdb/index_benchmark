use bytemap::ByteMap;

use super::HashMapLike;

pub struct ByteMapBench(ByteMap<u64>);

impl HashMapLike for ByteMapBench {
    fn name() -> &'static str {
        "bytemap"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut m = ByteMap::with_capacity(keys.len());
        for (k, &v) in keys.iter().zip(values) {
            m.insert(k.as_str(), v);
        }
        Self(m)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0.get(key).copied()
    }

    fn compact(&mut self) {
        self.0.compact();
    }
}
