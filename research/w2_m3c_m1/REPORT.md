# Wave 2: M3c (Jump-Indexed Sparse Backward `Φ_k`) & End-to-End Parallel M1-lin

> Status: **PRE-REGISTRATION** (frozen before writing or running any benchmark).
> Host caveat: research host is a shared 4-vCPU cloud VM (Intel Xeon Platinum 8581C, Sapphire Rapids-class, 2.1 GHz, no hardware PMU, Valgrind LL = 264 MiB). All wall-clock timings and ratios are **indicative only**; any adoption or ranking decision requires a registered recipe on the i9-10900K.

## Question

Wave 1 unlocked two facts that motivate a new mechanism **M3c**:
1. `census-redecode` (`7a77e458`): backward reachability from the final 32 KiB summary `Φ_k` is only **1.14%–4.29% of tokens** (1.73%–7.36% of output bytes) on `wd-256`, **0.89%–4.24%** on `wd-64`, and **2.02%–7.36%** on `binary`.
2. `token-summary` (`d41332c3`): tokens-only construction (`m3b_ctor`, Huffman → `(lits, cmds)` with zero `u16` ring) runs at **1.397 GB/s** (`42.44 ms` on `wd-64` 1 MiB, `0.778× u8_direct`), leaving **`26.35 ms`** of headroom below `m3a_lin_ctor` (`68.79 ms` at 320 KiB `RingLinear`, and potentially slightly higher at the i9-safe `<= 192 KiB` `RingLinear`).

M3b lost to M3a-lin because its backward resolver (`compute_phi_demand`) scanned **99.8% of `cmds`** linearly in reverse (`31.36 ms` on `wd-64`, `2.91 ms` on `source`). **M3c** tests whether adding coarse 4 KiB (or 8 KiB) output-offset checkpoints during `m3b_ctor` and jumping directly over dead megabytes with a demand-driven `pos >> 12` page-bucket / max-heap resolver reduces `Φ_k` construction strictly below **`m3a_lin_ctor` (`<= 192 KiB` `RingLinear`)**.

In parallel, we build a complete, hardened, zero-`unsafe` end-to-end parallel **M1-lin** (`RingLinear <= 192 KiB` bounded Pass 1 + known-window `u8` Pass 2 + stripe-fused CRC-32) supporting both `decode_fresh` (single contiguous allocation, no 2× doubling, disjoint slice writes) and `decode_stream` (bounded recycled buffers), fixing every Wave 1 audit defect.

## Mechanisms Under Test

1. **M3c (`m3b_ctor_ck` + `jump_backward_phi` + `replay_u8_fast`)**:
   - During `m3b_ctor` (Huffman → `(lits, cmds)` only, zero `u16` ring), record a coarse checkpoint `(cmd_idx, lit_idx, out_pos)` every **4 KiB** (`PAGE_SHIFT = 12`) — also sweep **8 KiB** (`PAGE_SHIFT = 13`) as a secondary checkpoint-granularity sensitivity check.
   - Expected checkpoint overhead: `12 B / 4 KiB = 0.0029 B/B` (or `8 B / 4 KiB` / `12 B / 8 KiB = 0.0015 B/B`).
   - Resolve `Φ_k` backward from `[out_len - 32768 .. out_len)` (or `[0 .. out_len)` for chunks `< 32 KiB`, pre-seeding `dst_slot < 32768 - out_len` with direct window markers `256 + slot`).
   - Compare resolver variants:
     - `jump_heap`: max-heap (`BinaryHeap`) ordered by `pos`, jumping via `checkpoints[pos >> shift]`.
     - `jump_bucket`: page-bucketed descending sweep using a `u64` non-empty page bitset + flat pool + `next_slot` deduplication chain (zero heap allocations in the hot loop), scanning each active page once forward from its checkpoint.
     - `jump_bucket_batch`: same as `jump_bucket`, plus a direct single-pass tail walk over `[out_len - 32768 .. out_len)` (emitting only cross-boundary `< out_len - 32768` requests into buckets) and batched span handling inside a command/match (`src_pos = match_start - dist + ((pos - match_start) % dist)`).
