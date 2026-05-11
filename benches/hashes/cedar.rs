use cedarwood::Cedar;

use super::HashMapLike;

pub struct CedarMap(Cedar);

impl HashMapLike for CedarMap {
    fn name() -> &'static str {
        "cedar"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let kv: Vec<(&str, i32)> = keys
            .iter()
            .zip(values)
            .map(|(k, &v)| (k.as_str(), v as i32))
            .collect();
        let mut cedar = Cedar::new();
        cedar.build(&kv);
        Self(cedar)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0
            .exact_match_search(key)
            .map(|(val, _, _)| val as u64)
    }
}
