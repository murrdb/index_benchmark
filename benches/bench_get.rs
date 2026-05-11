use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

mod hashes;

use hashes::HashMapLike;
use hashes::ahash::AHash;
use hashes::baseline::Baseline;
use hashes::boomphf::Boomphf;
use hashes::btree::BTree;
use hashes::bytemap::ByteMapBench;
use hashes::cedar::CedarMap;
use hashes::fmph::Fmph;
use hashes::frozen::Frozen;
use hashes::fst::Fst;
use hashes::hashbrown::Hashbrown;
use hashes::hashbrown_arena::HashbrownArena;
use hashes::hashbrown_compact::HashbrownCompact;
use hashes::hashbrown_lean::HashbrownLean;
use hashes::hashmap_fx::HashMapFx;
use hashes::sorted_vec::SortedVec;

// --- Constants ---

//const SIZES: &[usize] = &[10_000, 100_000, 1_000_000];
const SIZES: &[usize] = &[10_000_000];
const RNG_SEED: u64 = 42;
const NUM_LOOKUPS: usize = 1000;

// --- Helpers ---

fn generate_kv(n: usize) -> (Vec<String>, Vec<u64>) {
    let mut rng = SmallRng::seed_from_u64(RNG_SEED);
    let mut keys: Vec<String> = (1..=n as u32).map(|i| i.to_string()).collect();
    keys.sort();
    let values: Vec<u64> = (0..n).map(|_| rng.random::<u64>()).collect();
    (keys, values)
}

fn generate_existing_keys(keys: &[String], n: usize) -> Vec<String> {
    let mut rng = SmallRng::seed_from_u64(rand::random());
    (0..NUM_LOOKUPS)
        .map(|_| keys[rng.random_range(0..n)].clone())
        .collect()
}

fn bench_hit_one<M: HashMapLike>(
    group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>,
    n: usize,
    keys: &[String],
    values: &[u64],
) {
    let map = M::build(keys, values);
    group.bench_with_input(BenchmarkId::new(M::name(), n), &n, |b, _| {
        b.iter_batched(
            || generate_existing_keys(keys, n),
            |existing_keys| {
                let mut sum = 0u64;
                for k in &existing_keys {
                    sum = sum.wrapping_add(map.get(k).unwrap());
                }
                sum
            },
            criterion::BatchSize::SmallInput,
        );
    });
}

fn generate_missing_keys(keys: &[String], n: usize) -> Vec<String> {
    let mut rng = SmallRng::seed_from_u64(rand::random());
    (0..NUM_LOOKUPS)
        .map(|_| format!("{}x", keys[rng.random_range(0..n)]))
        .collect()
}

fn bench_miss_one<M: HashMapLike>(
    group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>,
    n: usize,
    keys: &[String],
    values: &[u64],
) {
    let map = M::build(keys, values);
    group.bench_with_input(BenchmarkId::new(M::name(), n), &n, |b, _| {
        b.iter_batched(
            || generate_missing_keys(keys, n),
            |missing_keys| {
                let mut count = 0u64;
                for k in &missing_keys {
                    if map.get(k).is_none() {
                        count += 1;
                    }
                }
                count
            },
            criterion::BatchSize::SmallInput,
        );
    });
}

// --- Benchmarks ---

fn bench_get_hit(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_get_hit");
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        let (keys, values) = generate_kv(n);

        // bench_hit_one::<Baseline>(&mut group, n, &keys, &values);
        // bench_hit_one::<ByteMapBench>(&mut group, n, &keys, &values);
        // bench_hit_one::<HashbrownArena>(&mut group, n, &keys, &values);
        // bench_hit_one::<Hashbrown>(&mut group, n, &keys, &values);
        // bench_hit_one::<HashbrownCompact>(&mut group, n, &keys, &values);
        bench_hit_one::<HashbrownLean>(&mut group, n, &keys, &values);
        // bench_hit_one::<HashMapFx>(&mut group, n, &keys, &values);
        // bench_hit_one::<AHash>(&mut group, n, &keys, &values);
        // bench_hit_one::<Fst>(&mut group, n, &keys, &values);
        // bench_hit_one::<Boomphf>(&mut group, n, &keys, &values);
        // bench_hit_one::<CedarMap>(&mut group, n, &keys, &values);
        // bench_hit_one::<Frozen>(&mut group, n, &keys, &values);
        // bench_hit_one::<Fmph>(&mut group, n, &keys, &values);
        // bench_hit_one::<BTree>(&mut group, n, &keys, &values);
        // bench_hit_one::<SortedVec>(&mut group, n, &keys, &values);
    }
    group.finish();
}

fn bench_get_miss(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_get_miss");
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        let (keys, values) = generate_kv(n);

        // bench_miss_one::<Baseline>(&mut group, n, &keys, &values);
        // bench_miss_one::<ByteMapBench>(&mut group, n, &keys, &values);
        // bench_miss_one::<HashbrownArena>(&mut group, n, &keys, &values);
        // bench_miss_one::<Hashbrown>(&mut group, n, &keys, &values);
        // bench_miss_one::<HashbrownCompact>(&mut group, n, &keys, &values);
        bench_miss_one::<HashbrownLean>(&mut group, n, &keys, &values);
        // bench_miss_one::<HashMapFx>(&mut group, n, &keys, &values);
        // bench_miss_one::<AHash>(&mut group, n, &keys, &values);
        // bench_miss_one::<Fst>(&mut group, n, &keys, &values);
        // // // boomphf/fmph have no miss detection — unknown keys map to arbitrary indices
        // bench_miss_one::<CedarMap>(&mut group, n, &keys, &values);
        // bench_miss_one::<Frozen>(&mut group, n, &keys, &values);
        // bench_miss_one::<BTree>(&mut group, n, &keys, &values);
        // bench_miss_one::<SortedVec>(&mut group, n, &keys, &values);
    }
    group.finish();
}

criterion_group!(benches, bench_get_hit, bench_get_miss);
criterion_main!(benches);