2. **M3a-lin (`RingLinear <= 192 KiB` fused + tokens)**:
   - Ported from `w1-token-summary` with `LIN_BUF_LEN = 98_304` `u16` (**192.0 KiB exact**, fitting i9-10900K's 256 KiB L2 with 64 KiB left for Huffman tables and stack) and `LIN_REWIND_AT = LIN_BUF_LEN - LIN_OUT_MARGIN`.
3. **M1-lin (End-to-End Parallel, always built)**:
   - Pass 1: `RingLinear <= 192 KiB` bounded decode → `(Φ_k, out_len, end_bitpos, finished)`.
   - Serial window resolution: `resolve_phi` across chunks (handling `< 32 KiB` chunks and short histories with `BOT` markers).
   - Pass 2: known-window `u8` decode (`fast::Decoder` with `limit <= OUT_MARGIN (322)` guard and `dynamic_header` strict bounds check) + **stripe-fused CRC-32** (64 KiB stripes) + `crc32fast::Hasher::combine` + ISIZE mod `2^32`.
   - Two API modes: `decode_fresh` (single contiguous allocation for whole member, disjoint mutable slice writes per chunk, no 2× doubling) and `decode_stream` (bounded recycled chunk buffers, streaming out in order).
   - All Wave 1 fixes: `FHCRC` CRC-16 check, false-positive chaining merge (merge/extend on error or `end != s_next`), `< 32 KiB` chunks, short histories (`BOT`), multi-member concatenation (incl. 2-byte `"[\n"` and empty leading member), clean `Err` on all malformed/truncated inputs (zero panics, zero `unsafe`).

## Pre-Registered Hypotheses

- **H1 (M3c checkpoint overhead)**: Adding 4 KiB checkpoint snapshots to `m3b_ctor` increases constructor time by **≤ +5%** and adds **≤ 0.004 B/B** metadata.
- **H2 (M3c dead-page skip & `jump_phi` time)**: Because only `1.1%–4.3%` of tokens on `wd-256` are reachable from `Φ_k`, `jump_bucket_batch` visits far fewer commands than `m3b_phi`'s `99.8%` linear scan — expected **≤ 20%** of commands on `wd-64` and `wd-256` (hypothesis: `s_jump_phi` < `20 ms` on `wd-64`, beating `s_m3b_phi`'s `31.36 ms`).
- **H3 (M3c vs M3a-lin constructor break-even)**: Even if `jump_phi` skips 80%+ of commands, random page jumps incur pointer-chasing / D1-miss / command-scan costs. **Hypothesis**: `m3b_ctor_ck + jump_phi` will beat `m3a_lin_ctor` (`<= 192 KiB`) if and only if `jump_phi` costs `< (m3a_lin_ctor - m3b_ctor_ck)` (~`0.45× u8_direct` on `wd-64`).
- **H4 (End-to-end parallel scaling)**: M1-lin (and M3c if advanced) achieves 100% SHA-256 exactness across `wd-256`, `wd-64`, `source`, `binary` at `1, 2, 4` threads and `545/545` adversarial checks with zero `unsafe` and zero panics.

## Pre-Registered Break-Even Bar & Stop Rule (M3c)

1. **Correctness gate (hard)**: `M3c`'s `Φ_k` must match `RingLinear` **slot-for-slot** (all `32,768` entries) on ALL speculative chunks of `wd-256`, `wd-64`, `source`, `binary`, plus overlapping copies `dist = 1..12` `len = 258`, stored blocks, `< 32 KiB` chunks, short history, and invalid distances.
2. **Paired shuffled A/B**: 12 rounds (round 0 warmup dropped, 11 measured rounds), deterministic xorshift shuffle per round, log-scale geometric mean and 95% two-sided Student's t-CI (`df = 10`, `t = 2.2281388519649385`), pre-faulted recycled buffers (compute A/B), plus Cachegrind (`Ir`, `D1m`, `LLdm`) on `wd-64`, `wd-256`, `source`, `binary`.
3. **ADVANCE M3c** (and wire it into end-to-end parallel `decode_fresh` & `decode_stream`) ONLY if:
   - `time(m3b_ctor_ck + best_jump_phi) / time(m3a_lin_ctor_192k)` has **95% CI upper bound < 1.00** on **BOTH `wd-64` AND `wd-256`**.
