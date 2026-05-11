use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

mod hashes;

use hashes::HashMapLike;
use hashes::ahash::AHash;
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

// --- Tracking allocator ---

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);

struct TrackingAllocator;

unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            ALLOCATED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        ALLOCATED.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static GLOBAL: TrackingAllocator = TrackingAllocator;

fn reset_allocated() {
    ALLOCATED.store(0, Ordering::SeqCst);
}

fn get_allocated() -> usize {
    ALLOCATED.load(Ordering::SeqCst)
}

// --- Constants ---

const SIZES: &[usize] = &[10_000_000];
const RNG_SEED: u64 = 42;

// --- Helpers ---

fn generate_kv(n: usize) -> (Vec<String>, Vec<u64>) {
    let mut rng = SmallRng::seed_from_u64(RNG_SEED);
    let mut keys: Vec<String> = (1..=n as u32).map(|i| i.to_string()).collect();
    keys.sort();
    let values: Vec<u64> = (0..n).map(|_| rng.random::<u64>()).collect();
    (keys, values)
}

fn measure_ram<M: HashMapLike>(keys: &[String], values: &[u64]) -> usize {
    reset_allocated();
    let before = get_allocated();
    let mut map = M::build(keys, values);
    map.compact();
    let bytes = get_allocated() - before;
    drop(map);
    bytes
}

fn bench_build_one<M: HashMapLike>(
    group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>,
    n: usize,
    keys: &[String],
    values: &[u64],
) {
    group.bench_with_input(BenchmarkId::new(M::name(), n), &n, |b, _| {
        b.iter(|| M::build(keys, values));
    });
}

// --- Benchmark ---

fn bench_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_build");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        let (keys, values) = generate_kv(n);
        // bench_build_one::<ByteMapBench>(&mut group, n, &keys, &values);
        // bench_build_one::<HashbrownArena>(&mut group, n, &keys, &values);
        // bench_build_one::<Hashbrown>(&mut group, n, &keys, &values);
        // bench_build_one::<HashbrownCompact>(&mut group, n, &keys, &values);
        bench_build_one::<HashbrownLean>(&mut group, n, &keys, &values);
        // bench_build_one::<HashMapFx>(&mut group, n, &keys, &values);
        // bench_build_one::<AHash>(&mut group, n, &keys, &values);
        // bench_build_one::<Fst>(&mut group, n, &keys, &values);
        // bench_build_one::<Boomphf>(&mut group, n, &keys, &values);
        // bench_build_one::<CedarMap>(&mut group, n, &keys, &values);
        // bench_build_one::<Frozen>(&mut group, n, &keys, &values);
        // bench_build_one::<Fmph>(&mut group, n, &keys, &values);
        // bench_build_one::<BTree>(&mut group, n, &keys, &values);
        // bench_build_one::<SortedVec>(&mut group, n, &keys, &values);
    }
    group.finish();

    // Print RAM usage outside timed section.
    println!("\n--- RAM Usage ---");
    for &n in SIZES {
        let (keys, values) = generate_kv(n);
        println!(
            "n={n:>8}: hashmap_fx={:>12}, ahashmap={:>12}, bytemap={:>12}, hashbrown_arena={:>12}, hashbrown={:>12}, hashbrown_compact={:>12}, hashbrown_lean={:>12}, fst={:>12}, boomphf={:>12}, cedar={:>12}, frozen={:>12}, fmph={:>12}, btree={:>12}, sorted_vec={:>12}",
            measure_ram::<HashMapFx>(&keys, &values),
            measure_ram::<AHash>(&keys, &values),
            measure_ram::<ByteMapBench>(&keys, &values),
            measure_ram::<HashbrownArena>(&keys, &values),
            measure_ram::<Hashbrown>(&keys, &values),
            measure_ram::<HashbrownCompact>(&keys, &values),
            measure_ram::<HashbrownLean>(&keys, &values),
            measure_ram::<Fst>(&keys, &values),
            measure_ram::<Boomphf>(&keys, &values),
            measure_ram::<CedarMap>(&keys, &values),
            measure_ram::<Frozen>(&keys, &values),
            measure_ram::<Fmph>(&keys, &values),
            measure_ram::<BTree>(&keys, &values),
            measure_ram::<SortedVec>(&keys, &values),
        );
    }
}

criterion_group!(benches, bench_build);
criterion_main!(benches);
