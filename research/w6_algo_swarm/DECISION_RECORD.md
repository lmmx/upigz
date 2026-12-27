# Wave 6 Algorithmic Decision Record (Post-Adversarial Synthesis)

## 1. Provenance & Scope

- **Base:** `research/cfar-perf-interface@6b02c4e`, Lean `Upigz.*` foundation, frozen CFAR v2 primitive prices (`frozen_primitive_prices_v2.json`), W3 (`ca4c8a7c`), W5 (`cc8d2643`).
- **Calibration-only rule:** All 5 independent inventors (`CP2`, `fd58b16`) and all 3 independent adversarial reviewers (`CP3`) operated strictly on the 5 calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`, `source-small`, `cal_wd-2`) plus synthetic adversarial test streams. Zero `validation` (v1) or `validation_v2` corpora have been touched.
- **Safety:** `#![forbid(unsafe_code)]`, byte-exact + CRC-32 + ISIZE + RFC 1951/1952 malformed-input parity mandatory.

## 2. Adversarial Verdict Matrix

| Mechanism | Inventors | Adv 1 (Semantics & Guards) | Adv 2 (Cost, LLC/DRAM & Scaling) | Adv 3 (Worst-Case & Stress) | Final Ruling |
|---|---|---|---|---|---|
| **`DIOP-IBP`** (Direct-Into-`out` Placement + Cut-Bridge Compaction) | `inv2` | **KILL** (5 reproduced counterexamples: overwrite, `<64K` corruption, overflow palette corruption, multi-member/`ISIZE`, 9:1 tar) | **KILL** (`234.8 Ir/B` small shift, `10.31 Ir/B` aliasing, `5.91–7.43 B/B` DRAM on skew, `1<<14 = SUB`) | **KILL** (`527 KB` silent corruption on `cg_wd-16`, `497%` ISIZE bomb, `3.94 B/B` skew DRAM) | **KILLED (3–0 unanimous)** |
| **`Adaptive TailPhi`** (Suffix `TailRing` + backward max-heap trace) | `inv3` | `CONDITIONAL-GO` (fix `u32` wrap at 4 GiB, cap `buckets`) | **KILL** (dominated by `SF-TOK`, `+6.3%` at `256K`, `+2.7%` on `src8 512K`) | **KILL** (mid-trace bailout cliff: `+54.8% Ir/B`, `+69.6%` wall on L1 JSON, `+39.3%` on binary) | **KILLED (2–1, strictly dominated)** |
| **`FD-PR` `u8` Palette-Ring** | `inv5` | `CONDITIONAL-GO` (unmeasured 6B spills) | **KILL** (`<3%` gain, `+2%` regression on `src/bin 128K`; salvage `DirectC0-in-out`) | *(superseded)* | **KILLED (`u8` ring); SALVAGED `DirectC0-in-out` + recycled `512K` slabs** |
| **Hardened `Palette-Direct`** (`PDAC` / `PALETTE-SLAB` / `DAC-IR`) | `inv1–5` | **`CONDITIONAL-GO` (`stream`)** (cleared `PAL_COLL` risk; 8 mandatory guards) | **`CONDITIONAL-GO` (`stream`)** (must use `clean_slice` + `16 KiB` L1 sink + zero-`memset` pool) | **`CONDITIONAL-GO` (`stream`)** (must use `PAL_COLL = 1<<12`, `arb_cmp{4,8,16}`, `MAX_COLLISIONS=4` / `max_bailouts=1`) | **SURVIVOR #1 (`stream` `BridgePhi` engine)** |
| **`SF-TOK`** (Selective-`Φ` Ring-Free L1-Slab Token IR + `DirectC0-in-out`) | `inv4` | **`GO`** (fix `lit_run` `total` tracking, W5 `in_end`/`raw_end`, `!bounded_by_candidate` last-chunk gate) | **`CONDITIONAL-GO` (`fresh` primary + universal)** (finite-`N` `f*(N,t)`, `t <= 10` interior gate, online `w_2` guard) | **`GO`** (only zero-cliff universal mechanism across all 29 adversarial + 5 calibration workloads) | **SURVIVOR #2 (universal `fresh` + `stream` Ring-Free partner)** |

## 3. Selected Surviving Architecture: `W6 Unified Dual-IR` (`Palette-Direct` + `SF-TOK`)

The surviving mechanism cleanly composes both survivors into one `#![forbid(unsafe_code)]` parallel decoder crate (`research/w6_candidate/`):

