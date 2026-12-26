# Wave 1 Probe: Direct Byte Materialisation (M2) and Window Monoid Composition (M4)

> **Environment caveat:** All timings in this report were measured on a shared 4-vCPU cloud VM
> (Intel Xeon Platinum 8581C, 2.10 GHz, Sapphire Rapids class, no hardware PMU, built with
> `-C target-cpu=x86-64-v3`). Cloud VM timings are **indicative only** and never constitute
> acceptance evidence; any surviving mechanism requires confirmation via a registered recipe on
> the target i9-10900K workstation.

## 1. Pre-Registration (written before any benchmarks were run)

- **Branch:** `research/w1-sparse-direct` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`)
- **Crate:** `research/probes/sparse_direct/` (standalone pure Rust; copied `fast.rs` control, no `csrc/isal_shim.c`, `src/` untouched)
- **Corpora (read-only `/home/antigravity/upigz-corpora/`):**
  - `wd-64.json.gz` (10,152,896 B compressed, 67,098,931 B raw, SHA-256 `6eacb241...ea7b`)
  - `source.tar.gz` (387,871 B compressed, 1,423,360 B raw, SHA-256 `c363af3b...9446`)

### 1.1 Controls

1. `u8_direct`: unmodified `fast.rs` `Decoder::run::<u8>` decoding each chunk from its known true 32 KiB window (compute/memory lower bound: 1.0 B/B output, no pass 2).
2. `m0_u16_full` (**M0**): unmodified `fast.rs` `Decoder::run::<u16>` writing into a full chunk `Vec<u16>` seeded with 32 KiB markers `[256..33024]`, then resolving tail 32 KiB window + full `u16 -> u8` pass (matching `src/par.rs`). Peak live buffer per chunk: `3.000 B/B` (+64 KiB seed window).
3. `u16_ring` (F2 reference): `fast.rs`-style `u16` pass 1 writing into a cache-resident 32 KiB `u16` ring (64 KiB), keeping only the final 32 KiB `WindowMap` (no full-chunk output buffer).

### 1.2 Hypotheses, Break-Even Bars, and Stop Rules

#### M2a: Byte Output + 1-bit Marker Bitmap + Marker Index Stream + In-Place Patch
- **Design:** Write `u8` directly (true byte for literals, placeholder `0` for markers). Maintain L1/L2-resident rolling state: `mark_bits_win: [u64; 512]` (4 KiB) and `win_idx_ring: [u16; 32768]` (64 KiB). Emit `out_bitmap: Vec<u64>` (0.125 B/B) and `marker_idx: Vec<u16>` (`2 * marker_frac` B/B) ONLY for marker positions. Patch in-place once window `W` arrives.
- **Hypothesis (H-M2a):** Cuts peak chunk buffer from `3.000 B/B` (M0) to `1.125 + 2.0 * marker_frac` B/B (+68 KiB fixed rolling state). However, per-literal/per-match bitset and ring bookkeeping will make the constructor slower than `u8_direct`, and the `trailing_zeros` + indirect-gather patch loop will likely lose to M0's branchless `u16 -> u8` pass when `marker_frac` is high (>15%).
- **Constructor break-even bar (keep):** Peak buffer strictly `< 2.2 B/B` on `wd-64`, AND total time (constructor + patch) `<= 1.05x M0` on `wd-64` (or `<= 0.85x M0` with constructor `<= 1.15x M0` constructor).
- **Stop rule:** Stop M2a if total time `> 1.15x M0` on `wd-64`, OR constructor alone `> 1.50x u8_direct` while patch time `> M0` patch time.

#### M2b: Direct Byte + Dead-Marker Fast Switch
- **Design:** Same rolling state as M2a plus exact `live_markers: usize` popcount in the 32 KiB rolling window. The moment `live_markers == 0`, switch instantaneously to unmodified `fast.rs` `u8` loop for the remainder of the current block and all subsequent blocks in the chunk.
- **Hypothesis (H-M2b):** Fires on 0% of realistic chunks on `wd-64` (markers never die on Wikidata), so `live_markers` tracking is pure overhead on the target workload. May fire on `source` when chunks are large enough for markers to die out.
- **Break-even bar (keep):** Overhead on `wd-64` `<= 1.03x M2a` constructor time AND speedup on `source` `>= 1.10x M2a`.
- **Stop rule:** Stop M2b if it fires on 0% of `wd-64` chunks AND adds `> 3%` overhead over M2a on `wd-64` (or if M2a is stopped).

#### M2c: Sparse Span Patch Log `(out_off, win_idx, len)`
- **Design:** Same rolling state as M2a, but instead of emitting a 1-bit bitmap + `u16` per marker, coalesce consecutive marker-to-consecutive-window runs into span descriptors `(out_off: u32, win_idx: u16, len: u16)` (8 bytes/span; also report 12-byte unpacked equivalent analytically). Patch in-place via slice copies from `W`.
- **Hypothesis (H-M2c):** Because Wikidata marker runs are heavily fragmented (~2 symbols/run), an 8 B/span descriptor costs `8 / run_len` B/B per marker (~4.0 B per marker vs M2a's ~2.25-2.5 B per marker), losing on both peak memory and constructor cost.
- **Break-even bar (keep):** Peak bytes/output-byte `< M2a` on `wd-64` AND total time `<= M2a` on `wd-64`.
- **Stop rule:** Stop M2c if mean marker run length on `wd-64` `< 4.0` symbols OR bytes/output-byte `> M2a` OR total time `> 1.10x M2a`.

#### M4: Window Monoid Composition (`WindowMap`)
- **Design:** `WindowMap` has 32,768 `u16` slots (`0..256` literal byte, `256..33024` window ref, `65535` bot/absent). Implement:
  1. Serial dense compose `Phi_acc = Phi_k o Phi_acc` (loop over all 32,768 slots).
  2. Sparse active-domain compose (pre-collected list of `(dst_slot, src_ref)` ref positions in `Phi_k` + copy/patch or in-place update over active slots only, priced honestly including extraction cost).
  3. Parallel tree prefix scan (Blelloch exclusive/inclusive scan or associative pairwise reduce+downsweep) across `n in {16, 64, 256, 512}` chunks on 4 threads, pricing total work vs critical-path wall latency.
- **Hypothesis (H-M4):**
  - Serial dense compose is fast (~15-60 us per compose, L2-resident 64 KiB read + 64 KiB write).
  - Sparse active-domain compose beats dense only when active `ref` slot density is low and index construction/scattering does not dominate.
  - Parallel tree prefix scan performs ~2x total compose work and beats serial dense compose on 4 threads only for larger `n` (e.g., `n >= 64`).
- **Break-even bar (keep):**
  - Sparse active-domain compose: `>= 1.15x` faster than serial dense compose including active-index extraction cost.
  - Parallel tree prefix scan: `>= 1.50x` wall-clock speedup over serial dense compose at `n in {64, 256, 512}`.

### 1.3 Protocol ("Records by the book")
- Exact verification BEFORE any timing run:
  - Byte-for-byte match (decoded output + outgoing 32 KiB `WindowMap`) against reference `u8`/`u16` on ALL speculative chunks of `wd-64` and `source` (and edge cases including `dist=1..12` overlap with `len=258`, `dist=32700..32768` with `len=258`, stored/fixed/dynamic blocks, short history `< 32 KiB`, chunks `< 32 KiB`, invalid distance codes, and invalid short-history references via `bot`).
- Timing: same-binary paired, shuffled A/B with 12 rounds (round 0 dropped -> 11 measured rounds). Log-scale geometric mean ratio and 95% Student's t-CI (`df = 10`, `t = 2.228139`).
- Breakdown: constructor time, patch/resolve time, window-handoff time, and total time.
- Cache/instruction counts: 1-pass `valgrind --tool=cachegrind` on `wd-64` and `source`.

---

## 2. Exact Verification Results

All arms (`m0_u16_full`, `u16_ring`, `m2a`, `m2b`, `m2c`) passed 100% exact verification on both
decoded output bytes and outgoing 32 KiB `WindowMap`s against the unmodified `fast.rs` `u8`/`u16`
controls before any timing run:

```
verify corpus wd-64 chunk=1024KiB: 9 speculative chunks OK
verify corpus wd-64 chunk=256KiB: 38 speculative chunks OK
verify corpus wd-64 chunk=64KiB: 154 speculative chunks OK
verify corpus source chunk=64KiB: 4 speculative chunks OK
verify corpus source chunk=32KiB: 5 speculative chunks OK
verify corpus source chunk=16KiB: 5 speculative chunks OK
verify source all blocks: 8 block starts OK
ALL VERIFY PASS: edge_cases=41, fuzz_blocks=294 (short_hist=239), corpus_chunks=215, M4 scans n={16,64,256,512} exact
```

Edge suite coverage (41 cases + 294 fuzz blocks):
- Overlap `dist=1..=12`, `len=258` directly into unknown symbolic window (fixed blocks).
- Ring-wraparound near-32 KiB distances `dist=32700..=32768`, `len=258` into unknown window.
- Chunks `< 32 KiB` (`len = 0, 1, 17, 1000, 32767`).
- Mixed stored (40,000 B, triggering M2b dead-marker switch at exact offset `40000`) + fixed blocks.
- Invalid distance codes `30`/`31` returning `Err` across all decoders (`m2a`, `m2b`, `m2c`, `u16_ring`).
- Short-history invalid distance (`dst=101` at `outpos=100`) rejected via `BOT` in `WindowMap::apply_opt`.
- 200 random `miniz_oxide` streams (levels 0..=10, stored/fixed/dynamic, random/text/run/overlap-heavy): 294 block starts, 239 with history `< 32 KiB`, zero counterexamples.
- M4 monoid laws (`id_comp`, `comp_id`, `comp_assoc`, `sparse_preindexed == dense`, `sparse_bitmap == dense`) and parallel scans (`blelloch_4t == serial_dense`, `chunked_4t == serial_dense`, including `BOT`-padded short-history maps) for `n in {16, 64, 256, 512}`.

*(Verification caught two real bugs during development before timing: (1) `U16RingDecoder::body_ring` initially stored `(e >> 16) as u16` without masking off the `LIT` bit 15, fixed to `((e >> 16) & 0xff) as u16`; (2) `load_corpus` initially attempted to chain chunks without seeding prior history.)*

---

## 3. Corpus Statistics & Peak Bytes per Output Byte

Raw data: `data/stats.csv`.

| corpus | chunk (KiB) | chunks | raw bytes | marker frac | mean run len | M0 B/B | M2a B/B (chunk / +68K state) | M2c B/B (8B / 12B span) | M2b switch (% chunks / % bytes) | tail active dom % | tail distinct refs |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 1024 | 9 | 59,274,221 | 31.39% | 2.995 | 3.000 | **1.753** / 1.763 | 1.839 / 2.258 | 0 / 0.00% | 19.77% | **14.8** |
| `wd-64` | 256 | 38 | 65,210,868 | 44.23% | 3.977 | 3.000 | 2.010 / 2.050 | **1.890** / 2.335 | 0 / 0.00% | 33.00% | 70.1 |
| `wd-64` | 64 | 154 | 66,543,556 | 60.17% | 6.033 | 3.000 | 2.328 / 2.490 | **1.798** / 2.197 | 0 / 0.00% | 47.84% | 247.4 |
| `source` | 64 | 4 | 1,028,522 | 41.23% | 2.257 | 3.000 | **1.950** / 2.220 | 2.461 / 3.192 | 0 / 0.00% | 24.69% | 404.8 |
| `source` | 32 | 5 | 1,240,133 | 44.03% | 2.275 | 3.000 | **2.006** / 2.286 | 2.548 / 3.322 | 0 / 0.00% | 29.61% | 452.0 |
| `source` | 16 | 5 | 1,240,133 | 44.03% | 2.275 | 3.000 | **2.006** / 2.286 | 2.548 / 3.322 | 0 / 0.00% | 29.61% | 452.0 |

Additional `source` block-start check (`source_from_blocks`): across all 7 eligible block starts (`outpos >= 32 KiB`, run to EOF, 5,569,809 total output bytes), **0/7 died (0.00%)** because `source.tar.gz` is 1.42 MiB uncompressed total (earlier journal median death was 1.6 MiB).

**Notable observation:** At 1 MiB chunks on `wd-64`, `19.77%` (~6,478) of the tail 32 KiB `WindowMap` slots are markers, yet they reference only **14.8 distinct incoming window bytes** on average (0.045% of 32,768). On `wd-64` 1 MiB, M2a cuts peak chunk buffer by **41.6%** (1.753 vs 3.000 B/B); on `wd-64` 1 MiB, M2c 8B spans (1.839 B/B) and 12B spans (2.258 B/B) both lose to M2a because mean run length is 2.995 (`< 4.0`). At smaller chunks (256 KiB / 64 KiB), un-broken initial window runs raise mean run length to 3.98 / 6.03 so 8B spans dip below M2a (12B spans still lose).

---

## 4. Paired, Shuffled Same-Binary A/B Results (M2 vs M0 and `u8_direct`)

12 rounds, round 0 dropped (11 measured rounds). Log-scale geometric mean ratios and 95% Student's
t-CIs (`df = 10`, `t = 2.228139`). Raw data: `data/bench_raw.csv`; summary: `data/bench_summary.txt`.

### `wd-64` chunk = 1024 KiB (9 speculative chunks, 59,274,221 B)

| arm | construct (ms) | win (ms) | patch (ms) | total (ms) | GB/s | total vs M0 [95% CI] | construct vs `u8_direct` | patch vs M0 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `u8_direct` | 59.506 | 0.000 | 0.000 | 59.506 | 0.996 | 0.409 [0.384, 0.435] | 1.000 | n/a |
| `m0_u16_full` | 68.822 | 0.070 | 76.547 | 145.463 | 0.407 | 1.000 | 1.157 [1.087, 1.231] | 1.000 |
| `u16_ring` | 77.024 | 0.000 | 0.000 | 77.024 | 0.770 | **0.530 [0.470, 0.596]** | 1.294 [1.091, 1.535] | n/a |
| `m2a` | 206.883 | 0.448 | 30.870 | 238.226 | 0.249 | **1.638 [1.463, 1.833]** | **3.477 [2.964, 4.078]** | **0.403 [0.364, 0.447]** |
| `m2b` | 235.665 | 0.567 | 33.308 | 269.682 | 0.220 | 1.854 [1.721, 1.998] | 3.960 [3.545, 4.425] | 0.435 [0.405, 0.467] |
| `m2c` | 208.583 | 0.488 | 33.644 | 242.768 | 0.244 | 1.669 [1.567, 1.777] | 3.505 [3.155, 3.895] | 0.440 [0.423, 0.457] |

Paired vs `m2a` (`wd-64` 1024 KiB):
- `m2b / m2a`: construct = `1.139 [0.982, 1.322]`, total = `1.132 [0.976, 1.313]` (+13.9% overhead for zero switches).
- `m2c / m2a`: construct = `1.008 [0.936, 1.085]`, total = `1.019 [0.945, 1.099]`.

### `wd-64` chunk = 256 KiB (38 speculative chunks, 65,210,868 B)

| arm | construct (ms) | win (ms) | patch (ms) | total (ms) | GB/s | total vs M0 [95% CI] | construct vs `u8_direct` | patch vs M0 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `u8_direct` | 71.530 | 0.000 | 0.000 | 71.530 | 0.912 | 0.399 [0.366, 0.436] | 1.000 | n/a |
| `m0_u16_full` | 76.566 | 0.165 | 101.104 | 179.075 | 0.364 | 1.000 | 1.070 [0.947, 1.210] | 1.000 |
| `u16_ring` | 84.444 | 0.000 | 0.000 | 84.444 | 0.772 | 0.472 [0.418, 0.532] | 1.181 [0.998, 1.396] | n/a |
| `m2a` | 257.463 | 1.985 | 44.386 | 304.063 | 0.214 | 1.698 [1.468, 1.964] | 3.599 [3.171, 4.085] | 0.439 [0.368, 0.523] |
| `m2b` | 270.888 | 2.075 | 40.975 | 314.130 | 0.208 | 1.754 [1.611, 1.910] | 3.787 [3.446, 4.161] | 0.405 [0.346, 0.474] |
| `m2c` | 271.001 | 2.516 | 35.642 | 309.331 | 0.211 | 1.727 [1.584, 1.884] | 3.789 [3.435, 4.179] | 0.353 [0.306, 0.407] |

### `source` chunk = 64 KiB (4 speculative chunks, 1,028,522 B)

| arm | construct (ms) | win (ms) | patch (ms) | total (ms) | GB/s | total vs M0 [95% CI] | construct vs `u8_direct` | patch vs M0 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `u8_direct` | 1.261 | 0.000 | 0.000 | 1.261 | 0.816 | 0.357 [0.315, 0.405] | 1.000 | n/a |
| `m0_u16_full` | 1.439 | 0.008 | 2.078 | 3.532 | 0.291 | 1.000 | 1.141 [0.978, 1.332] | 1.000 |
| `u16_ring` | 2.288 | 0.000 | 0.000 | 2.288 | 0.450 | 0.648 [0.568, 0.738] | 1.814 [1.675, 1.965] | n/a |
| `m2a` | 4.403 | 0.337 | 0.443 | 5.185 | 0.198 | 1.468 [1.320, 1.633] | 3.492 [3.359, 3.631] | 0.213 [0.195, 0.233] |
| `m2b` | 4.613 | 0.353 | 0.507 | 5.479 | 0.188 | 1.551 [1.394, 1.726] | 3.659 [3.469, 3.859] | 0.244 [0.211, 0.282] |
| `m2c` | 5.234 | 0.386 | 1.158 | 6.783 | 0.152 | 1.920 [1.771, 2.083] | 4.151 [3.823, 4.507] | 0.557 [0.521, 0.596] |

Paired vs `m2a` (`source` 64 KiB):
- `m2b / m2a`: construct = `1.048 [1.002, 1.095]`, total = `1.057 [1.011, 1.105]`.
- `m2c / m2a`: construct = `1.189 [1.114, 1.269]`, total = `1.308 [1.238, 1.383]`.

**Key contrast:** M2a's **patcher alone** is **2.48x faster** than M0's patcher on `wd-64` 1024 KiB (30.9 vs 76.5 ms) and **4.69x faster** on `source` 64 KiB (0.44 vs 2.08 ms). However, M2a's **constructor alone** (206.9 ms) is **1.42x M0's ENTIRE total time** (145.5 ms) and **3.48x `u8_direct`**. Meanwhile, `u16_ring` + `u8_direct` (F1 re-decode) totals `77.0 + 59.5 = 136.5 ms`, already beating M0 (`145.5 ms`) even single-threaded on this VM while carrying ~1.6 B/B DRAM traffic instead of ~5 B/B.

---

## 5. Valgrind Cachegrind & Branch-Sim Attribution

1-pass runs on `wd-64` (1024 KiB) and `source` (64 KiB). Raw outputs: `data/cachegrind_summary.txt`,
`data/cachegrind_cache_summary.txt`, `data/cg_annotate_top.txt`. (Note: process totals include
identical `load_corpus` setup across all arms; `cg_annotate` isolates the hot loops below.)

### `wd-64` (1024 KiB) — Process Totals

| arm | Ir | D refs | D1 misses | LLd misses | Branches | Mispredicts (rate) |
|---|---:|---:|---:|---:|---:|---:|
| `u8_direct` | 1,296,990,732 | 344,926,602 | 5,074,043 | 2,510,266 | 333,956,723 | 10,552,835 (3.2%) |
| `m0_u16_full` | 1,891,296,411 | 501,079,928 | 9,320,985 | **3,058,404** | 490,984,810 | 21,593,660 (4.4%) |
| `u16_ring` | 1,365,751,061 | 339,626,432 | 5,894,359 | **2,277,753** | 323,673,756 | 14,088,605 (4.4%) |
| `m2a` | 3,259,344,089 | 1,040,608,578 | 10,425,301 | **2,516,481** | 623,296,645 | 23,097,588 (3.7%) |
| `m2b` | 3,444,730,872 | 1,397,610,880 | 10,424,687 | 2,516,477 | 628,994,827 | 23,157,699 (3.7%) |
| `m2c` | 3,369,517,440 | 1,068,011,723 | 10,431,763 | 2,521,332 | 615,594,313 | 27,797,404 (4.5%) |

### `source` (64 KiB) — Process Totals

| arm | Ir | D refs | D1 misses | LLd misses | Branches | Mispredicts (rate) |
|---|---:|---:|---:|---:|---:|---:|
| `u8_direct` | 97,108,683 | 19,586,446 | 197,056 | 118,152 | 21,278,306 | 1,063,943 (5.0%) |
| `m0_u16_full` | 109,269,869 | 24,124,244 | 318,231 | 168,240 | 25,695,718 | 1,248,480 (4.9%) |
| `u16_ring` | 98,532,083 | 18,227,272 | 199,846 | **84,378** | 19,734,481 | 1,213,861 (6.2%) |
| `m2a` | 133,500,557 | 33,297,979 | 337,717 | 117,188 | 26,809,059 | 1,342,791 (5.0%) |
| `m2b` | 137,642,552 | 39,317,493 | 337,850 | 117,188 | 27,002,997 | 1,343,447 (5.0%) |
| `m2c` | 137,021,808 | 33,600,160 | 342,015 | 117,333 | 26,560,451 | 1,500,542 (5.6%) |

### Function-Level Attribution (`wd-64` 1024 KiB, `cg_annotate`)

- **`m0_u16_full` `resolve_m0` (inlined in `main`):** **408.0M Ir**, 77.9M cond branches, **9.96M mispredicts (46.1% of all mispredicts in the program)**. The conditional `if v < 256` inside `resolve_m0` is why M0's patch pass took 76.5 ms (52.6% of M0's total time) despite being a linear scan.
- **`m2a` `patch_m2a` (inlined in `main`):** **294.4M Ir**, 75.9M cond branches, only **0.98M mispredicts** (~10x fewer mispredicts than `resolve_m0`), explaining its 2.48x faster patch time.
- **`m2a` `body_sparse`:** **~1.79B Ir** (vs `u16_ring`'s `body_ring` **~438M Ir** and M0's `body::<u16>` **~419M Ir**), **+13.3M mispredicts** (vs 4.1M in `body::<u16>`), and **+696M D refs (3.02x `u8_direct`)**. Maintaining the rolling bitset, `win_idx` ring, `out_bm`, and `marker_idx` on every byte of marker-bearing matches (31.4% of output) destroys constructor throughput even though `m2a` **eliminates M0's +548K LLd misses** (2.516M vs 3.058M, matching `u8_direct`'s 2.510M).
- **`m2b` overhead:** +185M Ir and +357M D refs over `m2a` purely from `live_markers` RMW bookkeeping.
- **`m2c` overhead:** +6.21M indirect branches (6.56M vs 0.35M) and +4.70M mispredicts from variable-length `copy_from_slice` calls inside `patch_m2c`.

---

## 6. M4: Window Monoid Composition & Parallel Prefix Scan

Real `WindowMap`s extracted from 512 blocks of `wd-64.json.gz` (`mean_active = 21,662.8` = `66.11%`
of slots; `mean_distinct = 1,022.6` = `3.12%` of slots). 12 rounds, round 0 dropped (11 measured).

### 6.1 Single Compose (511 composes/round)

| op | us / compose | ratio vs dense [95% CI] |
|---|---:|---:|
| `dense` | 41.61 | 1.000 |
| `sparse_preindexed` | 34.22 | 0.822 [0.776, 0.872] |
| `sparse_extract` (honest extraction cost) | 62.79 | **1.509 [1.436, 1.586]** |
| `sparse_bitmap` (pre-extracted 4 KiB bitmap) | **28.89** | **0.694 [0.667, 0.722]** |

Scanning 32,768 `u16` slots to build `SparseIndex` costs ~28.6 us/map — 69% of an entire dense
compose — so sparse active-domain compose **only beats dense if the active bitmap/index is already
produced for free during Pass 1** (and even then, `sparse_bitmap` wins cleanly by 1.44x while
`sparse_preindexed` wins by 1.22x).

### 6.2 Prefix Scan (`n in {16, 64, 256, 512}`, 4 threads for parallel arms)

| `n` | algorithm | ms | us/n | composes | barriers | ratio vs `serial_dense` [95% CI] | speedup |
|---:|---|---:|---:|---:|---:|---:|---:|
| 16 | `serial_dense` | 0.678 | 42.35 | 15 | 0 | 1.000 | 1.00x |
| 16 | `serial_sparse_preindexed` | 0.480 | 29.99 | 15 | 0 | 0.708 [0.560, 0.896] | 1.41x |
| 16 | `serial_sparse_extract` | 1.060 | 66.25 | 15 | 0 | 1.564 [1.265, 1.935] | 0.64x |
| 16 | `blelloch_4t` | 1.492 | 93.27 | 30 | 8 | 2.202 [1.800, 2.695] | 0.45x |
| 16 | `chunked_4t` | 1.229 | 76.79 | 28 | 2 | 1.813 [1.477, 2.225] | 0.55x |
| 64 | `serial_dense` | 2.572 | 40.19 | 63 | 0 | 1.000 | 1.00x |
| 64 | `serial_sparse_preindexed` | 2.340 | 36.57 | 63 | 0 | 0.910 [0.821, 1.009] | 1.10x |
| 64 | `serial_sparse_extract` | 5.073 | 79.26 | 63 | 0 | 1.972 [1.638, 2.375] | 0.51x |
| 64 | `blelloch_4t` | 4.390 | 68.59 | 126 | 12 | 1.707 [1.409, 2.068] | 0.59x |
| 64 | `chunked_4t` | 3.352 | 52.37 | 124 | 2 | 1.303 [1.177, 1.443] | 0.77x |
| 256 | `serial_dense` | 10.988 | 42.92 | 255 | 0 | 1.000 | 1.00x |
| 256 | `serial_sparse_preindexed` | 9.924 | 38.77 | 255 | 0 | 0.903 [0.879, 0.928] | 1.11x |
| 256 | `serial_sparse_extract` | 17.568 | 68.63 | 255 | 0 | 1.599 [1.553, 1.646] | 0.63x |
| 256 | `blelloch_4t` | 17.240 | 67.34 | 510 | 16 | 1.569 [1.453, 1.695] | 0.64x |
| 256 | `chunked_4t` | 13.303 | 51.97 | 508 | 2 | 1.211 [1.090, 1.344] | 0.83x |
| 512 | `serial_dense` | 24.363 | 47.58 | 511 | 0 | 1.000 | 1.00x |
| 512 | `serial_sparse_preindexed` | 20.379 | 39.80 | 511 | 0 | 0.836 [0.776, 0.902] | 1.20x |
| 512 | `serial_sparse_extract` | 40.578 | 79.25 | 511 | 0 | 1.666 [1.503, 1.846] | 0.60x |
| 512 | `blelloch_4t` | 36.495 | 71.28 | 1022 | 18 | 1.498 [1.409, 1.592] | 0.67x |
| 512 | `chunked_4t` | 29.496 | 57.61 | 1020 | 2 | 1.211 [1.128, 1.300] | 0.83x |

At `n = 512`, `blelloch_4t` (2x work, 18 barriers) is **1.50x slower** than `serial_dense`, and
even `chunked_4t` (2x work, only 2 barriers) is **1.21x slower** — 4 threads performing 2x random
64 KiB gathers (`1020 * 192 KiB = 192 MiB`) contend on cache/memory bandwidth on this 4-vCPU VM.
Crucially, for real 1 MiB chunks on `wd-64`, `n = 9` composes costs **0.37 ms total** vs 145 ms M0
decode (**0.25%** of runtime), so parallelizing the scan is **not on the critical path** anyway.

---

## 7. Honest Verdicts & Postmortem

| mechanism | verdict | reason against pre-registered bar |
|---|---|---|
| **M2a** (direct byte + 1-bit bitmap + index stream) | **STOP** | Hits memory bar (`1.753 B/B < 2.2 B/B`, -41.6% vs M0; LLd misses back down to `u8_direct`) AND patch is **2.48x faster** than M0, **but** constructor is **3.48x `u8_direct`** / **3.01x M0 construct**, making total **1.638x M0** on `wd-64` 1024 KiB (`> 1.15x` stop rule). |
| **M2b** (dead-marker fast switch) | **STOP** | Fired on **0.00%** of chunks and **0.00%** of bytes across `wd-64` (1024/256/64 KiB) and `source` (64/32/16 KiB and all 7 eligible blocks to EOF). Adds **+13.9%** constructor overhead on `wd-64` 1024 KiB (`> 3%` stop rule) and **+4.8%** on `source` 64 KiB. |
| **M2c** (sparse span patch log) | **STOP** | Mean run length on `wd-64` 1024 KiB is **2.995** (`< 4.0` stop rule); 8B spans cost `1.839 B/B` (`> M2a`'s `1.753`) and 12B spans cost `2.258 B/B`. On `source` 64 KiB, `1.308x M2a` total (`> 1.10x` stop rule) with +6.21M indirect branches from `copy_from_slice`. |
| **M4 sparse (with extract)** | **STOP** | `1.509x` slower than dense (`62.79` vs `41.61 us/compose`). |
| **M4 sparse (pre-indexed bitmap)** | **CONDITIONAL / DEFER** | `0.694x` dense (`28.89 us/compose`, **1.44x faster**), beating the `1.15x` bar *only if* a 4 KiB active bitmap is emitted for free during Pass 1; low priority because serial dense compose is only 0.25% of decode at 1 MiB chunks. |
| **M4 parallel scan (`blelloch_4t` / `chunked_4t`)** | **STOP** | **0.45–0.83x** speedup across all `n in {16, 64, 256, 512}` (fails `>= 1.50x` bar on all sizes). Revisit only for huge chunk counts (`n >> 512`) on high-bandwidth hardware with persistent worker pools. |

### Postmortem: Two High-Value Findings for Other Lines

1. **F1/F2 (`u16_ring` + `u8_direct`) looks far cleaner than M2:** On `wd-64` 1024 KiB, `u16_ring`
   takes **77.0 ms** (`1.294x u8_direct`, only +69M total Ir and **-233K LLd misses vs `u8_direct`**).
   Even single-threaded on this VM, `u16_ring + u8_direct` (`136.5 ms`) beats M0 (`145.5 ms`) and
   crushes M2a (`238.2 ms`), without M2's per-byte bitset/ring maintenance!
2. **M0's hidden 9.96M branch-mispredict tax in `resolve_m0`:** `if v < 256 { v as u8 } else { win[v - 256] }`
   generated **9.96M mispredicts** (46.1% of M0's entire mispredict count!) and cost **76.5 ms**
   (52.6% of M0 total time). Making `resolve_m0` genuinely branchless (if M0 is kept as fallback)
   is an immediate low-risk diagnostic lead — though it does not fix M0's 3.000 B/B buffer / DRAM wall.
3. **Why M2's constructor lost — and what would be needed to rescue it:** Maintaining a rolling
   4 KiB marker bitset *plus* a 64 KiB `win_idx` ring *plus* emitting `out_bm` and `marker_idx`
   per byte of fragmented marker matches (31.4% of output, mean run 3.0 B) triples D refs and
   quadruples instruction count in `body_sparse`. Any future direct-byte attempt would need
   **bulk/word-level marker propagation** (or SIMD/token-level representation, e.g., M3) so the
   constructor pays per *match*, not per *marker byte*.

---

## 8. Reproduction & Raw Data Index

```bash
CARGO_TARGET_DIR=/home/antigravity/wt/w1-sparse-direct/target \
  cargo build --release --manifest-path research/probes/sparse_direct/Cargo.toml
