use ph::fmph;

use super::HashMapLike;

pub struct Fmph {
    func: fmph::Function,
    values: Vec<u64>,
}

impl HashMapLike for Fmph {
    fn name() -> &'static str {
        "fmph"
    }

    fn build(keys: &[String], values: &[u64]) -> Self {
        let func = fmph::Function::from(keys.as_ref());
        let mut vals = vec![0u64; keys.len()];
        for (k, &v) in keys.iter().zip(values) {
            let idx = func.get(k).unwrap() as usize;
            vals[idx] = v;
        }
        Self { func, values: vals }
    }

    fn get(&self, key: &str) -> Option<u64> {
        let idx = self.func.get(&key.to_string())? as usize;
        Some(self.values[idx])
    }

}