### 3.1 `clean_slice` Register-Lean `body_direct_u8` + Reversible `PAL_COLL = 1 << 12`
- Built directly on the `direct_1t::body_u8` pattern (fixed `&mut [u8]` slice outside `'fast`, 3-step literal loop, `L2` 2-tier match copy, CRC outside `'fast` on `64 KiB` stripes), eliminating W5's bloated `highthread::body_direct_u8` tax (`-0.79 Ir/B` on `cg_wd-16`, `-2.06 Ir/B` on `cg_binary-8`).
- Bit 12 (`PAL_COLL = 1 << 12`, never colliding with `SUB = 1 << 14`, `EOB = 1 << 13`, `EXC = 1 << 15`, `LIT = 1 << 31`) is set ONLY on colliding literal entries during palette mode and **reversibly restored** (`rebuilt` or unpatched) on any reclamation, `K = 0` promotion, or bailout. Verified zero hot-loop cost (`+0.0005 Ir/B`, `0` stack frame growth, `0` Bcm regression).
- Handles dynamic (`BTYPE=10`), fixed (`BTYPE=01`), and stored (`BTYPE=00`) blocks uniformly (fixed blocks retain `PAL_COLL` trapping; stored blocks `< 32 KiB` check SIMD collision against `is_pal[256]`; stored blocks `>= 32 KiB` immediately promote to `K = 0`).

