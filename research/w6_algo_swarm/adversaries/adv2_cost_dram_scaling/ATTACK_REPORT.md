# Adversarial Systems Audit (`adv2_cost_dram_scaling`): CFAR Pricing Integrity, Separated `memset`, Integrated Register Pressure, 20 MiB LLC Roofline, and Work-Span Scaling

**Audit Scope:** Ruthless independent audit of all Wave 6 algorithmic mechanisms (`inv1`–`inv5`) along five quantitative axes:
1. Forensic reconciliation of the **1.43 Ir/B spread** (`7.45`–`8.88 Ir/B`) across inventors on `cg_wd-16 1024K` (`4T stream`), exposing hidden `memset` subtraction, W5 `body_direct_u8` register-spill bloat, and W3-vs-W5 price overcharging.
2. **Probe 1 (Isolated Cachegrind + `objdump`):** Real W5 `body_direct_u8` register-pressure audit with `PAL_COLL = 1 << 12` vs dynamic-header pre-remap vs clean `direct_1t::body_u8`-style slice hot loop on `cg_wd-16` and `cg_binary-8`.
3. **Probe 2 (20 MiB LLC & 35 GB/s DDR4 Roofline):** Exact working-set, write-allocate RFO/WB DRAM traffic, and throughput roofline at `t = 4, 8, 10, 20` on `64–256 MiB` Wikidata JSON across `1 MiB`, `512 KiB`, `256 KiB`, and `128 KiB` chunks.
4. **Probe 3 (`SF-TOK` Work-Span Critical-Path DAG Attack):** Exact discrete-event list-scheduler simulation matching [`critpath.rs`](file:///home/antigravity/lmmx/upigz/research/perf_interface/projectors/src/critpath.rs) at `t = 4, 8, 10, 20` across finite `N = 4, 10, 40`, chunk-ratio skew, and high-`w_2` ratio drift.
5. **Probe 4 (`DIOP-IBP` Fresh Mode Shift & Ratio-Skew Audit):** Real single-slice `&mut [u8]` Cachegrind measurement of forward/reverse shift + `copy_within` + `crc32fast`, plus exact cut-bridge/DRAM modeling under `0%`, `±10%`, `±50%`, and `10:1` bimodal skew, benchmarked against all competing `fresh` mechanisms (`SF-TOK`, `Adaptive TailPhi`, `PDAC Split-Slice`, `FD-PR`).

**Zero-Leakage Compliance:** All measurements and simulations use strictly calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`, `source-small`, `cal_wd-2`) and synthetic probes. Zero validation v1/v2 files were accessed.

---

## Executive Verdict Table

| Mechanism | Inventors | Mode | Verdict | True Pure-Algo Gain (Stripped of `memset` & Model Bias) | Primary Vulnerability / Mandatory Condition |
|---|---|---|---|---|---|
| **In-Band Palette Direct-`u8`** (`PDAC` / `IBP-Direct` / `GhostU8` / `DAC-IR` / `PALETTE-SLAB`) | `inv1`–`inv5` | `stream` (primary) | **`CONDITIONAL-GO`** | **`-14.9% to -16.6%`** whole-file (`-1.43 to -1.60 Ir/B`) on `cg_wd-16 1024K` (`-27% to -30%` steady-state spec); **`7.34–7.51 Ir/B`** total once orthogonal `memset` (`-1.08`) & `clean_slice` (`-0.79`) fixes are included | **(1) MUST replace W5's bloated `body_direct_u8` with `clean_slice`** (Probe 1 proves W5's loop spills `+1.5M–2.1M Dw` / `+93K–204K Bcm` under `PAL_COLL`, whereas `clean_slice` costs `+0.0005 Ir/B`); **(2) MUST fix `8–10T` 20 MiB LLC wall** via `256 KiB` chunks (`15.63 GB/s` vs `8.59 GB/s` at `1M`!) or `64 KiB` stream-resolve-to-sink; **(3) MUST use 16 KiB L1 stripes**, `PAL_COLL = 1 << 12` (fixing `inv2`'s `1 << 14`=`SUB` bug). |
| **`SF-TOK`** (Selective-$\Phi$ Ring-Free L1-Slab Token IR + `DirectC0-in-out`) | `inv4` | `fresh` (primary) & high-`t` fallback | **`CONDITIONAL-GO`** | **`-24% to -38%`** per `RingFreeTok` chunk (100% `F9`-free, `2.5–2.8 B/B` DRAM); **`1.12–1.24×`** wall speedup at `t = 4`, **`1.10–1.15×`** at `t = 8` (`N >= 10`) | **Probe 3 exposed omitted `C0` startup offset `W_dir` in Theorem 3:** gives `1.000×` on `N <= t`, regresses to **`0.902×` (`-9.8%`) at `t = 20` (SMT)**, and crashes to **`0.646×` (`-35%`)** under static-`f*` high-`w_2` drift. **Condition:** Use exact finite-`N` `f*(N, t)`, clamp `t <= 10`, enforce online `w_2` EMA guard. |
| **`PDAC` Split-Slice Fresh** (`MAX_PDAC_TAIL_BYTES` capped) | `inv1` | `fresh` (`<= LLC` or `256K` chunks) | **`CONDITIONAL-GO`** (narrow) | **`-25% to -41%`** vs W3 fresh ONLY when `t * tail <= 16 MiB` (`1.01–1.08 B/B` cold writes) | Spills 20 MiB LLC at `t >= 8` on `1 MiB` JSON (`66 MiB >> 20 MiB`), forcing cap down to `1 MiB/chunk` (`~15%` coverage). Prefer **`SF-TOK` + `DirectC0-in-out` + `m=0` high-`α` crossover** for general `fresh` mode. |
| **`DIOP-IBP`** (Direct-Into-Output Placement + Cut-Bridge Compaction) | `inv2` | `fresh` | **`KILL`** | Illusionary outside uniform `±0%` files; `+0.24..+0.91 Ir/B` shift/bridge tax + `4.19–7.43 B/B` DRAM | **4 independent kills:** (1) Silent data corruption (or `234.8 Ir/B` / `90×` slowdown!) on `0 < U_k - G_k < 64 KiB` right shifts; (2) `inv2` benchmarked disjoint slices (`3.38 Ir/B`) hiding `10.31 Ir/B` safe-Rust single-slice penalty; (3) `$O(t \cdot \text{skew})$` overlapping cut-bridges copy **`100%–164%` of file** at `t = 8` (`5.91–7.43 B/B` DRAM!); (4) `ALIAS_COLLISION = 1 << 14` collides with `SUB`. |
| **`Adaptive TailPhi`** (`m3b_ctor` + `TailRing` + Max-Heap Trace) | `inv3` | `fresh` | **`KILL`** | Only **`-6.6%`** on `cg_wd-16 1024K`, **`-13.9%`** on `cg_binary-8 1024K`; **regresses `+2.7%` to `+6.3%`** on `512K` source / `256K` JSON | Strictly dominated by `SF-TOK` + `DirectC0-in-out` across every corpus/size; **regresses `+6.3%` at the `256 KiB` LLC sweet spot**; relies on unmeasured `0.90 × ring_384k` and `12 Ir/anchor` provisional estimates. |
| **`FD-PR`** (Frontier-Direct + `160 KiB` `u8` Palette-Ring + Slab Tokens) | `inv5` | `fresh` | **`KILL`** *(salvage `DirectC0-in-out` + `FD-PR-Adapt`)* | Pure `u8` ring gain is **`< 3%`** (`-3.2%` on `cg_wd-16 128K`, **`+2.1% / +1.9%` regression** on `src/bin 128K`) — identical to `inv1`'s self-killed `RP8`! | Headline `-24% / -39%` at `1024K` is almost entirely `DirectC0` (`46.8%` / `76.6%` of file!); `SS = 33%` Frontier-Direct is **phantom** under `cap = t + 2` work stealing (`commit_queue` never drains without a wave barrier); `-0.85 Ir/tok_B` `TokenSlabVec` and integrated `body_tokens_u8` are unmeasured. |

---

## Section 1: Forensic Reconciliation of the 1.43 Ir/B Discrepancy Across Inventors (`cg_wd-16 1024K`, 4T `stream`)

All five inventors independently converged on **In-Band Palette Direct-`u8`**, yet their headline forecasts on the **exact same benchmark** (`cg_wd-16 1024K`, `4T stream`, `16,706,190` raw bytes, W5 observed `cg_net = 178,700,899 Ir = 10.697 Ir/B`) diverge by **1.43 Ir/B**:

| Inventor | Mechanism | Reported `cg_wd-16 1024K` | Claimed `Δ vs W5 (10.70)` | Claimed Pure Algo `Δ` | Hidden Accounting Choices Exposed |
|---|---|---:|---:|---:|---|
| **`inv1`** | `PDAC` | **`8.83 Ir/B`** | `-17.4%` | `-17.4%` | Anchored to raw `W5_obs` (keeps W5 `1.08` `memset` + W5 `body_direct_u8` bloat); uses `vpinsrb` (`2.22 Ir/B`); W5 NNLS `538.9K/rw` absorbs `+0.32 Ir/B` extra credit vs true `CG_PROFILE`. |
| **`inv3`** | `GhostU8` | **`8.88 Ir/B`** | `-17.0%` | `-17.0%` | Same W5-anchored formula as `inv1`, plus `+0.05 Ir/B` explicit `64K` prefix rewind delta (`160K Ir/rw`). |
| **`inv4`** | `DAC-IR` | `8.24 Ir/B`* | `-34.6%`* | `-34.6%`* | **SPECULATIVE CHUNKS ONLY!** Excludes Chunk 0 (`46.8%`), tables, finder, call base, `memset`. Converted to whole-file: **`7.90 Ir/B` (no-MS)** / **`8.98 Ir/B` (w/ W5 MS)**. Also overcharges W5 baseline via `P_W3` (`12.60` vs actual `10.62 Ir/B` spec)! |
| **`inv2`** | `IBP-Direct` | **`7.59 Ir/B`** | `-29.0%` | `-24.0%` (vs `W5mod=9.98`) | Removes W5 `1.08 Ir/B` `memset`; prices C0 & Phase B at `w5_direct_1t` (`-0.46 Ir/B`); uses `P_W3` call base (`-0.13 Ir/B`); uses `scalar8` LUT (`+0.21 Ir/B`). **FATAL `W5mod` BUG:** Prices W5 spec chunks with `P_W3` (`12.60 Ir/B` incl. W3 `memset` & pre-L2 copy!) instead of W5's actual `10.62 Ir/B` — inflating `AlgoΔ` by **`+1.05 Ir/B` whole-file (`+17.56M Ir`)**! |
| **`inv5`** | `PALETTE-SLAB` | **`7.45 Ir/B`** | `-30.4%` | `-23.2%` (vs `noMS=9.70`) | Removes `1.00 Ir/B` `memset` AND prices C0+Palette at `w5_direct_1t` (`-0.46 Ir/B` on `wd-16`, **`-2.55 Ir/B` model error on `cg_binary-8`!**). **CAUGHT:** Step-0 self-calibration actually fails by **`-12.49%` (`-2.55 Ir/B`) on `cg_binary-8 1024K`**, **`-9.71%` on `cg_source-8 1024K`**, and **`-17.48%` on `source-small 128K`**, creating a **phantom `-13.7%` vs `noMS`** claim on `cg_binary-8` where `PALETTE-SLAB` had **0.0% palette bytes**! |

### Ground-Truth Waterfall from [`CALIBRATION_CG_PROFILE.txt`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/CALIBRATION_CG_PROFILE.txt) & [`reconcile_cfar.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/reconcile_cfar.py)