4. **STOP M3c** if:
   - `m3b_ctor_ck + best_jump_phi` loses or ties `m3a_lin_ctor_192k` (95% CI upper bound `>= 1.00` on either `wd-64` or `wd-256`). Record an honest "Records by the book" postmortem breaking down checkpoint overhead, pages visited, commands scanned, D1/LL misses, and pointer-chasing cost vs `RingLinear <= 192 KiB`.

---

## Results

> **Status: COMPLETE** (`#![forbid(unsafe_code)]`, zero `unsafe`, zero `csrc/isal_shim.c`, `src/` untouched).
> **Host caveat:** All wall-clock timings and ratios are from a shared 4-vCPU cloud VM (Intel Xeon Platinum 8581C, Sapphire Rapids-class, 2.1 GHz base, no hardware PMU; Valgrind LL = 264 MiB). Timings are **indicative only**; any adoption or ranking decision requires a registered recipe on the i9-10900K.
> **Final Verdict on M3c: STOP (honest falsification per pre-registered stop rule).**
> **Final Verdict on M1-lin (`RingLinear <= 192 KiB`): VERIFIED HARDENED BASELINE (545/545 adversarial PASS, 4/4 corpora SHA-256 exact at 1/2/4T in both `decode_fresh` and `decode_stream`), losing 16%–26% single-thread compute to `m3a_lin_fast_total`.**

### 1. Exact Verification Gate (100% PASS)

#### 1a. M3c Slot-for-Slot `Φ_k` Verification vs `RingLinear <= 192 KiB` (`data/verify_m3c.txt`)

All 3 jump-backward resolvers (`jump_bucket`, `jump_bucket_batch`, and single-visit L1 reverse sweep `rev_l1` at both 4 KiB and 8 KiB, plus `jump_heap` on edges, all `source` chunks, and chunk 0 of each corpus) matched `RingLinear` (`LIN_BUF_LEN = 98,304 u16 = 192.0 KiB exact`) on all 32,768 `Φ_k` slots, `out_len`, `end_bitpos`, and `finished`:

- **Synthetic edges**: **75/75 PASS** (overlapping matches `dist=1..12` `len=258` from markers and crossing the 32 KiB window boundary, stored blocks `0..65535` incl. exact 4 KiB / 8 KiB page boundaries, mixed stored/fixed multi-page marker chains, 120 KiB deep jump chain, invalid distance code 30 rejection).
- **Corpora (67/67 speculative chunks `k >= 1`)**:
  - `wd-256` @ 1024 KiB: 38/38 chunks (`260,560,585 B`) PASS
  - `wd-64` @ 1024 KiB: 9/9 chunks (`59,274,221 B`) PASS
  - `source` @ 128 KiB: 2/2 chunks (`846,834 B`) PASS
  - `binary` @ 256 KiB: 18/18 chunks (`16,625,115 B`) PASS

#### 1b. Adversarial Suite (545/545 PASS) & 4-Corpus SHA-256 (`data/verify_adv.txt`)

Imported verbatim from `w1-audit-control` (`973972cb`), wired through hardened `fast::Decoder`, `RingLinear <= 192 KiB` + `M3c`, and `m1_lin::decode_fresh` + `decode_stream`:

- **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**
  - Fixes verified: `limit <= OUT_MARGIN (322)` guard (zero panic/overflow on `dyn_single_dist_incomplete/fast_decode`), `hlit <= 286 && hdist <= 30` strict checks in all decoders, `FHCRC` CRC-16 verification, short chunks `< 32 KiB` (`0, 1, 100, 32767 B`), short histories (`BOT_MARKER`), multi-member concatenation (2-byte leading `"[\n"` and empty leading member), planted finder false-positive chaining merge recovery, truncation/malformed CRC/ISIZE rejection with zero panics.
- **Extra end-to-end truncation/trailer checks** on `source.tar.gz` (`cut ∈ {0,1,2,5,9,10,50,50%,len-1}`, flipped CRC, flipped ISIZE): all cleanly returned `Err` in both `decode_fresh` and `decode_stream`.
- **Exact SHA-256 at `1, 2, 4` threads × `{decode_fresh, decode_stream}` (24/24 runs PASS vs `MANIFEST.json`)**:
  - `wd-256.json.gz` (39 chunks, 0 merges, `268,385,295 B`): `5de4eebf...9efea868`
  - `wd-64.json.gz` (10 chunks, 0 merges, `67,098,931 B`): `f01838cbc755...e014ed3`
  - `source.tar.gz` (3 chunks, 0 merges, `1,423,360 B`): `273ac5eac0e8...5b9a13d`
  - `binary.tar.gz` (19 chunks, 0 merges, `17,428,480 B`): `bc871f1b1a70...6ab9e6`

