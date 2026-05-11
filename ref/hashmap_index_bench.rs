use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ahash::AHashMap;
use boomphf::Mphf;
use cedarwood::Cedar;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use frozen_collections::FzStringMap;
use fst::Map as FstMap;
use fst::MapBuilder;
use ph::fmph;
use rand::RngExt;
use rand::SeedableRng;
use rand::rngs::SmallRng;
use rustc_hash::{FxBuildHasher, FxHasher};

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

const SIZES: &[usize] = &[10_000, 100_000, 1_000_000];
const RNG_SEED: u64 = 42;
const NUM_LOOKUPS: usize = 1000;

// --- Helpers ---

/// Generate keys as stringified 1..=n (sorted lexicographically for FST) and random u64 values.
fn generate_kv(n: usize) -> (Vec<String>, Vec<u64>) {
    let mut rng = SmallRng::seed_from_u64(RNG_SEED);
    let mut keys: Vec<String> = (1..=n as u32).map(|i| i.to_string()).collect();
    keys.sort();
    let values: Vec<u64> = (0..n).map(|_| rng.random::<u64>()).collect();
    (keys, values)
}

fn build_hashmap_fx(keys: &[String], values: &[u64]) -> HashMap<String, u64, FxBuildHasher> {
    let mut m = HashMap::with_hasher(FxBuildHasher);
    for (k, &v) in keys.iter().zip(values.iter()) {
        m.insert(k.clone(), v);
    }
    m
}

fn build_ahashmap(keys: &[String], values: &[u64], n: usize) -> AHashMap<String, u64> {
    let mut m = AHashMap::with_capacity(n);
    for (k, &v) in keys.iter().zip(values.iter()) {
        m.insert(k.clone(), v);
    }
    m
}

fn build_fst(keys: &[String], values: &[u64]) -> FstMap<Vec<u8>> {
    let mut builder = MapBuilder::memory();
    for (k, &v) in keys.iter().zip(values.iter()) {
        builder.insert(k.as_bytes(), v).unwrap();
    }
    builder.into_map()
}

/// Boomphf: minimal perfect hash → index into parallel values array.
fn build_boomphf(keys: &[String], values: &[u64]) -> (Mphf<String>, Vec<u64>) {
    let mphf = Mphf::new(1.7, keys);
    // Build values array indexed by the perfect hash
    let mut vals = vec![0u64; keys.len()];
    for (k, &v) in keys.iter().zip(values.iter()) {
        let idx = mphf.hash(k) as usize;
        vals[idx] = v;
    }
    (mphf, vals)
}

/// Cedarwood: double-array trie. Values are i32, so we store lower 32 bits.
fn build_cedar(keys: &[String], values: &[u64]) -> Cedar {
    let kv: Vec<(&str, i32)> = keys
        .iter()
        .zip(values.iter())
        .map(|(k, &v)| (k.as_str(), v as i32))
        .collect();
    let mut cedar = Cedar::new();
    cedar.build(&kv);
    cedar
}

/// Frozen-collections: read-optimized string map with automatic strategy selection.
fn build_frozen(keys: &[String], values: &[u64]) -> FzStringMap<Box<str>, u64> {
    let entries: Vec<(String, u64)> = keys
        .iter()
        .zip(values.iter())
        .map(|(k, &v)| (k.clone(), v))
        .collect();
    FzStringMap::new(entries)
}

/// FMPH: fingerprint-based minimal perfect hash (ph crate), ~2.8 bits/key.
fn build_fmph(keys: &[String], values: &[u64]) -> (fmph::Function, Vec<u64>) {
    let f = fmph::Function::from(keys.as_ref());
    let mut vals = vec![0u64; keys.len()];
    for (k, &v) in keys.iter().zip(values.iter()) {
        let idx = f.get(k).unwrap() as usize;
        vals[idx] = v;
    }
    (f, vals)
}

fn build_btree(keys: &[String], values: &[u64]) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    for (k, &v) in keys.iter().zip(values.iter()) {
        m.insert(k.clone(), v);
    }
    m
}