Dissecting the actual Cachegrind instruction counts of `w5_ht_4t_stream` on `cg_wd-16 1024K` (`16,706,190` B; `C0 = 7,824,710` B = `46.84%`; `spec = 8,881,480` B = `53.16%`) resolves **100%** of the spread:

| Component (`cg_wd-16 1024K`, `4T stream`) | Ground-Truth `Ir` | `Ir/B` (Whole File) | Attribution |
|---|---:|---:|---|
| **Observed `w5_highthread` (`cg_net.Ir`)** | **`178,700,899`** | **`10.697`** | Baseline |
| 1. Remove W5 stream `__memset_avx2` bug (`out_buf.clear()+resize` + `tail_buf` doubling resize) | `-18,025,332` | **`-1.079`** | **Orthogonal buffer-reuse fix** (NOT Palette!) |
| *→ Counterfactual `W5_no_memset`* | *`160,675,567`* | *`9.618`* | Honest no-`memset` baseline |
| 2. Replace W5's bloated `body_direct_u8` (`5.48 Ir/B` on C0) with `clean_slice` (`4.77 Ir/B` on C0) + remove `tail_buf` doubling `memcpy` (`-1.5M`) | `-7,040,000` | **`-0.421`** | **Orthogonal hot-loop & pool fix** (Probe 1) |
| *→ Counterfactual `W5_fully_cleaned`* | *`153,635,567`* | *`9.196`* | True apples-to-apples baseline |
| 3. **Pure Palette Algorithmic Saving (`94.1%` of `8.88M` spec):** eliminate `body_tokens` (`66.82M`) + `replay` (`25.03M`) + ring rewinds (`2.50M`) = `88.78M` replaced by `clean_slice` Pass 1 (`41.81M` vs `48.31M` on bloated W5 body) | `-46,970,000` *(clean)* / `-40,470,000` *(W5 body)* | **`-2.812`** *(clean)* / **`-2.422`** *(W5 body)* | **Genuine Algorithmic Gain** |
| 4. Add Pass-2 Palette Resolution (`k8/k16/lut256` net excl. CRC) + novel events (`1.5M`) | `+13.76M` *(`vpinsrb`)* / `+16.63M` *(`scalar8`)* | **`+0.824`** / **`+0.995`** | **Genuine Algorithmic Cost** |
| **TRUE Net Forecast (Pure Algo on unfixed W5)** | **`152.0M` / `154.9M`** | **`9.10` / `9.27`** | **`-14.9% / -13.3%`** vs `10.70` (explains `inv1=8.83`, `inv3=8.88`, where NNLS `538.9K/rw` gave `+0.27 Ir/B` extra credit) |
| **TRUE Net Forecast (Cleaned: no-MS + `clean_slice` + Palette)** | **`122.6M` / `125.5M`** | **`7.34` / `7.51`** | **`-31.4% / -29.8%`** vs raw W5 (`10.70`), **`-20.2% / -18.3%`** vs `W5_fully_cleaned` (`9.20`) — explains `inv5=7.45`, `inv2=7.59`! |