/home/antigravity/wt/w1-sparse-direct/target/release/sparse_direct verify \
  /home/antigravity/upigz-corpora/wd-64.json.gz /home/antigravity/upigz-corpora/source.tar.gz
/home/antigravity/wt/w1-sparse-direct/target/release/sparse_direct stats \
  /home/antigravity/upigz-corpora/wd-64.json.gz /home/antigravity/upigz-corpora/source.tar.gz
/home/antigravity/wt/w1-sparse-direct/target/release/sparse_direct bench \
  /home/antigravity/upigz-corpora/wd-64.json.gz /home/antigravity/upigz-corpora/source.tar.gz 12
python3 research/probes/sparse_direct/analyze.py research/probes/sparse_direct/data/bench_raw.csv
```

Files under `research/probes/sparse_direct/data/`:
- `stats.csv`: exact marker fractions, run lengths, peak B/B, M2b fire rates, tail active-domain & distinct-ref stats.
- `bench_raw.csv` & `bench_stderr.txt`: raw 12-round paired shuffled timings (M2 breakout + M4 single compose + M4 prefix scans).
- `bench_summary.txt`: output of `analyze.py` (11 rounds, log-scale geometric means + 95% t-CIs).
- `cachegrind_summary.txt`: 1-pass `valgrind --tool=cachegrind --branch-sim=yes` counts (`wd-64` & `source`).
- `cachegrind_cache_summary.txt`: 1-pass `valgrind --tool=cachegrind --cache-sim=yes` counts (`wd-64` & `source`).
- `cg_annotate_top.txt`: top function attribution on `wd-64` 1024 KiB (`cg_annotate`).