/// Sorted Vec + binary search. Keys are already sorted from generate_kv.
fn build_sorted_vec(keys: &[String], values: &[u64]) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = keys
        .iter()
        .zip(values.iter())
        .map(|(k, &val)| (k.clone(), val))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn sorted_vec_get(v: &[(String, u64)], key: &str) -> Option<u64> {
    v.binary_search_by(|(k, _)| k.as_str().cmp(key))
        .ok()
        .map(|i| v[i].1)
}

// --- FlatStringMap: hybrid Lucene/struct arena-backed hashmap ---
//
// Sparse table: ids[] — 4 bytes/slot, packs (high hash bits | entry index).
// Dense entries: Entry struct — offset(u32) + len(u16) + pad(u16) + value(u64) = 16 bytes.
// One cache-line read after ids[] lookup gets offset+len+value together.
// Buffer: contiguous key byte storage.
//
// At 1M entries, 50% load:
//   ids: 2M × 4 = 8 MB, entries: 1M × 16 = 16 MB, buffer: ~6 MB = ~30 MB total

const EMPTY: u32 = u32::MAX;

#[derive(Clone, Copy)]
#[repr(C)]
struct Entry {
    offset: u32, // start in buffer
    len: u16,    // key byte length
    _pad: u16,
    value: u64,
}

struct FlatStringMap {
    ids: Vec<u32>,       // sparse hash table: high hash bits | entry index
    entries: Vec<Entry>, // dense entry array
    buffer: Vec<u8>,     // contiguous key storage
    mask: u32,
    high_mask: u32,
}

impl FlatStringMap {
    fn with_capacity(n: usize) -> Self {
        let table_size = (n * 2).next_power_of_two().max(8);
        let mask = (table_size - 1) as u32;
        let avg_key_len = 6;
        Self {
            ids: vec![EMPTY; table_size],
            entries: Vec::with_capacity(n),
            buffer: Vec::with_capacity(n * avg_key_len),
            mask,
            high_mask: !mask,
        }
    }

    fn hash_key(key: &[u8]) -> u32 {
        use std::hash::Hasher;
        let mut h = FxHasher::default();
        h.write(key);
        h.finish() as u32
    }

    fn insert(&mut self, key: &str, value: u64) {
        let kb = key.as_bytes();
        let hashcode = Self::hash_key(kb);
        let buf_offset = self.buffer.len() as u32;
        self.buffer.extend_from_slice(kb);

        let entry_idx = self.entries.len() as u32;
        self.entries.push(Entry {
            offset: buf_offset,
            len: kb.len() as u16,
            _pad: 0,
            value,
        });

        let mut pos = hashcode & self.mask;
        while self.ids[pos as usize] != EMPTY {
            pos = (pos + 1) & self.mask;
        }
        self.ids[pos as usize] = (hashcode & self.high_mask) | entry_idx;
    }

    fn get(&self, key: &str) -> Option<u64> {
        let kb = key.as_bytes();
        let hashcode = Self::hash_key(kb);
        let high_bits = hashcode & self.high_mask;

        let mut pos = hashcode & self.mask;
        loop {
            let id = self.ids[pos as usize];
            if id == EMPTY {
                return None;
            }
            if (id & self.high_mask) == high_bits {
                let e = &self.entries[(id & self.mask) as usize];
                if e.len == kb.len() as u16
                    && &self.buffer[e.offset as usize..e.offset as usize + e.len as usize] == kb
                {
                    return Some(e.value);
                }
            }
            pos = (pos + 1) & self.mask;
        }
    }
}

fn build_flat(keys: &[String], values: &[u64]) -> FlatStringMap {
    let mut map = FlatStringMap::with_capacity(keys.len());
    for (k, &v) in keys.iter().zip(values.iter()) {
        map.insert(k, v);
    }
    map
}

// --- RAM measurement ---

