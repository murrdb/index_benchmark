# String-to-Integer Index: Data Structure Benchmark Report

Benchmark comparing data structures for immutable string→u64 index lookup, targeting the [murr](../murr) columnar cache key index.

**Workload**: build-once-read-many. Keys are stringified integers (1..N), values are random u64. Lookups: 1000 random keys per iteration.

**Hardware**: Linux 6.19.8, Rust 1.94.0, criterion 0.8.

## Summary Table

### Get Latency (1000 lookups, µs)

| Structure | 10K hit | 100K hit | 1M hit | 10K miss | 100K miss | 1M miss |
|---|---|---|---|---|---|---|
| Frozen | **4.6** | **5.1** | **4.8** | 2.6 | 3.0 | 2.7 |
| HashMap+Fx | 4.9 | 5.2 | 4.9 | **1.8** | **2.1** | **1.8** |
| AHashMap | 5.1 | 5.4 | 6.1 | 2.2 | 2.6 | 2.4 |
| Cedar | 5.1 | 8.0 | 8.0 | 2.3 | 2.2 | 2.2 |
| Flat (hybrid) | 5.3 | 5.2 | 6.8 | 2.8 | 2.9 | 3.2 |
| Boomphf | 14.6 | 16.4 | 19.5 | n/a | n/a | n/a |
| FMPH | 20.6 | 22.4 | 23.7 | n/a | n/a | n/a |
| BTree | 36.6 | 57.5 | 89.5 | 59.2 | 67.3 | 96.4 |
| FST | 52.0 | 69.0 | 84.0 | 7.0 | 7.1 | 7.1 |
| Sorted Vec | 92.1 | 160.1 | 264.5 | 75.1 | 96.0 | 116.3 |

### Build Latency

| Structure | 10K | 100K | 1M |
|---|---|---|---|
| Flat (hybrid) | 39 µs | 709 µs | **9.7 ms** |
| Sorted Vec | 197 µs | 2.2 ms | 31 ms |
| HashMap+Fx | 357 µs | 5.7 ms | 224 ms |
| AHashMap | 321 µs | 5.0 ms | 199 ms |
| Cedar | 455 µs | 4.9 ms | 55 ms |
| Boomphf | 475 µs | 6.1 ms | 90 ms |
| FST | 522 µs | 5.2 ms | 55 ms |
| FMPH | 703 µs | 5.1 ms | 53 ms |
| Frozen | 670 µs | 8.6 ms | 136 ms |
| BTree | 1.0 ms | 13.9 ms | 166 ms |

### RAM Usage

| Structure | 10K | 100K | 1M | Ratio vs HashMap |
|---|---|---|---|---|
| FMPH | 84 KB | 835 KB | 8.4 MB | 0.11x |
| Boomphf | 85 KB | 844 KB | 8.4 MB | 0.11x |
| FST | 111 KB | 1.1 MB | 11.1 MB | 0.15x |
| Cedar | 331 KB | 2.6 MB | 21.1 MB | 0.28x |
| **Flat (hybrid)** | 351 KB | 3.2 MB | **30.4 MB** | **0.40x** |
| Sorted Vec | 359 KB | 3.7 MB | 37.9 MB | 0.50x |
| Frozen | 541 KB | 5.0 MB | 46.7 MB | 0.62x |
| HashMap+Fx | 580 KB | 4.8 MB | 75.1 MB | 1.00x |
| AHashMap | 580 KB | 4.8 MB | 75.1 MB | 1.00x |
| BTree | 675 KB | 6.9 MB | 69.5 MB | 0.93x |

## Data Structures Tested

### HashMap<String, u64, FxBuildHasher>

Standard library HashMap with FxHash (non-cryptographic, multiply+rotate). Uses hashbrown's Swiss table internally: SIMD-accelerated control bytes, open addressing with quadratic probing, 87.5% max load factor.

**Strengths**: fastest miss detection (1.8µs), well-optimized in Rust std.
**Weaknesses**: highest RAM (75MB at 1M) due to per-key String allocation (24 bytes struct + heap + allocator overhead).

### AHashMap<String, u64>

hashbrown HashMap with AES-NI-based ahash. Same memory layout as HashMap+Fx.

**Strengths**: strong hash quality with hardware AES acceleration.
**Weaknesses**: ~20% slower hits than FxHash at 1M (6.1µs vs 4.9µs). FxHash wins for short string keys where distribution quality matters less than raw speed.

### frozen-collections FzStringMap

Read-optimized hashmap that analyzes key data at construction time and picks an optimal strategy (substring hashing, Eytzinger search, etc.). Converts String keys to `Box<str>` internally, saving 8 bytes/key (drops the capacity field).

**Strengths**: fastest hit latency (4.8µs at 1M), 38% less RAM than HashMap.
**Weaknesses**: slowest build (136ms at 1M) due to strategy analysis. Opaque internal strategy selection.

### fst::Map (Finite State Transducer)

Immutable sorted map that compresses keys into a finite state transducer. Keys are implicit in the trie structure — not stored as separate strings. Requires sorted key insertion.

**Strengths**: excellent RAM (11MB at 1M, 6.7x smaller than HashMap). Supports prefix and range queries.
**Weaknesses**: very slow hits (84µs at 1M) — each lookup traverses the automaton byte-by-byte with a dependent memory access per character.

### Boomphf (Minimal Perfect Hash)

Builds a minimal perfect hash function mapping each key to a unique index 0..N. Values stored in a parallel `Vec<u64>`. Uses ~3-6 bits per key for the hash function.