### 2. M3c Page-Visit & Command-Scan Census (`data/verify_m3c.txt`)

Two iterations were measured: initial forward-scan page buckets (`bucket4k`, `batch4k`) and the optimal single-visit-per-page L1 reverse sweep (`rev4k`, `rev8k` using `ck[pg]..ck[pg+1]` bounds + 512 B `act_bits` + 16 KiB `act_node` directly in L1):

| Corpus (`chunk_kib`) | `tok` B/B | `ck4` B/B | `ck8` B/B | `batch4k` pages / cmds | **`rev4k` pages / cmds** | **`rev8k` pages / cmds** | `rev4k` pushed / dedup |
|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` (1024) | 0.2280 | 0.00293 | 0.00147 | 207.8% / 106.3% | **80.3% / 54.5%** | 90.2% / 66.4% | 4.42M / 1.11M |
| `wd-64` (1024) | 0.2347 | 0.00293 | 0.00147 | 189.7% / 101.9% | **72.8% / 49.8%** | 85.0% / 61.9% | 617K / 264K |
| `source` (128) | 0.4000 | 0.00295 | 0.00147 | 408.7% / 286.4% | **95.7% / 91.0%** | 98.1% / 94.8% | 83K / 59K |
| `binary` (256) | 0.4108 | 0.00294 | 0.00147 | 453.0% / 286.4% | **35.2% / 34.9%** | 38.1% / 37.4% | 246K / 426K |

**Key discovery (Poisson page dilution):** Forward-scan buckets (`batch4k`) revisited pages 190%–453% because intra-page matches re-queued into the same page. Fixing that with `rev4k` strictly bounded visits to `<= 100%`, cutting `wd-256` pages from `207.8% → 80.3%` and commands from `106.3% → 54.5%` (`binary` dropped to `34.9%`). Yet even with only `1.5%–1.7%` reachable tokens (`census-redecode`), scattering ~2.5 reachable tokens per 4 KiB page still activates `72.8%–80.3%` of Wikidata pages and forces scanning `~50%–55%` of all commands!

### 3. M3c vs `m3a_lin_ctor_192k` Paired Shuffled A/B (`data/ab_m3c_*.csv`, 11 rounds after warmup, `df=10`)

#### Median Wall-Clock Timings (ms / GB/s)

| Arm | `wd-64` (59.3 MB) | `wd-256` (260.6 MB) | `source` (0.85 MB) | `binary` (16.6 MB) |
|---|---:|---:|---:|---:|
| `u8_direct` | 53.640 ms (1.105 GB/s) | 231.869 ms (1.124 GB/s) | 0.963 ms (0.879 GB/s) | 21.533 ms (0.772 GB/s) |
| `m1_linring_192k` | 117.687 ms (0.504 GB/s) | 514.252 ms (0.507 GB/s) | 2.207 ms (0.384 GB/s) | 45.266 ms (0.367 GB/s) |
| **`m3a_lin_ctor_192k`** | **67.422 ms (0.879 GB/s)** | **296.132 ms (0.880 GB/s)** | **1.244 ms (0.681 GB/s)** | **25.135 ms (0.661 GB/s)** |
| `m3b_ctor` (no ck) | 42.638 ms (1.390 GB/s) | 185.877 ms (1.402 GB/s) | 0.819 ms (1.034 GB/s) | 18.150 ms (0.916 GB/s) |
| `m3b_ctor_ck4k` | 44.446 ms (1.334 GB/s) | 196.918 ms (1.323 GB/s) | 0.876 ms (0.966 GB/s) | 19.098 ms (0.870 GB/s) |
| `m3b_ctor_ck8k` | 44.477 ms (1.333 GB/s) | 194.557 ms (1.339 GB/s) | 0.900 ms (0.941 GB/s) | 19.236 ms (0.864 GB/s) |
| `m3c_phi_bucket_4k` | 47.967 ms (1.236 GB/s) | 258.679 ms (1.007 GB/s) | 8.205 ms (0.103 GB/s) | 92.248 ms (0.180 GB/s) |
| `m3c_phi_batch_4k` | 28.646 ms (2.069 GB/s) | 174.527 ms (1.493 GB/s) | 4.169 ms (0.203 GB/s) | 21.491 ms (0.774 GB/s) |
| `m3c_phi_rev4k` | 30.514 ms (1.943 GB/s) | 164.757 ms (1.581 GB/s) | 3.031 ms (0.279 GB/s) | 16.585 ms (1.002 GB/s) |
| `m3c_phi_rev8k` | 33.653 ms (1.761 GB/s) | 175.636 ms (1.484 GB/s) | 3.028 ms (0.280 GB/s) | 16.233 ms (1.024 GB/s) |
| `m3c_ctor_plus_batch_4k` | 74.480 ms (0.796 GB/s) | 376.823 ms (0.691 GB/s) | 5.030 ms (0.168 GB/s) | 40.885 ms (0.407 GB/s) |
| `m3c_ctor_plus_rev4k` | 76.115 ms (0.779 GB/s) | 368.111 ms (0.708 GB/s) | 3.927 ms (0.216 GB/s) | 35.862 ms (0.464 GB/s) |
| `m3c_ctor_plus_rev8k` | 79.957 ms (0.741 GB/s) | 387.321 ms (0.673 GB/s) | 3.836 ms (0.221 GB/s) | 35.930 ms (0.463 GB/s) |
| **`m3a_lin_fast_total`** | **93.316 ms (0.635 GB/s)** | **443.577 ms (0.587 GB/s)** | **1.735 ms (0.488 GB/s)** | **34.137 ms (0.487 GB/s)** |
| `m3c_rev4k_total` | 101.954 ms (0.581 GB/s) | 495.987 ms (0.525 GB/s) | 4.640 ms (0.182 GB/s) | 45.970 ms (0.362 GB/s) |
| `m3c_rev8k_total` | 104.735 ms (0.566 GB/s) | 520.406 ms (0.501 GB/s) | 4.331 ms (0.196 GB/s) | 46.124 ms (0.360 GB/s) |

#### Paired Geometric-Mean Ratios `[95% t-CI]` (`< 1.00` means numerator faster)

| Ratio | `wd-64` | `wd-256` | `source` | `binary` |
|---|---|---|---|---|
| `m3b_ctor_ck4k / m3b_ctor` | `1.0499 [1.0074, 1.0942]` | `1.0946 [1.0199, 1.1748]` | `1.1074 [0.9796, 1.2518]` | `1.0726 [1.0265, 1.1208]` |
| `m3b_ctor_ck8k / m3b_ctor` | `1.0322 [1.0069, 1.0580]` | `1.0522 [1.0291, 1.0758]` | `1.1245 [0.9773, 1.2939]` | `1.0780 [1.0044, 1.1569]` |
| **`m3c_ctor_plus_rev4k / m3a_lin_ctor_192k`** | **`1.0999 [1.0406, 1.1626]`** | **`1.1764 [1.0436, 1.3261]`** | **`3.0975 [2.7878, 3.4416]`** | **`1.4563 [1.3613, 1.5578]`** |
| `m3c_ctor_plus_batch_4k / m3a_lin_ctor_192k` | `1.1055 [1.0037, 1.2177]` | `1.2002 [1.0598, 1.3593]` | `4.0372 [3.6114, 4.5132]` | `1.6379 [1.5646, 1.7146]` |
| `m3c_ctor_plus_rev8k / m3a_lin_ctor_192k` | `1.1830 [1.1072, 1.2639]` | `1.2148 [1.0968, 1.3455]` | `3.0263 [2.7650, 3.3122]` | `1.4280 [1.3819, 1.4755]` |
| `m3c_rev4k_total / m3a_lin_fast_total` | `1.1507 [1.0082, 1.3134]` | `1.1691 [1.0354, 1.3200]` | `2.5707 [2.3319, 2.8341]` | `1.3647 [1.2885, 1.4455]` |
| `m3c_rev4k_total / m1_linring_192k` | `0.8973 [0.7771, 1.0360]` | `0.9837 [0.9011, 1.0737]` | `2.0675 [1.9779, 2.1612]` | `1.0120 [0.9323, 1.0984]` |
| **`m3a_lin_fast_total / m1_linring_192k`** | **`0.7798 [0.7485, 0.8123]`** | **`0.8414 [0.7894, 0.8968]`** | **`0.8043 [0.7450, 0.8683]`** | **`0.7415 [0.6996, 0.7859]`** |

### 4. Cachegrind Counts (`data/cachegrind_ir.txt`, `data/cachegrind_summary.txt`, `--cache-sim=yes`)

| Corpus | Arm | `Ir` | `D refs` (rd / wr) | `D1 misses` | `LLd misses` (rd / wr) |
|---|---|---:|---:|---:|---:|
| `wd-64` (1024 KiB) | `m3a_lin_ctor_192k` | 1,371,446,232 | 563.2M (327.2M / 236.1M) | 10,602,960 | 365,575 (160.9K / 204.7K) |
| `wd-64` (1024 KiB) | `m3b_ctor_ck4k` | 1,059,929,506 | 408.2M (243.2M / 165.0M) | 6,124,391 | 364,128 (160.9K / 203.3K) |
| `wd-64` (1024 KiB) | `m3c_ctor_plus_rev4k` | 1,340,248,311 | 520.8M (319.9M / 200.8M) | **7,331,922** | 441,024 (160.9K / 280.2K) |
| `wd-64` (1024 KiB) | `m1_linring_192k` | 1,649,463,472 | 586.9M (346.8M / 240.1M) | 11,506,362 | 471,778 (160.9K / 310.9K) |
| `wd-256` (1024 KiB) | `m3a_lin_ctor_192k` | 5,665,939,671 | 2,330.4M (1,354.3M / 976.1M) | 44,020,699 | 1,343,753 (628.7K / 715.0K) |
| `wd-256` (1024 KiB) | `m3b_ctor_ck4k` | 4,303,991,090 | 1,646.2M (984.7M / 661.4M) | 24,228,011 | 1,342,291 (628.7K / 713.6K) |
| `wd-256` (1024 KiB) | `m3c_ctor_plus_rev4k` | 5,812,857,340 | 2,268.5M (1,413.7M / 854.7M) | **29,570,087** | 1,343,830 (628.7K / 715.1K) |
| `wd-256` (1024 KiB) | `m1_linring_192k` | 6,870,876,981 | 2,445.9M (1,445.6M / 1,000.3M) | 48,386,561 | 1,336,318 (628.7K / 707.6K) |
| `source` (128 KiB) | `m3a_lin_ctor_192k` | 56,643,194 | 19.1M (11.2M / 7.8M) | 301,769 | 42,963 (8.3K / 34.7K) |
| `source` (128 KiB) | `m3b_ctor_ck4k` | 50,973,892 | 16.8M (9.9M / 6.9M) | 221,282 | 41,939 (8.3K / 33.7K) |
| `source` (128 KiB) | `m3c_ctor_plus_rev4k` | 78,566,311 | 29.1M (18.3M / 10.9M) | 415,139 | 78,224 (8.3K / 69.9K) |
| `source` (128 KiB) | `m1_linring_192k` | 63,647,011 | 20.0M (11.9M / 8.1M) | 317,207 | 46,983 (8.3K / 38.7K) |
| `binary` (256 KiB) | `m3a_lin_ctor_192k` | 601,500,805 | 220.5M (133.0M / 87.5M) | 3,273,602 | 223,032 (79.0K / 144.0K) |
| `binary` (256 KiB) | `m3b_ctor_ck4k` | 500,536,707 | 175.0M (107.1M / 67.9M) | 2,029,364 | 221,836 (79.0K / 142.8K) |
| `binary` (256 KiB) | `m3c_ctor_plus_rev4k` | 675,178,461 | 248.9M (157.7M / 91.2M) | 3,175,136 | 290,429 (79.0K / 211.4K) |
| `binary` (256 KiB) | `m1_linring_192k` | 727,330,961 | 232.2M (141.9M / 90.2M) | 3,546,375 | 228,513 (79.0K / 149.5K) |

(Extra `wd-64` arms in `data/cachegrind_summary.txt`: `m3c_ctor_plus_batch_4k` = `6.85M` D1m / `394K` LLdm; `m3a_lin_fast_total` = `11.78M` D1m / `480K` LLdm; `m3c_rev4k_total` = `8.51M` D1m / `555K` LLdm.)

### 5. Postmortem ("Records by the Book"): Why M3c Lost Despite 31%–33% Fewer D1 Misses

**M3c is decisively STOPPED** (`m3c_ctor_plus_rev4k / m3a_lin_ctor_192k` 95% CIs are wholly **> 1.00** on all 4 corpora: `wd-64` `1.0999 [1.0406, 1.1626]`, `wd-256` `1.1764 [1.0436, 1.3261]`, `source` `3.0975 [2.7878, 3.4416]`, `binary` `1.4563 [1.3613, 1.5578]`).

The Cachegrind paradox (`-30.8%` to `-32.8%` D1 misses and `-2.3%` `Ir` on `wd-64`, yet `+10.0%` to `+17.6%` slower!) has three exact root causes:

1. **Effective IPC collapse from pointer-chasing & data-dependent branches:** Comparing incremental work over `m3b_ctor_ck4k`:
   - `wd-64` `rev4k`: `+280.3M Ir` / `+31.67 ms` = **`8.85 GIr/s`**
   - `wd-64` `RingLinear`: `+311.5M Ir` / `+22.98 ms` = **`13.56 GIr/s`** (**1.53× higher throughput per instruction**)
   - `wd-256` `rev4k`: `+1,508.9M Ir` / `+171.19 ms` = **`8.81 GIr/s`**
   - `wd-256` `RingLinear`: `+1,361.9M Ir` / `+99.21 ms` = **`13.73 GIr/s`** (**1.56× higher throughput per instruction**)
   `RingLinear` takes regular L2-resident `w5!` 20-`u16` word copies with near-zero branch mispredicts and high MLP; `rev4k` executes serial linked-list dereferences (`sc.nodes`, `sc.slot_next`), per-command bitset scans, and unpredictable branches (`bits == 0`, `src < 0`, `src >= pg_start`, `act_bits` collision).
2. **Poisson page dilution over variable-length commands:** Even though only `1.5%–1.7%` of tokens are reachable on Wikidata @ 1 MiB, scattering ~2.5 reachable tokens per 4 KiB page touches **`72.8%`–`80.3%` of all 4 KiB pages** and forces scanning **`49.8%`–`54.5%` of all commands** in a second serial pass (worse at 8 KiB: `85.0%`–`90.2%` of pages, `61.9%`–`66.4%` of commands).
3. **Checkpoint overhead + fixed per-chunk scratch cost:**
   - Online checkpointing (`m3b_ctor_ck4k / m3b_ctor`) costs **`+5.0%` (`wd-64`) to `+9.5%` (`wd-256`)** (`+1.8 ms` to `+11.0 ms`), consuming part of the `m3b_ctor` headroom before `rev4k` even starts (H1 failed on `wd-256`/`binary` wall time, passed on `0.00293 B/B` size).
   - Fixed per-chunk scratch initialization/writeback makes `source` (2 chunks, `0.85 MB`) **3.10× slower** with nearly 2× `LLd` write misses (`69.9K` vs `34.7K`).

### 6. End-to-End Parallel M1-lin Benchmarks (`data/e2e_m1_*.csv`, 11 rounds after warmup)

Full hardened pipeline (`pad_input` + `parse_gzip_header` w/ `FHCRC` + parallel `find_chunks` + `RingLinear <= 192 KiB` Pass 1 + chaining merge + sequential window resolve + disjoint-slice Pass 2 w/ stripe-fused CRC-32 + `Hasher::combine` + trailer check). `decode_fresh` times call-only (single contiguous allocation, drop outside timer); `decode_stream` reuses caller-owned `StreamScratch`:

| Corpus (`chunk_kib`, out B) | Mode | T=1 med (GB/s) | T=2 med (GB/s) | T=4 med (GB/s) |
|---|---|---:|---:|---:|
| **`wd-256`** (1024, 268.4 MB) | `m1_lin_fresh` | 690.478 ms (0.389 GB/s) | 443.253 ms (0.605 GB/s) | 396.936 ms (0.676 GB/s) |
| **`wd-256`** (1024, 268.4 MB) | `m1_lin_stream` | 574.184 ms (0.467 GB/s) | 326.300 ms (0.823 GB/s) | **312.231 ms (0.860 GB/s)** |
| **`wd-64`** (1024, 67.1 MB) | `m1_lin_fresh` | 173.379 ms (0.387 GB/s) | 143.997 ms (0.466 GB/s) | 121.511 ms (0.552 GB/s) |
| **`wd-64`** (1024, 67.1 MB) | `m1_lin_stream` | 139.313 ms (0.482 GB/s) | 138.009 ms (0.486 GB/s) | **95.217 ms (0.705 GB/s)** |
| `source` (128, 1.42 MB) | `m1_lin_fresh` | 12.930 ms (0.110 GB/s) | 11.957 ms (0.119 GB/s) | 14.656 ms (0.097 GB/s) |
| `source` (128, 1.42 MB) | `m1_lin_stream` | 11.525 ms (0.123 GB/s) | 12.401 ms (0.115 GB/s) | 14.656 ms (0.097 GB/s) |
| `binary` (256, 17.4 MB) | `m1_lin_fresh` | 64.913 ms (0.268 GB/s) | 65.547 ms (0.266 GB/s) | 48.440 ms (0.360 GB/s) |
| `binary` (256, 17.4 MB) | `m1_lin_stream` | 65.775 ms (0.265 GB/s) | 69.226 ms (0.252 GB/s) | 55.702 ms (0.313 GB/s) |

**Comparison context:** Shrinking `RingLinear` from Wave 1's 320 KiB to **192.0 KiB exact** preserved or slightly improved `m3a_lin_ctor` speed (`67.42 ms` vs Wave 1's `68.79 ms` on `wd-64`), and in direct paired compute A/B **`m3a_lin_fast_total` beats `m1_linring_192k` by 16%–26% across all 4 corpora** (`0.7798` `wd-64`, `0.8414` `wd-256`, `0.8043` `source`, `0.7415` `binary`). Keep **M1-lin** strictly as the clean, hardened `<= 192 KiB` re-decode control baseline alongside **M3a-lin** on the i9-10900K (where M1-lin's lower DRAM traffic ~1.73 B/B vs M3a-lin's ~2.12 B/B fresh can still be tested directly at `t=4..20`).

### 7. Pre-Registered Hypothesis Scorecard

- **H1 (checkpoint overhead `<= +5%`, `<= 0.004 B/B`):** Size **PASS** (`0.00293 B/B` at 4 KiB, `0.00147 B/B` at 8 KiB). Time **FAIL** on `wd-256` (`+9.5%`) and `binary` (`+7.3%`).
- **H2 (`rev4k` skips commands, `< 20 ms` on `wd-64`):** Command skip **PARTIAL** (`49.8%` on `wd-64`, `54.5%` on `wd-256`, `34.9%` on `binary` — far above 20% due to Poisson page dilution). Time **FAIL** (`30.51 ms` on `wd-64` vs `20 ms` bar).
- **H3 (`m3b_ctor_ck + jump_phi < m3a_lin_ctor_192k`):** **FAIL / STOP M3c** (`1.100×` `wd-64`, `1.176×` `wd-256`, `3.098×` `source`, `1.456×` `binary`, all 95% CIs wholly `> 1.00`).
- **H4 (M1-lin 545/545 adversarial + 4 corpora SHA-256 exact at 1/2/4T):** **PASS** (`545/545`, `0 fail`, `0 panic`, `0 known_gap`; 24/24 corpus SHA-256 exact; zero `unsafe`).

## Raw Data Artifacts

- `research/w2_m3c_m1/data/verify_m3c.txt`
- `research/w2_m3c_m1/data/verify_adv.txt`
- `research/w2_m3c_m1/data/ab_m3c_{wd64,wd256,source,binary}.csv`
- `research/w2_m3c_m1/data/e2e_m1_{wd64,wd256,source,binary}.csv`
- `research/w2_m3c_m1/data/cachegrind_summary.txt`
- `research/w2_m3c_m1/data/cachegrind_ir.txt`