fn print_ram_usage(n: usize, keys: &[String], values: &[u64]) {
    // HashMap + FxHash
    reset_allocated();
    let before = get_allocated();
    let map = build_hashmap_fx(keys, values);
    let hashmap_bytes = get_allocated() - before;
    drop(map);

    // AHashMap
    reset_allocated();
    let before = get_allocated();
    let map = build_ahashmap(keys, values, n);
    let ahash_bytes = get_allocated() - before;
    drop(map);

    // FST
    let fst_map = build_fst(keys, values);
    let fst_bytes = fst_map.as_fst().as_bytes().len();

    // Boomphf
    reset_allocated();
    let before = get_allocated();
    let boomphf = build_boomphf(keys, values);
    let boomphf_bytes = get_allocated() - before;
    drop(boomphf);

    // Cedarwood
    reset_allocated();
    let before = get_allocated();
    let cedar = build_cedar(keys, values);
    let cedar_bytes = get_allocated() - before;
    drop(cedar);

    // Frozen
    reset_allocated();
    let before = get_allocated();
    let frozen = build_frozen(keys, values);
    let frozen_bytes = get_allocated() - before;
    drop(frozen);

    // FMPH
    reset_allocated();
    let before = get_allocated();
    let fmph = build_fmph(keys, values);
    let fmph_bytes = get_allocated() - before;
    drop(fmph);

    // BTreeMap
    reset_allocated();
    let before = get_allocated();
    let btree = build_btree(keys, values);
    let btree_bytes = get_allocated() - before;
    drop(btree);

    // Sorted Vec
    reset_allocated();
    let before = get_allocated();
    let sorted = build_sorted_vec(keys, values);
    let sorted_bytes = get_allocated() - before;
    drop(sorted);

    // FlatStringMap
    reset_allocated();
    let before = get_allocated();
    let flat = build_flat(keys, values);
    let flat_bytes = get_allocated() - before;
    drop(flat);

    println!(
        "n={n:>8}: HashMap+Fx={hashmap_bytes:>12} bytes, AHashMap={ahash_bytes:>12} bytes, FST={fst_bytes:>12} bytes, Boomphf={boomphf_bytes:>12} bytes, Cedar={cedar_bytes:>12} bytes, Frozen={frozen_bytes:>12} bytes, FMPH={fmph_bytes:>12} bytes, BTree={btree_bytes:>12} bytes, SortedVec={sorted_bytes:>12} bytes, Flat={flat_bytes:>12} bytes"
    );
}

// --- Benchmark: index building ---

fn bench_index_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_build");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        let (keys, values) = generate_kv(n);

        // group.bench_with_input(BenchmarkId::new("hashmap_fx", n), &n, |b, _| {
        //     b.iter(|| build_hashmap_fx(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("ahashmap", n), &n, |b, _| {
        //     b.iter(|| build_ahashmap(&keys, &values, n));
        // });

        // group.bench_with_input(BenchmarkId::new("fst", n), &n, |b, _| {
        //     b.iter(|| build_fst(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("boomphf", n), &n, |b, _| {
        //     b.iter(|| build_boomphf(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("cedar", n), &n, |b, _| {
        //     b.iter(|| build_cedar(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("frozen", n), &n, |b, _| {
        //     b.iter(|| build_frozen(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("fmph", n), &n, |b, _| {
        //     b.iter(|| build_fmph(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("btree", n), &n, |b, _| {
        //     b.iter(|| build_btree(&keys, &values));
        // });

        // group.bench_with_input(BenchmarkId::new("sorted_vec", n), &n, |b, _| {
        //     b.iter(|| build_sorted_vec(&keys, &values));
        // });

        group.bench_with_input(BenchmarkId::new("flat", n), &n, |b, _| {
            b.iter(|| build_flat(&keys, &values));
        });
    }
    group.finish();

    // Print RAM usage outside timed section
    println!("\n--- RAM Usage ---");
    for &n in SIZES {
        let (keys, values) = generate_kv(n);
        print_ram_usage(n, &keys, &values);
    }
}

