use super::HashMapLike;

pub struct SortedVec(Vec<(String, u64)>);

impl HashMapLike for SortedVec {
    fn name() -> &'static str {
        "sorted_vec"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mut v: Vec<(String, u64)> = keys.iter().zip(values).map(|(k, &v)| (k.clone(), v)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        Self(v)
    }

    fn get(&self, key: &str) -> Option<u64> {
        self.0
            .binary_search_by(|(k, _)| k.as_str().cmp(key))
            .ok()
            .map(|i| self.0[i].1)
    }
}