### Proof of `inv5`'s Step-0 Model Bias (`cg_binary-8` & `source-small`)
Replaying lines 102–131 of [`inv5/compute_cfar_v2_forecast.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/compute_cfar_v2_forecast.py) exposes why `inv5` claimed `-13.7%` vs `W5 noMS` on `cg_binary-8 1024K` (0% palette bytes) and `-19.4%` on `source-small 128K` (0% palette bytes):
- `cg_binary-8 1024K`: `obs_w5 = 20.43`, `recon_w5 = 17.88` → **`MODEL_ERR = -12.49% (-2.55 Ir/B)`**! Root cause: W5's `body_direct_u8` costs `15.61 Ir/B` on `cg_binary-8`'s `87.5%` C0+6A bytes (`+2.52 Ir/B` whole-file over `w5_direct_1t::body_u8`'s `12.72 Ir/B`) AND W5's `memset` on `cg_binary-8` is `13.36M Ir` (`1.593 Ir/B`, NOT `1.00 Ir/B`). Comparing `PAL = 16.77` against `recon_w5 - 1.00 = 16.88` yields **`-0.6%`**, not `-13.7%`.
- `source-small 128K`: `obs_w5 = 40.85`, `recon_w5 = 33.71` → **`MODEL_ERR = -17.48% (-7.14 Ir/B)`**.
- `cg_source-8 1024K`: `obs_w5 = 10.52`, `recon_w5 = 9.50` → **`MODEL_ERR = -9.71% (-1.02 Ir/B)`** (true delta vs `recon_w5 - 1.00 = 8.50` is **`-7.9%`**, not `-17.7%`).

---

## Section 2: Probe 1 — Integrated `PAL_COLL` Register-Pressure & W5 `body_direct_u8` Bloat Audit

**Methodology:** Isolated `#![forbid(unsafe_code)]` Rust binary [`probe1_pal_coll.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes/src/bin/probe1_pal_coll.rs) (`-C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1`) extracting W5's **verbatim** `body_direct_u8` hot loop, `repaired_tables::build_opt_inline_rfc`, and `l2_copy::match_copy_u8_l2`, measured under Valgrind Cachegrind (`--cache-sim=yes --branch-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64`, subtracting `noop`), `objdump -d` stack-spill audit, and 31-round native wall-clock benchmarks on `cg_wd-16.json.gz` and `cg_binary-8.tar.gz` (pre-sized buffers, zero `memset`). Full JSON: [`probe_cg_results.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probe_cg_results.json).

### Table 1: Isolated Cachegrind + `objdump` Register-Pressure Audit (`cg_wd-16` 16.71 MiB & `cg_binary-8` 8.39 MiB)

| Variant | `objdump` (`insns` / `rsp_ops` / `frame`) | `cg_wd-16` `Ir` (`Ir/B`) | `cg_wd-16` `Dr` / `Dw` | `cg_wd-16` `Bcm` | `cg_binary-8` `Ir` (`Ir/B`) | `cg_binary-8` `Dr` / `Dw` | `cg_binary-8` `Bcm` | 31-rd Native (`wd` / `bin` `ms`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **`w5_crc_base`** *(exact W5 `body_direct_u8`)* | `1213` / `116` / `0x68` | `114.95M` (`6.881`) | `18.26M` / `7.38M` | `993,832` | `144.00M` (`17.167`) | `22.71M` / `9.16M` | `1,109,041` | `18.09` / `18.15` |
| **`w5_crc_pal_exit`** *(W5 + `PAL_COLL` exit)* | `1250` / **`126`** / **`0x78`** | `114.12M` (`6.831`) | `18.61M` / **`8.87M`** *(+20%)* | `993,228` | `143.31M` (`17.084`) | `22.99M` / **`11.22M`** *(+23%)* | `1,109,257` | `16.48` / `14.24` |
| **`w5_nocrc_base`** *(W5 deferred CRC = `GhostU8`)* | `1089` / `80` / `0x58` | `96.40M` (`5.770`) | `12.79M` / `5.32M` | `986,258` | `122.99M` (`14.662`) | `16.16M` / `6.21M` | `1,121,858` | `15.65` / `13.58` |
| **`w5_nocrc_l983_base`** *(W5 + `L983_FIX=true`)* | `1070` / `97` / `0x58` | **`108.35M` (`6.485`)** | `16.85M` / `6.13M` | `964,900` | **`139.60M` (`16.641`)** | `21.69M` / `7.60M` | `1,015,039` | `17.51` / `15.59` |
| **`w5_nocrc_pal_exit`** *(W5 deferred + `PAL_COLL`)* | `1118` / **`103`** / `0x58` | `95.21M` (`5.699`) | **`13.79M`** / `4.96M` | **`1,079,639`** *(+9.5%)* | `121.55M` (`14.489`) | **`17.82M`** / `5.93M` | **`1,325,547`** *(+18.2%)* | `15.59` / `13.86` |
| **`w5_nocrc_pal_inline`** *(W5 + cold call in loop)* | `865` / `90` / `0x58` | **`98.06M` (`5.869`)** | `12.88M` / **`5.89M`** | `980,656` | **`125.47M` (`14.957`)** | `16.65M` / **`7.10M`** | **`1,155,376`** | `15.85` / `14.58` |
| **`clean_slice_base`** *(`direct_1t::body_u8` style)* | **`806`** / `79` / `0x68` | **`83.15M` (`4.977`)** | **`9.95M` / `3.53M`** | `983,440` | **`105.72M` (`12.602`)** | **`12.32M` / `3.88M`** | `1,109,814` | `14.41` / `13.73` |
| **`clean_slice_pal_exit`** *(`clean_slice` + `PAL_COLL`)* | **`849`** / `84` / `0x68` | **`83.16M` (`4.978`)** | **`9.95M` / `3.53M`** | `985,790` | **`105.72M` (`12.603`)** | **`12.32M` / `3.88M`** | `1,108,835` | **`14.14` / `12.96`** |

### Three Critical Findings from Probe 1
1. **W5's `body_direct_u8` is severely bloated (`+0.79 to +2.06 Ir/B` BEFORE inline CRC, `+1.90 to +4.56 Ir/B` WITH inline CRC!):** Re-slicing `let out = &mut tok.tail_buf[..out_safe + LIN_OUT_MARGIN]` and running `ensure_tail_cap` + `tail_crc.update` inside `'fast` forces LLVM to spill `bb`/`bc` and reload slice metadata every iteration (`+2.84M Dr`, `+1.78M Dw` on `cg_wd-16`; `+3.84M Dr`, `+2.33M Dw` on `cg_binary-8`). Removing inline CRC alone saves **`-1.11 Ir/B`** on `cg_wd-16` and **`-2.51 Ir/B`** on `cg_binary-8` (vs `0.298 Ir/B` for actual PCLMULQDQ CRC!).
2. **Bolting `PAL_COLL` onto W5's bloated `body_direct_u8` TRIGGERS REAL SPILLS AND MISPREDICTS:**
   - With `WITH_CRC=true`: `Dw` jumps **`+1.49M` (`+20.3%`)** on `cg_wd-16` and **`+2.06M` (`+22.5%`)** on `cg_binary-8`, growing the stack frame from `0x68` to `0x78`.
   - With `WITH_CRC=false`: `w5_nocrc_pal_exit` spikes **`Bcm +93K (+9.5%)`** on `cg_wd-16` and **`+204K (+18.2%)`** on `cg_binary-8` + `+1.0M–1.66M Dr`; calling a `#[cold]` handler inside `'fast` (`w5_nocrc_pal_inline`) regresses **`+1.66M–2.48M Ir` (`+0.10–0.30 Ir/B`)** and **`+572K–890K Dw`**.
3. **Switching to `clean_slice` (`direct_1t::body_u8` style) BOTH recovers `-0.79 to -2.06 Ir/B` AND makes `PAL_COLL = 1 << 12` provably zero-cost:** `clean_slice_pal_exit` vs `clean_slice_base` adds **`+0.0006 Ir/B` (`+10.4K Ir`)** on `cg_wd-16` and **`+0.0005 Ir/B` (`+4.2K Ir`)** on `cg_binary-8`, with **zero extra stack frame (`0x68`), zero spill delta (`+0.004%–0.025%` `Dr`/`Dw`), zero `Bcm` regression**, and faster native wall time (`14.14` / `12.96 ms`).
4. **Bit-Flag Collision Bug Caught in `inv2`:** [`inv2/PROPOSAL.md`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv2_direct_output/PROPOSAL.md#L47) defines `pub const ALIAS_COLLISION: u32 = 1 << 14;`, colliding directly with W5's [`SUB = 1 << 14`](file:///home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/src/highthread/fast_tables.rs#L13)! Only **`PAL_COLL = 1 << 12`** (`inv1`/`inv4`/`inv5`) is free.

---

## Section 3: Probe 2 — `8–10T` / `20 MiB` LLC DRAM & Bandwidth Roofline Attack (`i9-10900K`)

**System Parameters (from [`critpath.rs`](file:///home/antigravity/lmmx/upigz/research/perf_interface/projectors/src/critpath.rs#L235-L250) & [`frozen_primitive_prices_v2.json`](file:///home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json#L263-L276)):**
- Intel i9-10900K: `10` physical cores (`20` SMT threads, `smt_gain = 1.22` → `12.2` eff cores at `t = 20`), `4.9 GHz` all-core, `20 MiB` inclusive L3 LLC (`~17.5 MiB` usable after code/tables/rings), **`35.0 GB/s`** sustained DDR4-3200 BW (consistent with M0 `5.66 B/B → 6.19 GB/s`).
- Workload: Large `64–256 MiB` Wikidata JSON (`6.6×` ratio → `1 MiB` gz = `6.60 MiB` raw, `256 KiB` gz = `1.65 MiB` raw; `tok_bb = 0.225 B/B`, `gz_bb = 0.152 B/B`; steady-state no-`memset` `Ir/B` using cleaned `clean_slice` hot loop).
- **Both DRAM accounting conventions reported side-by-side** (from [`probes_2_3_4_models.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes_2_3_4_models.py)):
  - **`noRFO`:** Simplified `Pass1_W + Pass2_R + Pass2_WB + gz_R` (ignoring x86 write-allocate RFO reads).
  - **`withRFO` (TRUE x86 write-allocate hardware DRAM traffic):** Writing an evicted warm-pool cache line requires a `64B` RFO read + `64B` dirty WB (`2.0 B/B`); in-place Pass 2 on an evicted palette chunk adds demand read (`1.0`) + dirty WB (`1.0`) = **`4.07 B/B` total**!

### Table 2: Exact Roofline Comparison (`stream` Mode, Large `64–256 MiB` JSON, `35 GB/s` DDR4 Ceiling)

| Threads | Engine (Chunk Size) | Active WS `t` / `cap` | LLC Fit? | CPU Ceiling (`GB/s`) | `noRFO` DRAM (`B/B`) | **`noRFO` Roofline** | `withRFO` DRAM (`B/B`) | **`withRFO` Roofline** |
|---:|---|---:|:---:|---:|---:|---:|---:|---:|
| **`t = 4`** | `W3 M3a (1M)` | `19.1 / 35.3M` | EVICT | `4.67` | `1.60` | `4.67 GB/s` | `2.83` | `4.67 GB/s` |
| `t = 4` | `W5 HT noMS (1M)` | `19.1 / 35.3M` | EVICT | `5.45` | `1.60` | `5.45 GB/s` | `2.83` | `5.45 GB/s` |
| `t = 4` | **`Palette in-pl (1M)`** | `26.4 / 39.6M` | EVICT | **`7.46`** | `3.06` | **`7.46 GB/s`** | `4.07` | **`7.46 GB/s`** |
| `t = 4` | `Palette in-pl (256K)` | `6.6 / 9.9M` | **L3** | `6.25` | `0.15` | `6.25 GB/s` | `0.15` | `6.25 GB/s` |
| **`t = 8`** | `W3 M3a (1M)` | `25.1 / 67.7M` | EVICT | `9.35` | `1.60` | `9.35 GB/s` | `2.83` | `9.35 GB/s` |
| `t = 8` | `W5 HT noMS (1M)` | `25.1 / 67.7M` | EVICT | `10.91` | `1.60` | `10.91 GB/s` | `2.83` | `10.91 GB/s` |
| `t = 8` | `Palette in-pl (1M)` | **`52.8 / 66.0M`** | **EVICT** | `14.92` | `3.06` | `11.44 GB/s` *(DRAM!)* | **`4.07`** | **`8.59 GB/s` (`-21%` vs W5!)** |
| `t = 8` | `Palette 64K-sink (1M)` | `52.8 / 66.0M` | EVICT | `14.92` | `2.12` | **`14.92 GB/s`** | `3.13` | `11.17 GB/s` |
| `t = 8` | **`Palette in-pl (256K)`** | **`13.2 / 16.5M`** | **L3 FIT!** | **`12.50`** | **`0.15`** | **`12.50 GB/s`** | **`0.15`** | **`12.50 GB/s` (`+15%` vs W5, `+46%` vs `1M`!)** |
| `t = 8` | `SF-TOK+M3a (1M)` | `25.1 / 67.7M` | EVICT | `12.49` | `1.60` | `12.49 GB/s` | `2.83` | `12.38 GB/s` |
| **`t = 10`** | `W3 M3a (1M)` | `28.1 / 83.8M` | EVICT | `11.69` | `1.60` | `11.69 GB/s` | `2.83` | `11.69 GB/s` |
| `t = 10` | `W5 HT noMS (1M)` | `28.1 / 83.8M` | EVICT | `13.63` | `1.60` | `13.63 GB/s` | `2.83` | `12.38 GB/s` |
| `t = 10` | `Palette in-pl (1M)` | **`66.0 / 79.2M`** | **EVICT** | `18.65` | `3.06` | **`11.44 GB/s` (`-16%` vs W5!)** | **`4.07`** | **`8.59 GB/s` (`-31%` vs W5!)** |
| `t = 10` | `Palette 64K-sink (1M)` | `66.0 / 79.2M` | EVICT | `18.65` | `2.12` | **`16.52 GB/s`** | `3.13` | `11.17 GB/s` |
| `t = 10` | **`Palette in-pl (256K)`** | **`16.5 / 19.8M`** | **L3/PART** | **`15.63`** | **`0.48`** | **`15.63 GB/s`** | **`0.60`** | **`15.63 GB/s` (`+26%` vs W5, `+82%` vs `1M`!)** |
| `t = 10` | `SF-TOK+M3a (1M)` | `28.1 / 83.8M` | EVICT | `15.61` | `1.60` | `15.61 GB/s` | `2.83` | `12.38 GB/s` |
| **`t = 20`** | `W5 HT noMS (1M)` | `42.9 / 164.7M` | EVICT | `16.63` | `1.60` | `16.63 GB/s` | `2.83` | `12.38 GB/s` |
| `t = 20` | `Palette in-pl (1M)` | `132.0 / 145M` | EVICT | `22.75` | `3.06` | `11.44 GB/s` | `4.07` | `8.59 GB/s` |
| `t = 20` | `Palette in-pl (256K)` | `33.0 / 36.3M` | **EVICT** | `19.06` | `3.01` | `11.62 GB/s` | `4.03` | `8.68 GB/s` |
| `t = 20` | **`Palette in-pl (128K)`** | **`16.6 / 18.3M`** | **L3/PART** | **`15.47`** | **`0.25`** | **`15.47 GB/s`** | **`0.30`** | **`15.47 GB/s`** |

### Roofline Verdict (Confirming `inv5`'s Kill Condition #1 AND Providing the Exact Architectural Cure!)
- **At `t = 4`:** `Palette in-pl (1M)` is 100% CPU-bound (`7.46 GB/s` < `8.59–11.44 GB/s` DRAM wall) and beats `W5 HT` (`5.45 GB/s`) by **`+37%`** and `W3 M3a` (`4.67 GB/s`) by **`+60%`**.
- **At `t = 8..10` on `1 MiB` compressed chunks:** `inv5`'s Kill Condition #1 **FIRES HARD!** `10 × 6.6 MiB = 66 MiB >> 20 MiB` LLC forces 100% eviction of `tail_buf` between Pass 1 and Pass 2 (`3.06 B/B` `noRFO` → `11.44 GB/s`; `4.07 B/B` `withRFO` → **`8.59 GB/s`**), causing `1 MiB` in-place Palette-Direct to **LOSE to `W5 HT` (`12.38–13.63 GB/s`) and `W3 M3a` (`11.69 GB/s`) by `-16% to -31%`**!
- **THE EXACT CURE (`256 KiB` chunks at `t = 8..10`, or `64 KiB` stream-resolve-to-sink!):**
  - At **`256 KiB` chunks** (`1.65 MiB` raw/chunk), `10 × 1.65 MiB = 16.5 MiB < 17.5 MiB` usable LLC! Palette coverage remains **`91.0%`**, DRAM collapses from `4.07 → 0.15–0.60 B/B`, and `Palette in-pl (256K)` hits **`15.63 GB/s`** at `10T` (**`+26%` over `W5`/`SF-TOK`**, **`+34%` over `W3 M3a`**, **`+82%` over `1 MiB` Palette**!).
  - Alternatively, if `1 MiB` chunks are mandated, resolving Pass 2 into a `64 KiB` L2 sink buffer (never dirtying `tail_buf`) cuts DRAM by `-1.0 B/B` (`4.07 → 3.13 B/B` RFO; `3.06 → 2.12 B/B` noRFO → `11.17–16.52 GB/s`). Note that `512 KiB` chunks (`33 MiB` at `10T`) STILL evict LLC — only `chunk_raw <= LLC / t` cures the wall!

---

## Section 4: Probe 3 — `SF-TOK` Work-Span Critical-Path Discrete-Event DAG Attack

**Methodology:** Faithful Python port of [`critpath.rs`](file:///home/antigravity/lmmx/upigz/research/perf_interface/projectors/src/critpath.rs)'s discrete-event list scheduler (`probes_2_3_4_models.py`), using identical priority rules (`Finder → CrcCommit → Window → Pass2(RingFree) → Pass2(Bridge) → Pass1`), `cap = t + 2`, `coh_ns_per_line = 40 ns` (`512` lines = `20.5 µs` per 32 KiB window handoff), `lock_us = 1.5 µs`, `spawn_us = 45 µs`, `physical_cores = 10`, `smt_gain = 1.22`, and `inv4`'s exact measured real-chunk timings (`inv4_json`: `direct=1.07, m3a_p1=1.13, p2=0.33, sf_p1=0.79, pal_p1=1.01, pal_p2=0.27 ns/B`) plus i9-Ir scaling (`i9_ir_json`) and a high-match ratio stream (`w_2 = 0.45`).

### Theorem 3 Omission Exposed in [`inv4/PROPOSAL.md`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/PROPOSAL.md#L148-L153)
`inv4`'s Brent formula $T_p(t, f) \le \max\!\left(\frac{W_\Phi - f\Delta}{t},\; f W_2\right)$ assumes `Pass 2` of `RingFreeTok` chunks starts at $t = 0$ ($N \to \infty$). On **finite-$N$ files**, Chunk 1's Pass 2 **cannot start until `DirectC0` finishes** ($T_0 = W_{\text{dir}}$), so the true finite-$N$ span is:
$$\text{Span}(N, f) = W_{\text{dir}} + (N - 1) f W_2 + W_2 + O(f N \cdot t_{\text{coh}})$$
Because $W_{\text{dir}}$ sits on the critical path unamortized by $t$, `inv4`'s asymptotic $f^*(t)$ **over-assigns `RingFreeTok` chunks** at high $t$ and small/medium $N$, turning `SF-TOK` **span-bound**!

### Table 3: Discrete-Event `critpath.rs` DAG Simulation (`t = 4, 8, 10, 20`)

| Scenario (`N` chunks) | `t` | `inv4` `f*` (`rf/N`) | `W5_HT_C0` Wall | `SF-TOK` Wall | **`SF-TOK / W5`** | `PalDir` Wall | `SF-TOK` EffPar | `SF-TOK` Critical Path (`P1 / P2 / Wait` ms) |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **`N = 4`** (`cg_wd-16 1M`) | `4..20` | `0.88..0.21` (`1/4`) | `6.31 ms` | `6.31 ms` | **`1.000×` (0%)** | `5.79 ms` | `3.44×` | `4.7 / 1.4 / 0.0` |
| **`N = 10`** (`wd-64 1M` unif) | `4` | `0.88` (`6/10`) | `24.32 ms` | `21.72 ms` | **`1.120×`** | `21.57 ms` | `3.65×` | `7.3 / 2.1 / 12.1` |
| `N = 10` (`wd-64 1M` unif) | `8` | `0.49` (`2/10`) | `16.92 ms` | `14.75 ms` | **`1.147×`** | `14.99 ms` | `5.99×` | `7.3 / 2.1 / 5.2` |
| `N = 10` (`wd-64 1M` unif) | **`10, 20`** | `0.40` (`1/10`) | `9.95 ms` | `9.95 ms` | **`1.000×` (0%)** | `9.06 ms` | `9.11×` | `7.3 / 2.1 / 0.0` *(drain guard kills interior!)* |
| **`N = 10`** (`wd-64` 2.5× tail) | `4` | `0.88` (`6/10`) | `33.53 ms` | `29.53 ms` | **`1.135×`** | `29.44 ms` | `3.22×` | `18.4 / 10.9 / 0.0` |
| `N = 10` (`wd-64` 2.5× tail) | **`8, 10, 20`** | `0.49..0.21` (`2/10`) | `23.82 ms` | `23.82 ms` | **`1.000×` (0%)** | **`20.90 ms`** | `4.36×` | `18.4 / 5.4 / 0.0` *(heavy tail dominates!)* |
| **`N = 40`** (`wd-256 1M` unif) | `4` | `0.88` (`32/40`) | `97.72 ms` | `79.02 ms` | **`1.237×`** | `86.15 ms` | `3.88×` | `7.0 / 68.6 / 2.3` *(span-tight!)* |
| `N = 40` (`wd-256 1M` unif) | `8` | `0.49` (`17/40`) | `52.00 ms` | `45.15 ms` | **`1.152×`** | `44.76 ms` | `7.54×` | `7.3 / 2.1 / 35.6` |
| `N = 40` (`wd-256 1M` unif) | `10` | `0.40` (`13/40`) | `41.12 ms` | `38.97 ms` | **`1.055×`** | **`35.72 ms`** | `8.96×` | `7.3 / 2.1 / 29.4` |
| `N = 40` (`wd-256 1M` unif) | **`20` (SMT)** | `0.21` (`5/40`) | `30.03 ms` | **`33.29 ms`** | **`0.902×` (`-9.8%`!)** | **`26.26 ms`** | `11.03×` | `8.4 / 2.1 / 22.7` ***(REGRESSES!)*** |
| **`N = 40`** (`wd-256` i9-Ir) | `4 / 8 / 10 / 20` | `0.72..0.17` | `48.4 / 25.5 / 20.3 / 14.9` | `39.7 / 23.3 / 18.9 / 15.8` | **`1.22× / 1.10× / 1.07× / 0.94×`** | `31.7 / 17.0 / 13.9 / 9.7` | `3.7..11.3×` | **Regresses `-5.6%` at `t=20`** |
| **`N = 40`** (`5×` skew on `k=1`) | `4 / 8 / 10 / 20` | `0.88..0.21` | `124.7 / 79.3 / 69.9 / 56.7` | `104.0 / 72.0 / 63.6 / 56.3` | **`1.20× / 1.10× / 1.10× / 1.01×`** | `109.8 / 69.9 / 61.5 / 49.9` | `3.2..7.0×` | `25.7 / 77.2 / 0.0` (heavy `k=1` serializes P2!) |
| **`N = 40`** (high-`P2` `w_2=0.45`) | **`4 / 8 / 10 / 20`** | static JSON `f*` | `80.8 / 43.5 / 36.0 / 27.1` | **`120.7 / 67.3 / 53.1 / 32.2`** | **`0.67× / 0.65× / 0.68× / 0.84×`** | **`66.9 / 35.9 / 28.3 / 20.7`** | `2.2..9.4×` | **`P2 = 114.4 ms` — `-35%` CLIFF!** |

### Key Critical-Path Findings on `SF-TOK`
1. **Genuine win in `fresh` mode at `t = 4..10`, `N >= 10`:** Delivers **`1.12–1.24×`** at `t = 4`, **`1.10–1.15×`** at `t = 8`, and **`1.06–1.07×`** at `t = 10` (`N = 40`) with **zero `F9` double-write** and **zero alphabet restrictions**.
2. **Real SMT (`t = 20`) regression (`0.902×`–`0.944×`):** At `t = 20` (`eff_cores = 12.2`), `SF-TOK` slows down by **`-5.6% to -9.8%`** because SMT slows down the serial `RingFreeTok` Pass-2 chain (`1.64×` per-thread slowdown under `1.22` SMT scaling!) AND `W_dir` eats into the span budget.
3. **Mandatory Guardrails:** (a) Replace `inv4`'s `f*(t)` with $f^*(N, t) = \max\!\left(0, \min\!\left(1, \frac{W_\Phi - \frac{t}{N-1} W_{\text{dir}}}{t W_2 + \Delta}\right)\right)$; (b) disable interior `RingFreeTok` at `t > 10` or `N <= t + 2` (keep last-chunk `RingFreeTok` unconditionally); (c) **mandatory online `w_2` EMA guard** to kill the `-35%` high-match-ratio cliff (`0.646×`).

---

## Section 5: Probe 4 — `DIOP-IBP` Fresh Mode Shift, Ratio-Skew & Cut-Bridge Audit

**Methodology:** Isolated Cachegrind (`--cache-sim=yes --branch-sim=yes`, `8 MiB` buffer = `131,072` cache lines) + 11-round native benchmark ([`probe4_diop.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes/src/bin/probe4_diop.rs)), PLUS exact `N = 16` (`64 MiB` fresh, `t = 4, 8`) placement/spill/cut-bridge/DRAM simulation (`probes_2_3_4_models.py`).

### Table 4A: Probe 4 Isolated Cachegrind & Native Audit of `DIOP-IBP` Shift Kernels (`8 MiB`, incl. 64 KiB CRC)

| Kernel (`8 MiB` shift inside single `&mut [u8]`) | CG `Ir/B` | `Dr/B` / `Dw/B` | `D1mr` (`÷131K`) | `D1mw` (`÷131K`) | `Bcm` | Native `GB/s` | Diagnosis |
|---|---:|---:|---:|---:|---:|---:|---|
| `copy_left_10pct` / `copy_right_10pct` / `copy_right_50pct` | **`0.094`** | `0.031 / 0.031` | `131K` (`1.00×`) | `131K` (`1.00×`) | `83–95` | `11.4–14.6` | `inv2`'s `0.35 Ir/B` bound was conservative. |
| `lut256_left_10pct` *(naive single `&mut [u8]`)* | **`10.308`** | `2.440 / 1.003` | `265K` (`2.03×`) | `132K` (`1.01×`) | `352` | `2.14` | **3.05× higher `Ir/B` than `inv2`'s disjoint-slice `3.375 Ir/B` probe!** |
| `lut256_right_10pct` *(naive single `&mut [u8]`)* | **`10.454`** | `2.441 / 1.004` | `266K` (`2.03×`) | `132K` (`1.01×`) | `868` | `2.12` | 64 KiB stripe overflows 32 KiB L1D (`2.03× D1mr`)! |
| **`lut256_right_16B`** *(clamped reverse, `shift=16B`)* | **`234.781`** | `7.594 / 2.938` | `131K` | `21` | **`5,311,967`** | **`0.044`** | **90× COLLAPSE** (`524K` `crcCombine` calls)! Unclamped (`inv2` spec) **CORRUPTS DATA**! |
| `lut256_split_left` *(safe `split_at_mut`, `|shift|>=64K`)* | `3.681` | `2.063 / 1.008` | `264K` (`2.01×`) | `132K` (`1.01×`) | `367` | `3.92` | `3.383` net + `0.298` CRC; still `2.01× D1mr` at 64 KiB! |
| `lut256_scratch_16B` *(safe `64K` scratch, `|shift|<64K`)* | **`4.702`** | `3.063 / 2.008` | **`396K` (`3.02×`)** | **`264K` (`2.01×`)** | `1,048` | `3.27` | Required on **common-case** small shifts (`0 < |U_k - G_k| < 64K`): **`+1.02 Ir/B`**, **`3.02× D1mr`**! |
| `tier16_left_10pct` / `tier16_right_10pct` | `1.955 / 1.976` | `0.688 / 0.031` | `266K` (`2.03×`) | `131K` (`1.00×`) | `352 / 883` | `3.99 / 3.86` | `1.66` net vs `inv2`'s disjoint `0.969` (`+71% Ir/B`). |
| **`tier16_right_16B`** *(clamped reverse, `shift=16B`)* | **`120.872`** | `5.645 / 1.813` | `131K` | `15` | **`5,616,334`** | **`0.092`** | Same `0 < shift < 64K` cliff! |

### Table 4B: `DIOP-IBP` Ratio-Skew & Cut-Bridge Scaling Disaster (`64 MiB` Fresh, `N = 16`, `t = 4, 8`)

| Compression Ratio Skew Profile | `t` | `InOut%` | `Spill%` | **`Cut-Bridges%`** | `Self-Overlap%` | **`Cold Writes B/B`** | **`64 MiB DRAM B/B`** | Extra Shift `Ir/B` | vs `W3 M3a` / `SF-TOK` (`1.23` cold / `2.83` DRAM) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `uniform_0pct` (0% skew) | `4 / 8` | `100.0%` | `0.0%` | `0.0%` | `100.0%` | `1.015` | `3.07` | `+0.000` | Already `> W3` DRAM (`3.07` vs `2.83`) on `>20M` files! |
| `drift_10pct` (±10% drift) | `4` | `95.0%` | `5.0%` | `10.0%` | `55.0%` | `1.165` | **`4.19`** | `+0.239` | **`+48%` MORE DRAM** than `SF-TOK`/`W3`! |
| `drift_10pct` (±10% drift) | `8` | `95.0%` | `5.0%` | **`20.0%`** | `55.0%` | `1.265` | **`4.39`** | `+0.274` | Exceeds `W3` cold writes AND **`+55%` DRAM**! |
| `skew_50pct` (±50% skew) | `4` | `75.0%` | `25.0%` | **`50.0%`** | `9.4%` | **`1.765`** | **`4.91`** | `+0.444` | Worse than `W5 F9` (`1.77` vs `1.23` cold)! |
| `skew_50pct` (±50% skew) | **`8`** | `75.0%` | `25.0%` | **`100.0%`!!** | `9.4%` | **`2.265`** | **`5.91`** | `+0.619` | **WORSE THAN M0 (`5.66 B/B`)!** |
| `bimodal_10to1` (mixed tar) | `4` | `59.1%` | `40.9%` | **`81.8%`** | `8.5%` | **`2.242`** | **`5.80`** | `+0.627` | **WORSE THAN M0!** |
| `bimodal_10to1` (mixed tar) | **`8`** | `59.1%` | `40.9%` | **`163.6%`!!** | `8.5%` | **`3.060`** | **`7.43`** | `+0.914` | **CATASTROPHIC (`O(t · skew)` overlap copies file `1.64×`!)** |

**Why `DIOP-IBP` MUST BE KILLED:** `inv2` only tested `DIOP-IBP` at `t = 4` on tiny homogeneous `8–16 MiB` calibration files (`<= 20 MiB` LLC) where `|G - U|` stayed small (`2–7%`). On any realistic `>= 64 MiB` `fresh` file at `t = 8`: (1) Pass 1 writes `out` (`1.0 B/B`, evicted from LLC) and Pass 2 reads + shifts `out` (`+3.0 B/B`), pushing **`4.19–4.39 B/B` DRAM even at mild `±10%` drift** (hitting an `8.0 GB/s` DDR4 wall at `8–10T` vs `SF-TOK`'s `12.4 GB/s`!); (2) `P - 1` cut-bridges overlap under macro-skew, scaling as **`O(t · skew)`** (`100%–163.6%` of the entire file copied into cut-bridges at `t = 8`!); and (3) `inv2`'s own right-shift spec silently corrupts data on `0 < U_k - G_k < 64 KiB` unless mitigated by a `4.70 Ir/B`, `3.02× D1mr` scratch copy.

---

## Section 6: Audit of Secondary `fresh` Proposals (`Adaptive TailPhi` & `FD-PR`)

1. **`Adaptive TailPhi` (`inv3`, Mechanism 2) — `KILL`:**
   - Strictly dominated on `fresh` by `SF-TOK` + `DirectC0-in-out`: on `cg_wd-16 1024K`, `-6.6%` (`10.98 Ir/B`) vs `SF-TOK`'s `-30%+`; on `cg_binary-8 1024K`, `-13.9%` (`24.99`) vs `SF-TOK`'s `-31%` / `FD-PR-Adapt`'s `-41.6%`; on `cg_source-8 512K`, **`+2.7%` regression** (`14.30 Ir/B`) vs `SF-TOK`'s `-28%`.
   - **Direct conflict with LLC sweet spot:** Regresses **`+6.3%`** on `cg_wd-16 256K` (`11.76 → 12.50 Ir/B`), precisely the chunk size required at `8–10T` to stay inside 20 MiB LLC!
   - Relies on unmeasured provisional Pass-1 credit (`0.90 × ring_384k`) and unmeasured `12 Ir/anchor` without integrated Huffman register-pressure verification.

2. **`FD-PR` (`inv5`, Mechanism 2) — `KILL` (salvage `DirectC0-in-out` + `FD-PR-Adapt`):**
   - **Exposed `DirectC0` Masking:** On `cg_wd-16 1024K` (`C0 = 46.8%`) and `cg_source-8 1024K` (`C0 = 76.6%`), `DirectC0-in-out` alone explains `> 90%` of `FD-PR`'s `-24.3% / -39.2%` gain. Where `C0` is small (`128K` chunks), `FD-PR` yields only **`-3.2%`** on `cg_wd-16 128K` and **regresses `+2.1%` / `+1.9%`** on `cg_source-8 128K` / `cg_binary-8 128K` — reproducing `inv1`'s exact self-kill of `RP8` (`-2.4%` to `+1.7%`).
   - **Phantom `SS = 33%` Frontier-Direct Claim:** In a work-stealing `cap = t + 2` pipeline (`pipeline.rs`), `commit_queue` stays continuously populated (`len >= t - 1`) after Chunk 0, so `commit_queue.is_empty()` fires **`0%` of the time** mid-stream unless workers are stalled behind explicit wave barriers (losing `15–25%` parallelism).
   - **Salvageable components:** (a) bomb-safe `ISIZE` `DirectC0-in-out`; (b) `FD-PR-Adapt`'s `m == 0 && tok_density >= 0.45` extinct-binary crossover (`-41.6%` on `cg_binary-8 1024K fresh` with `1.70 < 1.76 B/B` writes); (c) `TokenSlabVec` pending isolated zero-spill probe.

---

## Section 7: Recommended Wave 6 Unified Architecture (Post-Audit Synthesis)

Combining ONLY the mechanisms that survived adversarial audit under their mandatory conditions yields a strictly Pareto-dominant safe-Rust (`#![forbid(unsafe_code)]`) Wave 6 architecture:
1. **Shared Foundation (All Modes):**
   - Replace W5's bloated `body_direct_u8` with `clean_slice` (`direct_1t::body_u8`-style slice loop, CRC outside `'fast`, `PAL_COLL = 1 << 12` returning `BodyExit::PalColl(u8)` → `-0.79 to -2.06 Ir/B` free speedup + `< 0.001 Ir/B` collision trap).
   - Eliminate W5's stream `memset` bug via `calloc`-once warm pools (`-1.08 to -1.59 Ir/B`, `-74% DLmw`) and fix W5's `384 KiB` ring to true `192 KiB` L2-resident (`98,304 u16`).
2. **`stream` Mode (`t >= 3`):** **Palette-Direct-`u8`** (`K <= 128`, `16 KiB` L1-hot fused SIMD/LUT + `crc32fast`, decoupled `64 KiB` census, thrash-guarded collision handler) with **LLC-aware chunk/sink discipline**: use `256 KiB` chunks when `t >= 8` on high-ratio streams (keeping `t × chunk_raw <= 17.5 MiB` L3 → `15.63 GB/s` at `10T`) OR `64 KiB` stream-resolve-to-sink when `chunk_raw > LLC / t`.
3. **`fresh` Mode (`t >= 3`):** **`DirectC0-in-out`** (`ISIZE` bomb-safe `calloc` prealloc) + **`SF-TOK`** with exact finite-`N` `f*(N, t)`, `t <= 10` interior clamp, and online `w_2` EMA guard (100% `F9`-free, `2.5–2.8 B/B` DRAM, all alphabets, all chunk sizes) + **`m == 0 && tok_density >= 0.45` extinct-binary crossover** (`FD-PR-Adapt`, cutting `cg_binary-8 fresh` by `-41.6%` with `< W3` cold writes).

---

## Reproducible Audit Artifacts (`research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/`)
- [`reconcile_cfar.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/reconcile_cfar.py) — Forensic 5-inventor CFAR v2 waterfall & Step-0 bias audit.
- [`probes/src/bin/probe1_pal_coll.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes/src/bin/probe1_pal_coll.rs) — Real W5 `body_direct_u8` vs `PAL_COLL` vs `clean_slice` Cachegrind/native/`objdump` probe.
- [`probes/src/bin/probe4_diop.rs`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes/src/bin/probe4_diop.rs) — Safe-Rust single-slice `DIOP-IBP` shift, `copy_within`, `split_at_mut`, and 16B right-shift cliff probe.
- [`run_cg_probes.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/run_cg_probes.py) → [`probe_cg_results.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probe_cg_results.json) — Exact CFAR v2 Cachegrind raw telemetry.
- [`probes_2_3_4_models.py`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes_2_3_4_models.py) → [`probes_2_3_4_results.json`](file:///home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling/probes_2_3_4_results.json) — 20 MiB LLC roofline, `critpath.rs` `SF-TOK` discrete-event DAG simulator, and `DIOP-IBP` ratio-skew DRAM model.