// --- Benchmark: index retrieval ---

fn bench_index_get(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_get");
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        let (keys, values) = generate_kv(n);
        let mut rng = SmallRng::seed_from_u64(123);

        // Pre-build all structures
        let hashmap_fx = build_hashmap_fx(&keys, &values);
        let ahashmap = build_ahashmap(&keys, &values, n);
        let fst_map = build_fst(&keys, &values);
        let (boomphf, boomphf_vals) = build_boomphf(&keys, &values);
        let cedar = build_cedar(&keys, &values);
        let frozen = build_frozen(&keys, &values);
        let (fmph, fmph_vals) = build_fmph(&keys, &values);
        let btree = build_btree(&keys, &values);
        let sorted_vec = build_sorted_vec(&keys, &values);
        let flat = build_flat(&keys, &values);

        // Existing keys: 1000 random samples
        let existing_keys: Vec<String> = (0..NUM_LOOKUPS)
            .map(|_| keys[rng.random_range(0..n)].clone())
            .collect();

        // Missing keys: prefix with "x" to guarantee miss
        let missing_keys: Vec<String> = (0..NUM_LOOKUPS)
            .map(|_| format!("x{}", keys[rng.random_range(0..n)]))
            .collect();

        // --- Existing key lookups ---
        // group.bench_with_input(BenchmarkId::new("hashmap_fx/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(*hashmap_fx.get(k).unwrap());
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("ahashmap/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(*ahashmap.get(k).unwrap());
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("fst/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(fst_map.get(k).unwrap());
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("boomphf/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             let idx = boomphf.hash(k) as usize;
        //             sum = sum.wrapping_add(boomphf_vals[idx]);
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("cedar/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0i64;
        //         for k in &existing_keys {
        //             let (val, _, _) = cedar.exact_match_search(k).unwrap();
        //             sum = sum.wrapping_add(val as i64);
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("frozen/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(*frozen.get(k.as_str()).unwrap());
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("fmph/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             let idx = fmph.get(k).unwrap() as usize;
        //             sum = sum.wrapping_add(fmph_vals[idx]);
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("btree/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(*btree.get(k).unwrap());
        //         }
        //         sum
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("sorted_vec/hit", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut sum = 0u64;
        //         for k in &existing_keys {
        //             sum = sum.wrapping_add(sorted_vec_get(&sorted_vec, k).unwrap());
        //         }
        //         sum
        //     });
        // });

        group.bench_with_input(BenchmarkId::new("flat/hit", n), &n, |b, _| {
            b.iter(|| {
                let mut sum = 0u64;
                for k in &existing_keys {
                    sum = sum.wrapping_add(flat.get(k).unwrap());
                }
                sum
            });
        });

        // --- Missing key lookups ---
        // group.bench_with_input(BenchmarkId::new("hashmap_fx/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if hashmap_fx.get(k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("ahashmap/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if ahashmap.get(k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("fst/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if fst_map.get(k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // // boomphf has no miss detection — try_hash returns arbitrary indices for
        // // unknown keys, so we skip the miss benchmark for it.

        // group.bench_with_input(BenchmarkId::new("cedar/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if cedar.exact_match_search(k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("frozen/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if frozen.get(k.as_str()).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("btree/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if btree.get(k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        // group.bench_with_input(BenchmarkId::new("sorted_vec/miss", n), &n, |b, _| {
        //     b.iter(|| {
        //         let mut count = 0u64;
        //         for k in &missing_keys {
        //             if sorted_vec_get(&sorted_vec, k).is_none() {
        //                 count += 1;
        //             }
        //         }
        //         count
        //     });
        // });

        group.bench_with_input(BenchmarkId::new("flat/miss", n), &n, |b, _| {
            b.iter(|| {
                let mut count = 0u64;
                for k in &missing_keys {
                    if flat.get(k).is_none() {
                        count += 1;
                    }
                }
                count
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_index_build, bench_index_get);
criterion_main!(benches);
