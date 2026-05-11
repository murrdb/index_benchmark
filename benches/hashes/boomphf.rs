use boomphf::Mphf;

use super::HashMapLike;

pub struct Boomphf {
    mphf: Mphf<String>,
    values: Vec<u64>,
}

impl HashMapLike for Boomphf {
    fn name() -> &'static str {
        "boomphf"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let mphf = Mphf::new(1.7, keys);
        let mut vals = vec![0u64; keys.len()];
        for (k, &v) in keys.iter().zip(values) {
            let idx = mphf.hash(k) as usize;
            vals[idx] = v;
        }
        Self { mphf, values: vals }
    }

    fn get(&self, key: &str) -> Option<u64> {
        let idx = self.mphf.hash(&key.to_string()) as usize;
        Some(self.values[idx])
    }

}
