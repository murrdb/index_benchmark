# String-to-Integer Index: Data Structure Benchmark Report v2

Benchmark comparing data structures for immutable string-to-u64 index lookup, targeting the [murr](https://github.com/murrdb/murr) columnar cache key index.

**Workload**: build-once-read-many. Keys are stringified integers (1..N), sorted lexicographically. Average key length ~6 bytes. Values are random u64. Lookups: 1000 random keys per iteration.

**Hardware**: Linux 6.19.8, Rust 1.94.0, criterion 0.8.

**Methodology change from v1**: lookups now use `iter_batched` with freshly generated random keys per iteration, measuring realistic cache-cold access patterns. A no-op baseline measures the key generation overhead (~9 µs per 1000 lookups). All "adjusted" latencies subtract this baseline.

## Summary Tables

### RAM Usage

| Structure | 1M | 10M | Per key (10M) | vs HashMap |
|---|---|---|---|---|
| FMPH | 8.4 MB | 84 MB | 8.4 B | 0.13x |
| Boomphf | 8.4 MB | 84 MB | 8.4 B | 0.13x |
| FST | 21 MB | 168 MB | 16.8 B | 0.27x |
| Cedar | 21 MB | 338 MB | 33.8 B | 0.54x |
| ByteMap | 30 MB | 363 MB | 36.3 B | 0.58x |
| hashbrown+arena | 44 MB | 365 MB | 36.5 B | 0.59x |
| Sorted Vec | 38 MB | 389 MB | 38.9 B | 0.62x |
| hashbrown+LeanString | — | 419 MB | 41.9 B | 0.67x |
| Frozen | 47 MB | 577 MB | 57.7 B | 0.93x |
| hashbrown+CompactString | 69 MB | 554 MB | 55.4 B | 0.89x |
| HashMap+Fx | 75 MB | 623 MB | 62.3 B | 1.00x |
| hashbrown+String | 75 MB | 623 MB | 62.3 B | 1.00x |
| AHashMap | 75 MB | 623 MB | 62.3 B | 1.00x |
| BTree | 70 MB | 705 MB | 70.5 B | 1.13x |

### Build Latency (1M keys)

| Structure | Time | vs HashMap |
|---|---|---|
| ByteMap | 21 ms | 11x faster |
| Sorted Vec | 23 ms | 10x faster |
| hashbrown+arena | 34 ms | 7x faster |
| Cedar | 51 ms | 4x faster |
| FST | 54 ms | 4x faster |
| FMPH | 54 ms | 4x faster |
| Boomphf | 89 ms | 2.5x faster |
| hashbrown+CompactString | 101 ms | 2.2x faster |
| Frozen | 142 ms | 1.6x faster |
| BTree | 171 ms | 1.3x faster |
| AHashMap | 202 ms | 1.1x faster |
| HashMap+Fx | 222 ms | baseline |
| hashbrown+String | 244 ms | 0.9x |

### Get Hit Latency @ 10M (1000 lookups, baseline-adjusted)

| Structure | Raw (µs) | Adjusted (µs) | Per lookup (ns) |
|---|---|---|---|
| hashbrown+LeanString | 82.4 | 73.4 | 73 |
| hashbrown+CompactString | 83.7 | 74.7 | 75 |
| hashbrown+arena | 93.3 | 84.3 | 84 |
| hashbrown+String | 100.5 | 91.5 | 92 |
| Frozen | 101.7 | 92.7 | 93 |
| HashMap+Fx | 102.6 | 93.6 | 94 |
| AHashMap | 105.6 | 96.6 | 97 |
| Cedar | 121.6 | 112.6 | 113 |
| ByteMap | 129.0 | 120.0 | 120 |
| Boomphf | 169.1 | 160.1 | 160 |
| FMPH | 210.1 | 201.1 | 201 |
| FST | 353.1 | 344.1 | 344 |
| BTree | 823.6 | 814.6 | 815 |
| Sorted Vec | 1945.5 | 1936.5 | 1937 |

### Get Miss Latency @ 10M (1000 lookups, baseline-adjusted)

| Structure | Raw (µs) | Adjusted (µs) | Per lookup (ns) |
|---|---|---|---|
| hashbrown+arena | 36.2 | 27.2 | 27 |
| hashbrown+LeanString | 35.6 | 26.6 | 27 |
| hashbrown+CompactString | 36.3 | 27.3 | 27 |
| AHashMap | 37.1 | 28.1 | 28 |
| hashbrown+String | 38.5 | 29.5 | 30 |
| HashMap+Fx | 38.5 | 29.5 | 30 |
| ByteMap | 45.2 | 36.2 | 36 |
| Frozen | 51.9 | 42.9 | 43 |
| Cedar | 124.1 | 115.1 | 115 |
| FST | 351.2 | 342.2 | 342 |
| BTree | 862.8 | 853.8 | 854 |
| Sorted Vec | 2339.3 | 2330.3 | 2330 |

## Data Structures Tested

### ByteMap (custom, arena-backed)

Custom arena-backed open-addressing hashmap. Three-component layout:

1. **`ids: Vec<u32>`** — sparse hash table (4 bytes/slot, 50% load). Each slot packs high hash bits (for fast rejection) and entry index into a single u32.
2. **`entries: Vec<Entry<V>>`** — dense array of `{ offset: u32, len: u32, value: V }`. No gaps.
3. **`buffer: Arena`** — contiguous key byte storage via `Arena` module. No per-key heap allocation.

Lookup: hash query -> probe `ids[]` -> check high bits for fast reject -> read `entries[idx]` -> compare `buffer[off..off+len]` against query.

**Strengths**: fastest build (21ms at 1M, 11x faster than HashMap), 58% less RAM than HashMap. Simple implementation (~300 lines). Generic over values and hashers.

**Weaknesses**: hit latency (120ns at 10M) is 60% slower than Swiss table variants due to linear probing with one-at-a-time slot checks. Miss detection (36ns) is 33% slower than Swiss table's SIMD control byte scan.

**Compact**: calling `compact()` after build shrinks `entries` and `buffer` vecs to fit, reclaiming Vec over-allocation. Saves ~25% RAM (40MB -> 30MB at 1M).

### hashbrown+arena (Swiss table + Arena)

Combines hashbrown's `HashTable<Slot>` (Swiss table) with ByteMap's `Arena` for key storage. Each slot stores `{ offset: u32, len: u32, value: u64 }` = 16 bytes.

The Swiss table uses SIMD-accelerated control bytes for probing: 1 byte per slot stores 7 bits of hash fingerprint. A 128-bit SIMD instruction compares the query fingerprint against 16 slots simultaneously.

**Strengths**: best miss detection among arena-backed designs (27ns). Good hit latency (84ns). Same RAM as ByteMap at scale (365 MB vs 363 MB at 10M).

**Weaknesses**: at 1M keys, uses 44 MB vs ByteMap's 30 MB — the Swiss table's 87.5% load factor stores 16-byte Slot structs in sparse table positions, while ByteMap's sparse table is only 4 bytes/slot. This gap closes at 10M as the key buffer dominates. Build is 60% slower than ByteMap (34ms vs 21ms).

### hashbrown+LeanString (Swiss table + 16-byte inline strings)

Standard `hashbrown::HashMap<LeanString, u64>` with FxHash. LeanString is a 16-byte string type that stores keys up to 16 bytes inline without heap allocation. Slot size = 16 (key) + 8 (value) = 24 bytes.

**Strengths**: fastest hit latency (73ns at 10M) — key data is inline in the hash table slot, so a hit requires only one cache line read (no arena indirection). Simple API — drop-in HashMap replacement, no custom data structures. Miss detection matches other Swiss table variants (27ns).

**Weaknesses**: 419 MB at 10M — 15% more than ByteMap (363 MB) because each key is padded to 16 bytes regardless of actual length (average key is ~7 bytes). Keys longer than 16 bytes fall back to heap allocation. Not suitable for long or variable-length keys.

### hashbrown+CompactString (Swiss table + 24-byte inline strings)

Standard `hashbrown::HashMap<CompactString, u64>` with FxHash. CompactString stores keys up to 24 bytes inline. Slot size = 24 (key) + 8 (value) = 32 bytes.

**Strengths**: same hit/miss latency as LeanString variant. Supports inline keys up to 24 bytes.

**Weaknesses**: 554 MB at 10M — 52% more than ByteMap, because each 24-byte CompactString wastes ~17 bytes on average for 7-byte keys. The extra 8 bytes per slot over LeanString adds up significantly at scale.

### hashbrown+String (Swiss table + heap strings)

Standard `hashbrown::HashMap<String, u64>` with FxHash. Each key is a heap-allocated String (24-byte struct: pointer + length + capacity).

**Strengths**: Swiss table probing gives good hit latency (92ns). Standard API.

**Weaknesses**: 623 MB at 10M — worst RAM among hash tables (tied with HashMap+Fx). Every key requires a separate heap allocation (24-byte String struct + heap buffer + allocator metadata). Build is slowest (244ms) due to allocation pressure.

### HashMap+Fx (std HashMap + FxHash)

Standard library HashMap with FxHash (non-cryptographic, multiply+rotate). Internally uses hashbrown's Swiss table.

**Strengths**: well-optimized in Rust std, good miss detection (30ns).

**Weaknesses**: same RAM as hashbrown+String (623 MB at 10M) — both use the same underlying Swiss table with per-key String allocation.

### AHashMap (ahash)

hashbrown HashMap with AES-NI-based ahash. Same memory layout as HashMap+Fx.

**Strengths**: hardware-accelerated hashing with good distribution.

**Weaknesses**: same RAM as HashMap+Fx. Hit latency marginally slower (97ns vs 94ns) — FxHash is faster for short keys where distribution quality matters less than raw speed.

### frozen-collections FzStringMap

Read-optimized hashmap that analyzes key data at construction time and picks an optimal internal strategy (substring hashing, Eytzinger search, etc.).

**Strengths**: competitive hit latency at 10M (93ns). Good strategy auto-selection for specific key distributions.

**Weaknesses**: 577 MB at 10M. Slowest build among hash tables (142ms) due to strategy analysis. Miss detection (43ns) is slower than Swiss table variants. Opaque internal strategy selection makes performance less predictable.

### FST (Finite State Transducer)

Immutable sorted map compressing keys into a finite state transducer. Keys are implicit in the trie structure.

**Strengths**: excellent RAM (168 MB at 10M, 3.7x smaller than HashMap). Supports prefix and range queries.

**Weaknesses**: very slow lookups — each lookup traverses the automaton byte-by-byte with a dependent memory access per character. 344ns hit at 10M. Miss is equally slow (342ns) because the automaton must be traversed to determine absence.

### Cedar (Double-Array Trie)

Keys stored implicitly in a double-array trie. Each lookup walks the key byte-by-byte: `next_state = base[s] + c`, check `check[next_state] == s`.

**Strengths**: good RAM (338 MB at 10M) due to prefix sharing. Fast build (51ms).

**Weaknesses**: hit latency (113ns at 10M) is limited by sequential dependent loads — each character requires the previous state's result. **Critical issue at scale**: miss detection collapses from 2.2µs at 1M to 115µs at 10M. At 1M the trie arrays fit in cache and misses reject on the first character (~2ns). At 10M the arrays exceed L3 cache (~338 MB), so even root-level lookups incur cache misses. Values limited to i32.

### Boomphf (Minimal Perfect Hash)

Minimal perfect hash function mapping each key to a unique index 0..N. Values in a parallel Vec<u64>. ~3-6 bits per key for the hash function.

**Strengths**: smallest RAM (84 MB at 10M) — just the hash function + values array, no key storage.

**Weaknesses**: no miss detection. Hit latency 160ns due to multi-level hash function evaluation.

### FMPH (Fingerprint-based Minimal Perfect Hash)

Similar to Boomphf using fingerprint-based algorithm at ~2.8 bits/key.

**Strengths**: smallest RAM tied with Boomphf. Fast build at 1M (54ms).

**Weaknesses**: even slower hits than Boomphf (201ns). No miss detection.

### BTreeMap

Standard library B-tree with B=6. Each node is a separate heap allocation.

**Strengths**: supports ordered iteration and range queries.

**Weaknesses**: worst in almost every metric. 705 MB at 10M, 815ns hit, 854ns miss. Rust's small B factor means many tree levels, each requiring a pointer chase.

### Sorted Vec + Binary Search

`Vec<(String, u64)>` sorted by key, lookup via `binary_search_by`.

**Strengths**: fastest build after ByteMap (23ms at 1M), simple implementation.

**Weaknesses**: slowest lookups (1937ns hit at 10M). Binary search on strings means O(log n) ≈ 23 comparisons at 10M, each doing a full memcmp on a different cache line.

## Scaling Behavior: 1M vs 10M

| Structure | Hit 1M (ns) | Hit 10M (ns) | Scaling | Reason |
|---|---|---|---|---|
| hashbrown+LeanString | ~5 | 73 | 15x | Cache misses on table slots |
| hashbrown+arena | ~5 | 84 | 17x | Cache misses on table + arena |
| HashMap+Fx | ~6 | 94 | 16x | Cache misses on table + heap strings |
| Cedar | ~5 | 113 | 23x | Trie arrays exceed L3 |
| ByteMap | ~7 | 120 | 17x | Cache misses on ids + entries + buffer |
| BTree | ~38 | 815 | 21x | Node pointer chases through cold memory |

Hash tables scale roughly proportionally to data size (cache miss rate increases linearly). Cedar and BTree degrade faster because their tree-structured lookups have more dependent memory accesses that can't be prefetched.

## Key Design Insights

### Why arena-backed maps save RAM

The 623 MB HashMap footprint at 10M is dominated by per-key `String` overhead: 24-byte struct (pointer + length + capacity) + heap allocation (key bytes + allocator metadata ~16-32 bytes). For a 7-byte key, the total per-key cost is ~50-60 bytes.

Arena-backed maps (ByteMap, hashbrown+arena) store all key bytes contiguously in a single `Vec<u8>`, paying only the actual key length (~7 bytes) plus a small metadata entry (offset + len = 8 bytes). This eliminates per-key heap allocation entirely.

### Swiss table vs linear probing

ByteMap uses linear probing with a 4-byte `ids[]` table. hashbrown uses Swiss table probing with 1-byte control bytes + SIMD scanning.

The Swiss table wins on both hit and miss latency because:
- **Misses**: SIMD scans 16 control bytes in one instruction to find empty slots. ByteMap must probe one-at-a-time until hitting an EMPTY sentinel.
- **Hits**: Swiss table's 7-bit fingerprint in the control byte provides 1-in-128 false positive rate, filtering most candidates before touching the slot data. ByteMap's high-bit rejection in `ids[]` provides fewer rejection bits (depends on table size).

However, ByteMap's `ids[]` table is more memory-efficient: 4 bytes/slot vs 16+ bytes/slot in hashbrown (where the full Slot struct lives in the sparse table). This gives ByteMap a RAM advantage at 1M (30 MB vs 44 MB) that narrows at 10M as the key buffer dominates.

### Inline strings vs arena: the RAM-latency tradeoff

| Approach | Per-key storage | Indirection | RAM @ 10M | Hit @ 10M |
|---|---|---|---|---|
| LeanString (16B inline) | 16 bytes (padded) | None | 419 MB | 73 ns |
| Arena (offset+len) | ~8 bytes meta + ~7 bytes data | 1 cache miss | 363 MB | 84-120 ns |
| CompactString (24B inline) | 24 bytes (padded) | None | 554 MB | 75 ns |
| String (24B + heap) | 24 bytes + ~23 bytes heap | 1 cache miss | 623 MB | 92 ns |

Inline strings eliminate the arena indirection but waste space padding short keys. Arena packing stores keys at their exact length but requires an extra memory access to resolve the key bytes. For short keys (<16 bytes), LeanString offers the best latency-per-byte tradeoff.

## Recommendations

### For read-heavy workloads at scale (>1M keys)

**hashbrown+LeanString** if keys are always <16 bytes: best hit latency (73ns), 33% less RAM than HashMap, drop-in API. No custom data structures needed.

**hashbrown+arena** if keys are variable-length or you need minimum RAM: same RAM as ByteMap (365 MB) with 30% better hit latency (84ns vs 120ns). Requires managing an Arena alongside the hash table.

### For frequent index rebuilds

**ByteMap**: builds in 21ms at 1M — 11x faster than HashMap, 1.6x faster than hashbrown+arena. Combined with 58% RAM savings. The hit latency penalty (120ns vs 73-84ns) is acceptable when build frequency is the bottleneck.

### For memory-constrained workloads

**FMPH/Boomphf** if miss detection isn't needed: 84 MB at 10M (7.4x less than HashMap). **Cedar** if miss detection is needed at moderate scale (<1M keys): 21 MB at 1M with fast miss rejection. At >5M keys, cedar's miss detection degrades and ByteMap/hashbrown+arena are better choices.

### Not recommended

**BTree** (worst of all worlds), **Sorted Vec** (too slow for point lookups), **hashbrown+CompactString** (same speed as LeanString but 32% more RAM), **Frozen** (unpredictable strategy selection, high RAM).
