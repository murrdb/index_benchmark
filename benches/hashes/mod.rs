pub mod ahash;
pub mod baseline;
pub mod boomphf;
pub mod btree;
pub mod bytemap;
pub mod cedar;
pub mod fmph;
pub mod frozen;
pub mod fst;
pub mod hashbrown;
pub mod hashbrown_arena;
pub mod hashbrown_compact;
pub mod hashbrown_lean;
pub mod hashmap_fx;
pub mod sorted_vec;

/// Trait abstracting build-once-read-many map implementations for benchmarking.
pub trait HashMapLike {
    fn name() -> &'static str;
    fn build(keys: &[String], values: &[u64]) -> Self;
    fn get(&self, key: &str) -> Option<u64>;
    /// Shrink internal allocations to fit. No-op by default.
    fn compact(&mut self) {}
}