### 3.2 `stream` Mode (`t >= 3`): `DirectC0` + `SF-TOK` (`RingFreeTok`) + Hardened `Palette-Direct` (`BridgePhi`)
- **Chunk 0 (`DirectC0`):** Decodes 1-pass directly via `clean_slice` into a `192 KiB` L4 streaming ring (`0` heap `tail_buf`, `0` `memset`), streaming resolved `64 KiB` stripes + CRC directly to sink and retaining its final `32 KiB` window `W_1`.
- **`BridgePhi` chunks (`k >= 1`):**
  - Start in Phase A with an **L2-resident `192 KiB` `RingLinear`** (`98,304 u16` entries, stride `65,214`, fixing W5's `384 KiB` L2 spill) + pooled compact `(lits, cmds)` tokens (**zero `memset`** on recycled pools!).
  - At `64 KiB` rewind milestones (strictly after `p_1 >= 32,768` so prefix replay guarantees `short_history_exactness`):
    1. Run AVX2 `window_is_concrete_early_exit`: if `K == 0` -> promote to **Phase C (concrete direct-`u8`, inline 64 KiB stripe CRC)**.
    2. Else if `bailouts < 1`, run L1-resident `4 KiB` active-domain census (skipped in O(1) when `btype == 2` and `blk_free == 0`). If `1 <= K <= min(128, |U_free| - 16)` and `rem_in >= 16 KiB` -> enter **Phase B (`Palette-Direct`)** on recycled **`512 KiB` immutable-sealed slabs** (`[32 KiB win | 480 KiB payload]`, `calloc`-allocated once, never `memset`-zeroed).
  - **4-tier collision handler** (`dead-all -> K=0`, `dead-b -> zero-copy reclaim + seal slab`, `live-b -> seal slab + 32 KiB window remap` guarded by `MAX_COLLISIONS = 4` and `o - last_remap_o >= 32,768`, else **monotonic bailout `max_bailouts = 1`** back to Phase A `RingLinear`, keeping `K = 0` checks active).
  - **Periodic 512 KiB slab compaction**: shrinks `K` down into cheaper SIMD tiers (`>16 -> <=16 -> <=8 -> <=4 -> 0`) on slab seal.
  - **`ContinueFront`-safe FP recovery**: active open slab stays intact across `stop_bitpos` until chunk commit, so false-positive `run_continue` seamlessly resumes in Phase A, B, or C.
  - **Pass 2 (`stream`):** Strictly **single-pass** `16 KiB` L1-hot resolvers (`arb_cmp_to_sink::<4/8/16>` with explicit `(codes[i], vals[i])` padded with `(codes[0], vals[0])` + un-unrolled `lut256_to_sink` with exact remainder handling) writing into a single **`16 KiB` L1-resident sink** -> `crc32fast::update` -> `Write` (eliminating `-1.0 B/B` Pass-2 DRAM writeback at `8–10T` and unconditionally immune to `H[w_r] ∈ P` aliasing!). Non-panicking `Result<(), Err>` check on `.bot` short-history references (`w < WINDOW - hist_len`).
- **`RingFreeTok` chunks (`k >= 1`, `SF-TOK`):**
  - Assigned to the last chunk `N - 1` (whenever `!bounded_by_candidate`) AND to finite-`N` `C0`-adjusted `f*(N, t)` interior chunks (`3 <= t <= 10`, `N > t + 2`, leaving `(t - 2)` `BridgePhi` drain-tail chunks).
  - Pass 1 runs the **11-register Ring-Free L1-Slab Token Constructor** (`lit_slab[16 KiB]`, `cmd_slab[16 KiB]` -> compact `TokenStream`, ZERO `RingLinear(u16)`, ZERO `phi[32K]`, ZERO rewinds!). Pass 2 replays into reusable `out_buf` + stripe CRC and hands `W_{k+1}` directly from `out_buf[end-32K..end]`.

### 3.3 `fresh` Mode (`t >= 3`): `DirectC0-in-out` + `SF-TOK` (Zero `F9` Double-Write)
- Pre-allocates ONE contiguous `out = vec![0u8; bomb_safe_cap]` via `calloc` (`isize_hint.min((gz_len * 32).max(64 * 1024))` — bomb-safe, zero `memset`, handles >4 GiB and multi-member safely).
- **Chunk 0 (`DirectC0-in-out`)** decodes 1-pass directly into `out[0..]` (`clean_slice` `body_direct_u8`, inline stripe CRC-32, `1.00 B/B` cold write, ZERO Pass 2, ZERO copy!).
- **Speculative chunks `1..N-1` (`SF-TOK`)**:
  - `RingFreeTok` chunks (`N - 1` when `!bounded_by_candidate`, plus finite-`N` `f*(N, t)` interior chunks for `3 <= t <= 10`, `N > t + 2`, leaving `(t - 2)` `BridgePhi` drain-tail chunks) run the Ring-Free L1-Slab constructor (ZERO `RingLinear(u16)`!).
  - `BridgePhi` chunks run L2-resident `192 KiB` `RingLinear(u16)` + compact tokens (with `K = 0` concrete fast-check only for `Φ_k` skipping if already extinct — never allocating a `tail_buf` copy!).
  - After Pass 1 establishes exact `member_len`, `out.resize(member_base + member_len, 0)` extends `out` cleanly (preserving Chunk 0's already-decoded bytes at `out[member_base..member_base + len_0]` with **zero copy!**), and Pass 2 replays chunks `1..N-1` in parallel into disjoint `&mut out[off_k..off_k+len_k]` slices (`split_at_mut`, `#![forbid(unsafe_code)]`) with stripe-fused CRC-32 + `crcCombine`!
  - `RingFreeTok` chains resolve in dependency order (`W_{k+1} = out[off_k+len_k-32K..]`), keeping max chain depth `<= 2–3` and zero `F9` double-write!

### 3.4 Low-Thread Regimes (`t = 1`, `t = 2`, small files)
- Retains W5's proven `direct_1t` (upgraded with `clean_slice`) for `t = 1` / small members (`C < 1 MiB` at `t = 2`, `C < 2 * chunk_bytes` at `t >= 3`), and `split_direct_2t` (with Ring-Free suffix `SF-TOK`!) for `t = 2`.

## 4. Mandatory Verification Gates Before Unseen Benchmarking
1. `#![forbid(unsafe_code)]` across the entire `w6_candidate` crate (0 `unsafe` tokens).
2. `545/545` W3/W5 adversarial suite (`0 fail, 0 panic, 0 gap`).
3. `spectest` (`2,000+` random streams incl. `< 32 KiB`, overlaps, multi-member, stored/fixed/dynamic).
4. Dedicated **W6 Red-Team Regression Suite** testing EVERY Adv 1 & Adv 3 counterexample:
   - Multi-pass aliasing (`H[w_r] ∈ P`) across `K = 1, 4, 5, 8, 9, 16, 17, 64, 128` and non-contiguous UTF-8 codes
   - Partial-`K` remainder lengths (`len % 32 != 0`, `len = 0, 1, 17, 31, 33, 16383, 16385`)
   - One-way `patch_lit` restoration after reclaim / `K = 0` promotion / bailout
   - Fixed-block (`BTYPE=01`) and stored-block (`BTYPE=00`, `< 32K` and `>= 32K`) palette collisions
   - Short-history `.bot` malformed distances (`o_1 < 32K`, `dist > o_1 + pos`) returning `Err`, never panicking
   - `ContinueFront` false-positive recovery across Phase A / Phase B / Phase C / `RingFreeTok`
   - `lit_run > 510` and `> 2^23` sentinel length tracking in `SF-TOK`
   - Collision storm thrash guard (`max_bailouts = 1`) and `ISIZE` bomb/truncation/multi-member guards
5. Byte-exact SHA-256 + CRC-32 + ISIZE verification against `miniz_oxide` / `gzip` on ALL unseen `validation` (v1) and `validation_v2` corpora BEFORE any timing or Cachegrind readout!
