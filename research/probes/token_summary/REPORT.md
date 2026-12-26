# M3: Token-Level Summary (Huffman-Once + Split-Lane Tokens + Direct `u8` LZ77 Replay)

> Status: **PRE-REGISTRATION** (frozen before any probe benchmark data is collected).
> Host caveat: research host is a shared 4-vCPU cloud VM (Intel Xeon Platinum 8581C, Sapphire Rapids-class, 2.1 GHz, no hardware PMU). All wall-clock timings and ratios are **indicative only**; any adoption or ranking decision requires a registered recipe on the i9-10900K.

## Question

Does decoding DEFLATE Huffman codes **once** into a compact split-lane token stream (`lits: Vec<u8>` + `cmds: Vec<u32>`) — never materialising 16-bit symbols for every output byte — pay for itself compared to:
- **M0 (`u16_full_resolve`)**: current `src/par.rs` design (pass 1 emits `u16` symbols for the whole chunk, ~2.0 B/B stored, pass 2 resolves to `u8`, ~5 B/B estimated DRAM traffic across write+read+write);
- **M1 (`u16_ring_plus_u8`)**: the re-decode bet (pass 1 writes only into a cache-resident 64 KiB `u16` ring to produce final 32 KiB `Φ_k`, pass 2 re-decodes DEFLATE to `u8` from the known window, ~1.6 B/B estimated DRAM traffic);
- **`u8_direct`**: single-pass `src/fast.rs` safe `u8` decode (lower bound for single-stream inflate compute with a known window).

## Design Under Test

1. **Split-lane token representation** (covering stored, fixed, and dynamic blocks):
   - `lits: Vec<u8>`: raw literal bytes (including stored-block payloads).
   - `cmds: Vec<u32>`:
     - `cmd >> 23 < 511`: emit `lit_run = cmd >> 23` literals from `lits`, then match `len = ((cmd >> 15) & 0xFF) + 3` at distance `dist = (cmd & 0x7FFF) + 1`.
     - `cmd >> 23 == 511`: emit `lit_run = cmd & 0x7FFFFF` literals from `lits` (no match; handles stored blocks, long literal runs, and chunk tails).
2. **M3a (Fused Pass-1)**:
   - Huffman decode emits `(lits, cmds)` AND simultaneously maintains a 64 KiB `u16` ring (`32,768` entries) to produce the chunk's final 32 KiB summary `Φ_k` in one pass.
   - Replay reads `(lits, cmds)` + known window `W` and writes final `u8` bytes directly (handling overlapping copies `dist = 1..12` identically to `resolveLZ77`).
3. **M3b (Tokens-Only + Backward/Demand `Φ_k`)**:
   - Huffman decode emits `(lits, cmds)` only (zero `u16` ring work during Huffman decode).
   - Demand-driven backward trace over `cmds` resolves `Φ_k` using an L1-resident occupancy bitset (`[u64; 1024]`, 8 KiB) + 64K-entry O(1)-splice linked-list ring (`head`/`tail` + `next`), stopping early if all 32,768 slots resolve before offset 0.
   - Replay is identical to M3a.
4. **Optional fused CRC-32**: compare `replay` without CRC, `replay` with trailing `crc32fast::Hasher::update(&out)`, and `replay` with stripe-fused CRC-32 (64 KiB L1-hot stripes) to test whether fusing CRC removes a DRAM read pass.

## Pre-Registered Hypotheses

- **H1 (Token footprint)**: Split-lane token bytes per output byte (`(lits.len() + 4 * cmds.len()) / out_len`) will be substantially below M0's `2.0 B/B` — specifically **≤ 1.0 B/B** on `wd-64`, `source`, and `binary` (implying token write + read + final `u8` write ≈ `2 * tok_B_per_B + 1.0 ≤ 3.0 B/B`, strictly below M0's ~5 B/B).
- **H2 (M3 vs M1 compute break-even)**: For M3 to beat M1 in total single-chunk work, we need:
  `cost(huff->tokens + Φ_k + replay) < cost(u16_ring_p1 + u8_p2)`.
  Wait: even if M3 ties or slightly loses single-thread compute to M1, we expect its token replay (no Huffman bit-buffer/table decode) to be meaningfully faster than `u8_direct` (hypothesis: **replay ≤ 0.60 × `u8_direct`**).