**Strengths**: smallest RAM footprint (8.4MB at 1M) — just the hash function + values array, no key storage.
**Weaknesses**: no miss detection — unknown keys map to arbitrary indices. Hit latency 19.5µs due to multi-level hash function evaluation.

### FMPH (ph crate, Fingerprint-based Minimal Perfect Hash)

Similar to Boomphf but using a fingerprint-based algorithm at ~2.8 bits/key.

**Strengths**: marginally smaller than Boomphf. Fast build at 1M (53ms).
**Weaknesses**: even slower hits than Boomphf (23.7µs). No miss detection.

### Cedar (Double-Array Trie)

Keys stored implicitly in a double-array trie structure. Each lookup walks the key byte-by-byte: `next_state = base[s] + c`, check `check[next_state] == s`. No hashing, no key comparison.

**Strengths**: good RAM (21MB at 1M), fast miss detection (2.2µs — rejects on first mismatched character), fast build (55ms).
**Weaknesses**: hit latency (8µs) limited by sequential dependent loads — each character requires the previous state's result. Values limited to i32.

### BTreeMap<String, u64>

Standard library B-tree with B=6 (11 keys per node). Each node is a separate heap allocation.

**Strengths**: supports ordered iteration and range queries.
**Weaknesses**: worst in almost every metric — slow builds (166ms), high RAM (70MB), slow lookups (89µs hit, 96µs miss). Rust's small B factor means ~7 tree levels at 1M keys, each requiring a pointer chase. Not comparable to Postgres B-trees which use 8KB pages with 200+ keys per node.

### Sorted Vec + Binary Search

`Vec<(String, u64)>` sorted by key, lookup via `binary_search_by`. One contiguous allocation.

**Strengths**: fastest build (31ms at 1M — just clone + sort), simple implementation, half the RAM of HashMap (38MB).
**Weaknesses**: slowest lookups (265µs hit at 1M). Binary search on strings means O(log n) ≈ 20 comparisons at 1M, each doing a full `memcmp` on a different cache line.

### FlatStringMap (custom, hybrid Lucene-style)

Custom arena-backed open-addressing hashmap inspired by Lucene's `BytesRefHash`. Three-component layout:

1. **`ids: Vec<u32>`** — sparse hash table (4 bytes/slot). Each slot packs high hash bits (for fast rejection) and entry index into a single u32. Empty = `u32::MAX`. 50% load factor.
2. **`entries: Vec<Entry>`** — dense array of 16-byte structs (`offset: u32, len: u16, _pad: u16, value: u64`). No gaps.
3. **`buffer: Vec<u8>`** — contiguous key byte storage. No per-key heap allocation.

Lookup path: hash query → probe `ids[]` → check high bits for fast reject → read `entries[idx]` (offset+len+value in one cache line) → compare `buffer[off..off+len]` against query.

**Strengths**: best build speed (9.7ms at 1M, 20x faster than HashMap), 2.5x less RAM than HashMap (30MB), good miss latency (3.2µs).
**Weaknesses**: hit latency (6.8µs at 1M) slower than HashMap+Fx (4.9µs) due to two-step indirection (ids→entries→buffer = 2 cache misses vs hashbrown's 1).

#### Evolution of FlatStringMap

| Version | RAM @ 1M | Hit @ 1M | Design |
|---|---|---|---|
| v1: single Slot struct (24 bytes/slot) | 56 MB | **3.9 µs** | All data in one struct per hash slot. Power-of-2 table with 87.5% load jumped to 2M slots. |
| v2: Lucene SoA (separate arrays) | **28 MB** | 8.6 µs | Sparse `ids[]` (4B/slot) + 3 dense arrays. Minimal RAM but 3 cache misses per hit. |
| v3: hybrid (ids[] + Entry struct) | 30 MB | 6.8 µs | Sparse `ids[]` + dense `Entry` struct. One struct read after ids lookup. |

The v1 layout had the best hit latency (3.9µs — everything in one cache line) but wasted RAM because the 24-byte Slot struct was stored in a sparse power-of-2 table. The Lucene-style split (v2) slashed RAM by separating the sparse table (4B/slot) from dense entry data, but scattered reads across 3 arrays. The hybrid v3 recovers most of the latency by packing entry data into a single 16-byte struct.

## Conclusions

**For read-heavy workloads where latency is king**: `frozen-collections` FzStringMap (4.8µs hit, 47MB) or `HashMap<String, u64, FxBuildHasher>` (4.9µs hit, 75MB). Frozen saves 38% RAM with marginally better hit latency.

**For memory-constrained workloads**: FlatStringMap hybrid (6.8µs hit, 30MB) or Cedar (8.0µs hit, 21MB). Both offer 2.5-3.5x RAM reduction vs HashMap with acceptable latency.

**For frequent index rebuilds** (e.g. segment reloads): FlatStringMap hybrid builds in 9.7ms at 1M keys — 20x faster than HashMap. Combined with 60% RAM savings, this is the best choice when build frequency matters.

**Not recommended**: BTree (worst of all worlds), Sorted Vec (too slow for point lookups), FMPH/Boomphf (no miss detection, slow hits despite tiny RAM).

**Key insight**: the 75MB HashMap footprint is dominated by per-key `String` overhead (24-byte struct + heap allocation + allocator metadata), not the hash table itself. Any structure that avoids per-key heap allocation — arena-backed maps, tries, FST — achieves significant RAM savings. The remaining design tradeoff is between lookup speed (favors flat hash tables) and memory density (favors compressed representations like FST/FMPH).
