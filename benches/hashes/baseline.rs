use std::hint::black_box;

use super::HashMapLike;

pub struct Baseline;

impl HashMapLike for Baseline {
    fn name() -> &'static str {
        "baseline"
    }

    fn build(_keys: &[String], _values: &[u64]) -> Self {
        Self
    }

    fn get(&self, key: &str) -> Option<u64> {
        black_box(key);
        Some(0)
    }
}