- **H3 (M3a vs M3b constructor split)**:
  - On **Wikidata (`wd-64`)** where markers persist across the entire chunk, M3b's demand-driven backward trace will have to scan most or all of `cmds` and touch many live slots, so **M3a** (fused ring) will likely beat **M3b** in constructor + `Φ_k` time.
  - On **`source` / `binary`** where matches are shorter/denser or markers may die earlier, M3b may avoid ring work during Huffman decode, potentially beating M3a if early-exit triggers or if ring maintenance dominates pass 1.
- **H4 (Total M3 vs M0)**: Because M3 writes/reads compact tokens instead of 2 B/B `u16` symbols and never writes 16-bit symbols to DRAM, total M3a/M3b time will be **faster than M0 (`u16_full_resolve`)** in same-binary paired A/B, and cachegrind `D1`/`LL` read+write counts will be strictly below M0.

## Pre-Registered Break-Even Bars & Stop Rules

1. **Correctness gate (hard)**: 100% byte-exact output AND 100% slot-exact `Φ_k` against reference `u8`/`u16` decoding on ALL chunks of `wd-64` and `source` (and `binary`), plus edge suite (`dist=1..12` with `len=258`, stored/fixed/dynamic transitions, chunks `< 32 KiB`, short history `< 32 KiB`, invalid distances). Any failure invalidates timing.
2. **Memory traffic bar (vs M0)**: Total theoretical token traffic (`comp_in + 2 * tok_bytes + 1.0` B/B, where `comp_in` is compressed bytes per output byte) must be **< 5.0 B/B** (M0's ~5 B/B).
3. **Advance bar (M3 vs M1 & M0)**:
   - **ADVANCE** a variant (M3a or M3b) to Wave 2 / i9 candidate ONLY if:
     (a) its geometric-mean total time ratio vs M0 (`u16_full_resolve`) has 95% t-CI upper bound **< 1.00**, AND
     (b) its geometric-mean total time ratio vs M1 (`u16_ring_plus_u8`) has 95% t-CI **≤ 1.05** (beats or is within noise of M1 compute, while avoiding a second Huffman decode), AND
     (c) token footprint is **< 1.5 B/B** on `wd-64`.
   - **STOP / CLOSE** the construction if:
     - M3a and M3b are both **> 1.15×** M1 (`u16_ring_plus_u8`) in compute time on `wd-64` (meaning the constructor + `Φ_k` + replay does not pay for itself even before i9 DRAM contention), OR
     - Token footprint exceeds **1.5 B/B** on `wd-64` (eliminating the DRAM advantage over M0).
   - **HOLD (memory-bound follow-up)**: If M3 is between **1.05× and 1.15×** M1 on this 4-vCPU VM while beating M0 by > 10% and keeping token traffic ≤ 3.0 B/B, mark **inconclusive pending i9 thread sweep**.

## Experimental Protocol

- **Same-binary, paired, shuffled A/B**: 12 rounds (round 0 warmup dropped, 11 measured rounds), deterministic xorshift shuffle per round, log-scale geometric mean and 95% two-sided t-interval (`df = 10`, `t = 2.228`).
- **Fresh output buffers**: allocated before or outside timing where comparing compute, and dropped **outside** the timer so allocation/deallocation jitter does not contaminate arm ratios. (Both `tok` and `out` buffers are dropped outside the timer.)
- **Stage breakdown**: separate timed stages for constructor (`huff->tokens`), `Φ_k` (`demand_phi` for M3b; fused into constructor for M3a), replay (`tokens->u8`), and optional CRC-32; plus total end-to-end chunk time (with window hand-off resolved strictly between chunks).
- **Corpora**: `wd-64.json.gz` (chunk size 1 MiB compressed, plus check smaller chunk size if needed), `source.tar.gz` (chunk size 128 KiB compressed so multiple chunks have unknown windows), and `binary.tar.gz` (chunk size 256 KiB compressed).
- **Cachegrind**: 1-pass `valgrind --tool=cachegrind` instruction/D1/LL counts on `wd-64` and `source` (per arm, same binary).

## Results

> **Status: COMPLETE** (`safe` Rust default, zero `unsafe` in `tokens.rs` and copied `src/fast.rs`).
> **Host caveat:** All wall-clock timings and ratios are from a shared 4-vCPU cloud VM (Intel Xeon Platinum 8581C, 2.1 GHz, no hardware PMU) and are **indicative only**. Any adoption or ranking decision requires a registered recipe on the i9-10900K.
> **Note on "Records by the book":** Pre-registration above was written and frozen before running any benchmark. During v1 analysis we caught two critical facts: (1) our first `bench` harness allocated fresh zeroed buffers per round, triggering Linux COW zero-page faults *inside* the timer (`u8_direct` fell from ~1.03 GB/s to 0.502 GB/s), so we added `bench_warm` (pre-faulted recycled buffers matching `src/par.rs::stream`) and kept both raw datasets; (2) our v1 `replay_u8` used scalar 8-byte copies and `copy_from_slice` per match (0.856 GB/s), and our v1 `Ring64k` did modulo wrap checks without unrolling (0.603 GB/s). In v2 (`bench_v2`) we upgraded **both** M3 (`replay_u8_fast`, safe unrolled 5×8-byte word copy + inline 8-byte literal store) and **M1** (`RingLinear`, 320 KiB L2-resident rewind ring with unrolled 5×4 `u16` word copy) so the final M3a-lin / M3b vs M1 comparison is strictly apples-to-apples.

### 1. Exact Verification (100% Pass — `data/verify.txt`)

- **Edge suite (`edges`)**: 7/7 categories pass across `u8_direct`, `M0`, `M1 (Ring64k)`, `M1 (RingLinear)`, `M3a (Ring64k)`, `M3a (RingLinear)`, `M3b`, `replay_u8`, `replay_u8_fast`, `replay_u8_crc_trail`, `replay_u8_crc_stripe`, and `replay_u8_fast_crc_stripe`:
  - Overlapping matches `dist = 1..12`, `len = 258` (including crossing the 32 KiB ring wraparound boundary);
  - High distances `dist = 32764..=32768` across ring wraparound;
  - Stored / fixed block transitions, literal runs `510 / 511 / 512`, stored payloads of `65535` and `33000` bytes;
  - Chunks `< 32 KiB` (`0, 1, 17, 32767, 32768, 32769` bytes);
  - Short history `< 32 KiB` (`0, 5, 1000` bytes);
  - Overlapping marker propagation at chunk start (`dist = 7`, `len = 258`);
  - Invalid distance rejection (`dist = 0`, `dist = 32769` at offset 0, `dist = 32768` with 0 history).
- **Corpora (all `k >= 1` chunks, byte-exact output AND slot-exact 32,768-entry `Φ_k`, 0 finder misses):**
  - `wd-64` @ `1024 KiB` (9 chunks, `59,274,221 B`): PASS
  - `wd-64` @ `256 KiB` (38 chunks, `65,210,868 B`): PASS
  - `source` @ `64 KiB` (4 chunks, `1,028,522 B`): PASS (also checked @ `128 KiB`: 2 chunks, PASS)
  - `binary` @ `256 KiB` (18 chunks, `16,625,115 B`): PASS

### 2. Token Footprint & Theoretical DRAM Traffic (`data/verify.txt`)

| Corpus (chunk size) | `k>=1` chunks | Output bytes | `comp` B/B | `lits` B/B | `cmds` B/B | **`tok` B/B** | **Est. DRAM B/B** (`comp + 2*tok + 1`) | Avg match len | `lit_only` / total `cmds` | `Φ_k` marker frac | M3b `cmds` visited | M3b early exits |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` (1024 KiB) | 9 | 59,274,221 | 0.1535 | 0.0841 | 0.1506 | **0.2347** | **1.6229** | 24.33 | 6 / 2,231,882 | 0.1977 | 99.84% | 8/9 |
| `wd-64` (256 KiB) | 38 | 65,210,868 | 0.1516 | 0.0836 | 0.1482 | **0.2318** | **1.6152** | 24.73 | 28 / 2,416,365 | 0.3300 | 99.82% | 36/38 |
| `source` (64 KiB) | 4 | 1,028,522 | 0.2614 | 0.0569 | 0.3600 | **0.4169** | **2.0953** | 10.48 | 1 / 92,569 | 0.2469 | 99.89% | 4/4 |
| `binary` (256 KiB) | 18 | 16,625,115 | 0.2773 | 0.1399 | 0.2710 | **0.4108** | **2.0990** | 12.70 | 259 / 1,126,301 | 0.0075 | 43.52% | 18/18 |

Key takeaways:
- **8.5× smaller intermediate than M0** on `wd-64` (`0.2347 B/B` vs `2.00 B/B`), cutting estimated DRAM traffic from ~5.0 B/B down to **`1.6229 B/B`** (matching M1's ~1.6 B/B **without** a second Huffman decode).
- The 9-bit `lit_run` field (`0..=510`) fits **99.9997%** of matches on `wd-64` in a single `u32` (only 6 continuation sentinels in 2.23M commands).

### 3. Final V2 Warm-Buffer Paired A/B (`data/bench_v2_*`, round 0 dropped, 11 rounds, `df=10`, `t=2.228`)

Same binary, shuffled arm order per round, pre-faulted recycled buffers (simulating `src/par.rs::stream`), fair `RingLinear` M1 baseline (`320 KiB` L2-resident rewind ring with unrolled 5×4 `u16` word copy), safe-Rust `replay_u8_fast` (`2.18–2.67 GB/s`).

#### End-to-End Chunk Throughput (ms / GB/s)

| Arm | `wd-64` (1024 KiB, 59.3 MB) | `source` (64 KiB, 1.03 MB) | `binary` (256 KiB, 16.6 MB) |
|---|---:|---:|---:|
| `u8_direct` (lower bound) | 54.535 ms (`1.087 GB/s`) | 1.247 ms (`0.825 GB/s`) | 21.525 ms (`0.772 GB/s`) |
| `m0_u16_full` (M0) | 130.490 ms (`0.454 GB/s`) | 3.451 ms (`0.298 GB/s`) | 36.288 ms (`0.458 GB/s`) |
| `m1_ring64k_u8` (M1 64 KiB mod ring) | 153.667 ms (`0.386 GB/s`) | 4.382 ms (`0.235 GB/s`) | 58.580 ms (`0.284 GB/s`) |
| `m1_linring_u8` (M1 fair rewind ring) | 120.697 ms (`0.491 GB/s`) | 3.157 ms (`0.326 GB/s`) | 45.850 ms (`0.363 GB/s`) |
| `m3a_fast_total` (M3a 64 KiB mod ring) | 129.623 ms (`0.457 GB/s`) | 4.447 ms (`0.231 GB/s`) | 46.689 ms (`0.356 GB/s`) |
| **`m3a_lin_fast_total` (M3a rewind ring)** | **94.180 ms (`0.629 GB/s`)** | **2.354 ms (`0.437 GB/s`)** | **34.302 ms (`0.485 GB/s`)** |
| **`m3a_lin_fast_crc_s` (M3a + stripe CRC)** | **97.083 ms (`0.611 GB/s`)** | **2.401 ms (`0.428 GB/s`)** | **34.931 ms (`0.476 GB/s`)** |
| `m3b_fast_total` (M3b demand `Φ_k`) | 98.940 ms (`0.599 GB/s`) | 5.040 ms (`0.204 GB/s`) | 38.586 ms (`0.431 GB/s`) |
| `m3b_fast_crc_s` (M3b + stripe CRC) | 100.665 ms (`0.589 GB/s`) | 5.209 ms (`0.197 GB/s`) | 38.911 ms (`0.427 GB/s`) |
| `m0_crc_t` (M0 + trailing CRC) | 136.441 ms (`0.434 GB/s`) | 3.327 ms (`0.309 GB/s`) | 37.341 ms (`0.445 GB/s`) |
| `m1_linring_crc_t` (M1 + trailing CRC) | 123.863 ms (`0.479 GB/s`) | 3.029 ms (`0.340 GB/s`) | 47.549 ms (`0.350 GB/s`) |

#### Paired Ratios (geometric mean `[95% t-CI]`, `df=10`; `< 1.00` means numerator is faster)

| Ratio | `wd-64` (1024 KiB) | `source` (64 KiB) | `binary` (256 KiB) |
|---|---|---|---|
| **`m3a_lin_fast / m0_u16_full`** | **`0.7217 [0.6969, 0.7475]`** | **`0.6821 [0.5812, 0.8005]`** | **`0.9453 [0.9279, 0.9630]`** |
| **`m3a_lin_fast / m1_linring_u8`** | **`0.7803 [0.7584, 0.8028]`** | **`0.7457 [0.6909, 0.8049]`** | **`0.7481 [0.7316, 0.7651]`** |
| `m3a_lin_fast / u8_direct` | `1.7270 [1.6462, 1.8117]` | `1.8872 [1.8474, 1.9278]` | `1.5936 [1.5635, 1.6243]` |
| **`m3a_lin_crc_s / m0_crc_t`** | **`0.7115 [0.6787, 0.7459]`** | **`0.7219 [0.7036, 0.7406]`** | **`0.9354 [0.8975, 0.9750]`** |
| **`m3a_lin_crc_s / m1_lin_crc_t`** | **`0.7838 [0.7580, 0.8104]`** | **`0.7928 [0.7659, 0.8206]`** | **`0.7346 [0.6953, 0.7762]`** |
| `m3b_fast / m0_u16_full` | `0.7582 [0.7347, 0.7825]` | `1.4605 [1.3622, 1.5660]` | `1.0633 [1.0414, 1.0857]` |
| `m3b_fast / m1_linring_u8` | `0.8197 [0.7935, 0.8468]` | `1.5967 [1.4983, 1.7017]` | `0.8416 [0.8273, 0.8561]` |
| `m3b_fast / m3a_lin_fast` | `1.0506 [1.0205, 1.0815]` | `2.1412 [1.9117, 2.3983]` | `1.1249 [1.0987, 1.1517]` |
| `m1_linring / m0_u16_full` | `0.9250 [0.9099, 0.9402]` | `0.9147 [0.8290, 1.0093]` | `1.2635 [1.2401, 1.2873]` |
| `m3a_fast / m1_linring_u8` | `1.0740 [1.0493, 1.0992]` | `1.4088 [1.2343, 1.6080]` | `1.0183 [1.0015, 1.0354]` |

#### Stage-Only Breakdown (V2 Warm, ms / GB/s / ratio vs `u8_direct`)

| Stage | `wd-64` | `source` | `binary` |
|---|---|---|---|
| `s_m1_ring64k` (mod 64 KiB ring) | 98.377 ms (`0.603 GB/s`) | 3.112 ms (`0.331 GB/s`) | 36.501 ms (`0.455 GB/s`) |
| `s_m1_linring` (rewind ring) | 63.860 ms (`0.928 GB/s`, `1.171×`) | 1.568 ms (`0.656 GB/s`, `1.257×`) | 24.070 ms (`0.691 GB/s`, `1.118×`) |
| **`s_m3a_lin_ctor` (`RingLinear` + tokens)** | **68.786 ms (`0.862 GB/s`, `1.077×` M1)** | **1.578 ms (`0.652 GB/s`, `1.006×` M1)** | **25.274 ms (`0.658 GB/s`, `1.050×` M1)** |
| **`s_m3b_ctor` (tokens ONLY, no ring)** | **42.439 ms (`1.397 GB/s`, `0.778×`)** | **1.115 ms (`0.922 GB/s`, `0.894×`)** | **18.378 ms (`0.905 GB/s`, `0.854×`)** |
| `s_m3b_phi` (demand backward `Φ_k`) | 31.359 ms (`1.890 GB/s`, `0.575×`) | 2.907 ms (`0.354 GB/s`, `2.330×`) | 11.024 ms (`1.508 GB/s`, `0.512×`) |
| `s_m3_replay_v1` (scalar safe replay) | 69.261 ms (`0.856 GB/s`) | 2.377 ms (`0.433 GB/s`) | 26.116 ms (`0.637 GB/s`) |
| **`s_m3_replay_fast` (w5 word replay)** | **22.220 ms (`2.668 GB/s`, `0.408×`)** | **0.471 ms (`2.182 GB/s`, `0.378×`)** | **8.679 ms (`1.916 GB/s`, `0.403×`)** |
| `s_m3_replay_fast_s` (+ 64 KiB stripe CRC) | 23.550 ms (`2.517 GB/s`) | 0.511 ms (`2.013 GB/s`) | 8.914 ms (`1.865 GB/s`) |
| `s_crc_only` (from `bench_warm`, standalone) | 6.375 ms (`9.299 GB/s`) | 0.125 ms (`8.240 GB/s`) | 2.042 ms (`8.143 GB/s`) |

**Key structural discovery:**
- Emitting compact split-lane tokens **on top of `RingLinear`** costs only **`+0.6%` to `+7.7%`** (`s_m3a_lin_ctor / s_m1_linring`).
- Replaying those tokens with safe unrolled 5×8-byte word copies runs at **`0.378–0.408× u8_direct`** (`1.92–2.67 GB/s` — **3.1–5.0× faster than v1 replay**!).
- Stripe-fused CRC-32 inside `m3a_lin_fast` adds only **`1.3–2.9 ms`** on `wd-64` (vs `6.4 ms` standalone) — hiding ~55–79% of CRC-32 cost in L1/L2-hot output bytes.
- Why `m3b_fast` loses to `m3a_lin_fast` on `source`: initializing `32,768` entries in `DemandScratch` per chunk is a fixed cost proportional to `#chunks × 32 KiB` (`12.5%` of `source`'s 1.03 MB output vs `0.49%` of `wd-64`'s 59.3 MB), and `wd-64`/`source` visit `99.84–99.89%` of `cmds`. On `wd-64`, `m3b_ctor` (`1.397 GB/s`) + `m3b_phi` (`1.890 GB/s`) = `73.8 ms`, still slightly slower than fused `m3a_lin_ctor` (`68.8 ms`) due to linked-list pointer chasing.

### 4. V1 Cold/Fresh-Buffer Run & Confounder Note (`data/bench_*.csv`, `data/bench_warm_*.csv`)

Recorded verbatim for auditability:
- In `data/bench_wd64_summary.txt` (fresh `vec![0]` buffers faulted inside timer), Linux zero-page faults penalized arms proportionally to bytes written: `u8_direct` dropped to `0.502 GB/s` (`118.1 ms`), `m0_u16_full` to `0.193 GB/s` (`306.6 ms`, 2× `u16` page faults), while `m3b_total` (even with slow v1 replay) beat both `m0` (`0.5525 [0.4883, 0.6251]`) and `m1_ring_u8` (`0.7613 [0.7249, 0.7995]`).
- Switching to pre-faulted recycled buffers (`data/bench_warm_*`) immediately restored `u8_direct` to `1.024 GB/s` (matching `docs/journal/2026-11-22-kernel-and-parallel.md`) and exposed the v1 replay bottleneck (`70.2 ms`) and `Ring64k` modulo overhead (`104.6 ms`), which v2 fixed for both M1 and M3.

### 5. Cachegrind Instruction & Cache Counts (`data/cachegrind_v2.txt`, `--cache-sim=yes`)

Deterministic single-pass counts (includes shared `prepare_chunks` startup; VM L3 = 260 MiB):

| Corpus | Arm | `I refs` | `D refs` (rd / wr) | `D1 misses` | `LLd misses` (rd / wr) |
|---|---|---:|---:|---:|---:|
| `wd-64` (1024 KiB) | `u8_direct` | 1,734,290,329 | 579.6M (269.4M / 310.2M) | 15,061,159 | 2,133,869 (1.209M / 0.925M) |
| `wd-64` (1024 KiB) | `m0_u16_full` | 2,505,537,206 | 909.3M (354.3M / 555.0M) | 23,825,165 | 3,451,132 (1.209M / 2.242M) |
| `wd-64` (1024 KiB) | `m1_linring_u8` | 2,294,633,487 | 752.7M (374.6M / 378.1M) | 18,657,271 | 2,134,268 (1.209M / 0.925M) |
| `wd-64` (1024 KiB) | **`m3a_lin_fast_total`** | **2,190,046,788** | **748.1M (398.3M / 349.8M)** | **16,562,271** | **2,134,233 (1.209M / 0.925M)** |
| `wd-64` (1024 KiB) | **`m3b_fast_total`** | **2,143,835,724** | **681.6M (357.6M / 323.9M)** | **13,640,478** | **2,134,234 (1.209M / 0.925M)** |
| `source` (64 KiB) | `u8_direct` | 107,789,395 | 30.5M (13.5M / 17.0M) | 468,794 | 194,277 (30.3K / 164.0K) |
| `source` (64 KiB) | `m0_u16_full` | 124,221,583 | 39.0M (14.9M / 24.2M) | 652,938 | 234,944 (30.3K / 204.6K) |
| `source` (64 KiB) | `m1_linring_u8` | 123,878,796 | 35.5M (16.5M / 19.0M) | 564,420 | 199,800 (30.3K / 169.5K) |
| `source` (64 KiB) | **`m3a_lin_fast_total`** | **119,837,400** | **32.7M (17.2M / 15.6M)** | **514,872** | **175,329 (30.3K / 145.0K)** |
| `source` (64 KiB) | `m3b_fast_total` | 133,778,669 | 34.5M (17.9M / 16.6M) | 612,672 | 170,208 (30.3K / 139.9K) |

(V1 instruction-only counts are also preserved in `data/cachegrind_wd64_v1.txt`: `u8_direct` 1.734B, `m3b_total` 2.329B, `m0_u16_full` 2.506B, `m1_ring_u8` 2.615B, `m3a_total` 2.704B.)

On `wd-64`, `m3a_lin_fast_total` cuts **315M instructions (-12.6%)**, **7.26M D1 misses (-30.5%)**, and **1.32M compulsory LLd write misses (-38.2%)** vs M0, and cuts **105M instructions (-4.6%)** and **2.10M D1 misses (-11.2%)** vs fair M1 (`m1_linring_u8`).

### 6. Pre-Registered Hypothesis & Gate Scorecard

- **H1 (Token footprint ≤ 1.0 B/B):** **PASS.** `0.2347 B/B` (`wd-64`), `0.4169 B/B` (`source`), `0.4108 B/B` (`binary`). Est. DRAM = `1.6229 B/B` on `wd-64` (<< 5.0 B/B).
- **H2 (M3 < M1 compute; replay ≤ 0.60× `u8_direct`):** **PASS (v2).** `m3a_lin_fast / m1_linring_u8` = `0.7803` (`wd-64`), `0.7457` (`source`), `0.7481` (`binary`); `s_m3_replay_fast / u8_direct` = `0.378–0.408×`. (V1 scalar replay missed at `1.21×` and was diagnosed & fixed in v2.)
- **H3 (M3a beats M3b on `wd-64`; M3b may win on `source`/`binary`):** **PARTIAL.** M3a-lin beat M3b on **all three** corpora (`wd-64`: `1.051×`, `source`: `2.141×`, `binary`: `1.125×`). On `binary` M3b achieved 43.5% `cmds` visited (18/18 early exit), yet `RingLinear` fused pass-1 was still faster end-to-end because token emission on top of `RingLinear` costs only 5%.
- **H4 (M3 faster than M0 with lower cachegrind D1/LL):** **PASS.** `m3a_lin_fast / m0_u16_full` = `0.7217` (`wd-64`), `0.6821` (`source`), `0.9453` (`binary`), all 95% CIs strictly `< 1.00`, with strictly lower `Ir`, `D1`, and `LLd` counts.

### 7. Verdicts

| Construction | Verdict | Reason (cloud VM indicative; confirm on i9-10900K) |
|---|---|---|
| **M3a-lin** (`RingLinear` + split-lane tokens + `replay_u8_fast`) | **ADVANCE** | Clears **every** pre-registered gate on all 3 corpora: beats M0 by **5.5–31.8%**, beats fair M1 (`RingLinear`) by **22.0–25.4%**, `0.235 B/B` tokens (`1.62 B/B` est. DRAM on `wd-64`), 100% safe Rust, strictly fewer `Ir`/`D1`/`LLd` than M0 & M1. |
| **M3b** (tokens-only + demand backward `Φ_k` + `replay_u8_fast`) | **DEFER (secondary)** | Beats M0 (`0.758×`) and fair M1 (`0.820×`) on `wd-64` and achieves the lowest `Ir` (2.14B) and `D1` misses (13.64M) there, proving Huffman→tokens alone runs at `1.397 GB/s` (`0.778× u8_direct`). Loses to M3a-lin on all 3 corpora (especially small `source` chunks due to per-chunk `32K`-slot demand-trace init). |
| **M3a-Ring64k** (strict 64 KiB modular ring) | **STOP** | Dominated by `RingLinear` by 35–50% (`s_m1_linring / s_m1_ring64k = 0.50–0.66×`). |
| **Stripe-fused CRC-32** (`replay_u8_fast_crc_stripe`) | **ADVANCE** | Hides 55–79% of standalone CRC-32 cost in cache-hot replay (`+1.3–2.9 ms` vs `+6.4 ms` standalone on `wd-64`). |

**Recommended Wave 2 action:** Integrate **M3a-lin + stripe-fused CRC-32** into a streaming parallel prototype (bounded recycled token buffers, sequential `Φ_k` hand-off), verify against M0 and M1 (`RingLinear`) on `wd-256` and `wd-64`, and register an i9-10900K thread-sweep recipe (plus test `unchecked` and multi-literal/SIMD replay as separate A/B levers).
