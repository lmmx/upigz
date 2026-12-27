# Peer W6-1 Audit: Wave 6 Calibration-Only Mechanism Pricing & Rejection

- **Auditor:** Peer W6-1 (`Mechanism Pricing & Rejection Auditor`)
- **Mode:** Independent READ-ONLY audit of code, scripts, and calibration evidence prior to any held-out validation corpus access.
- **Baselines:**
  - `stream`: `w5_highthread` (`cc8d2643`, `EXT=true, L2=true, DIRECT_C0=false, R384KW5Bug`)
  - `fresh`: **retained W3 `m3a_lin_composed`** (`R192K`, `FixedCaller`, `EXT=false`)
  - Reference model & hardware residuals: [frozen_primitive_prices_v2.json](file:///home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json), [RECONCILIATION.md](file:///home/antigravity/lmmx/upigz/research/perf_interface/RECONCILIATION.md) (physical W3 `832366c2` i9-10900K readout, **no refit**).
- **Evidence Audited:** [cp2_calibration_pricing.json](file:///home/antigravity/lmmx/upigz/research/w6_candidate/evidence/cp2_calibration_pricing.json) (`139` Cachegrind pairs, `504` sequential `wait4` rows, `36` `--repeat 5` rows, `16` low-thread parity rows).

---

## 1. Leakage & Hygiene Audit

| Check | Status | Verified Details |
|---|---|---|
| `validation_v1_touched` | **PASS (`false`)** | Confirmed in JSON payload and row corpus sets. |
| `validation_v2_touched` | **PASS (`false`)** | Confirmed in JSON payload and row corpus sets. |
| Double leakage guard in [price_w6_mechanisms.py](file:///home/antigravity/lmmx/upigz/research/w6_candidate/scripts/price_w6_mechanisms.py#L97-L123) | **PASS** | Independently re-executed `build_leakage_guard()` against both `corpus_split.json` and `corpus_split_v2.json`: blocks all **25** validation/heldout names (`12` v1 + `13` v2) and all **25** `gz_sha256` digests. Every `calibration_sha256` entry matches its `calibration` entry in `corpus_split.json` with **0 collisions**. |
| Calibration-only inputs | **PASS** | `cachegrind_rows`: `cg_wd-16`, `cg_source-8`, `cg_binary-8`, `synth_stored_3m`, `synth_multimember_2m`, `synth_dyn_16m`. `wait4_rows` adds `cal_wd-2`, `source-small`. `repeat5_rows`: `cg_wd-16`, `synth_dyn_16m`, `synth_multimember_2m`. `lowthread_parity_rows`: `cg_wd-16`, `source-small`. Zero validation files referenced. |
| `#![forbid(unsafe_code)]` | **PASS** | Declared at crate roots [lib.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/lib.rs#L1) and [main.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/main.rs#L1) (covering all submodules). Regex scan across all 9 files in `src/` found **0** `unsafe` code tokens. |
| Zero corpus sniffing in `src/` | **PASS** | Word-boundary scan found **0** corpus-name, MIME, magic-heuristic, or compression-ratio dispatch checks in library modules (`dispatch.rs` depends strictly on `(compressed_bytes, threads, caller_chunk_bytes, is_fresh)`). Only `cmd_verify` in [main.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/main.rs#L445-L451) lists the 5 calibration filenames. Note: `#[cfg(test)]` in [dispatch.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/dispatch.rs#L106-L115) contains harmless comments citing calibration/reference sizes. |
| `l2_copy.rs` bounds safety | **PASS** | In [`copy_long_ge32_u8_l2`](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/l2_copy.rs#L96-L110) and [`copy_long_ge16_u16_l2`](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/l2_copy.rs#L222-L236), `len > 32` (`u8`) / `len > 16` (`u16`) is guarded by callers and `dest.get_mut(..len)` / `hist.get(s..s + len)` eliminate per-iteration bounds checks without panics (`COPY_WIN = 288 >= 258`). |

### Low-Thread (`t=1, 2`) Parity (`w6_candidate` vs `w5_candidate`)

| Corpus | Mode | `t` | `dIr` | `dDLmr_20M` | `dDLmw_20M` | `dBcm` | Assessment |
|---|---|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | `fresh` | 1 | `+147 (+0.0002%)` | `+4` | `-1` | `+17` | Exact (`check_bounds` only) |
| `cg_wd-16` | `fresh` | 2 | `+149 (+0.0001%)` | `+5` | **`+10,884 (+2.67%)`** | `+49` | Note below |
| `cg_wd-16` | `stream` | 1 | `+153 (+0.0002%)` | `+2` | `-1` | `+16` | Exact (`check_bounds` only) |
| `cg_wd-16` | `stream` | 2 | `+302 (+0.0002%)` | `+3` | `-1` | `+122` | Exact (`check_bounds` only) |
| `source-small` | `fresh` | 1 | `+147 (+0.0016%)` | `+3` | `0` | `+18` | Exact (`check_bounds` only) |
| `source-small` | `fresh` | 2 | `+146 (+0.0015%)` | `+3` | `0` | `+19` | Exact (`check_bounds` only) |
| `source-small` | `stream` | 1 | `+167 (+0.0017%)` | `+2` | `-1` | `+15` | Exact (`check_bounds` only) |
| `source-small` | `stream` | 2 | `+151 (+0.0015%)` | `+2` | `-1` | `+14` | Exact (`check_bounds` only) |

> **Finding:** Every `t=1,2` call routes identically to `W5Direct1t` / `W5SplitDirect2t` after [`check_bounds`](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/lib.rs#L145-L158) (`+146–167 Ir` = `parse_header_bounded` header check). The lone `DLmw_20M` delta (`+10,884` on `cg_wd-16 fresh t=2`) occurs on an identical code path (`dIr = +149`, `0.0001%`), consistent with 2-thread cache-line/interleaving variance under Valgrind.

---

## 2. Per-Mechanism Pricing Table & Explicit Verdicts

| Mechanism | Primary Mode | Verdict | Core Evidence Summary (CG vs baseline; native `wait4` median wall/ctxsw) |
|---|---|---|---|
| **`W6-M1`** (`R192K` ring + `copy_long_ge32_u8_l2`) | `stream` & `fresh` | **`KEEP`** | Massive L2 writeback reduction: `DLmw_256K` **`-24.43%`** (`cg_wd-16 t=4`), **`-23.00%`** (`t=10`), **`-12.31%`** (`cg_source-8`), **`-27.65%`** (`synth_dyn_16m t=10`); `fresh` drops `DLmw_256K` from W5's `+83%–99%` back to W3 parity. Tradeoff: **2.51× more rewinds** raise `Ir +3.0%–4.2%`, `DLmr_256K +4.7%–8.8%`, `D1mr_256K +9.0%–14.9%`. |
| **`W6-M2`** (split CVs, `notify_one`, worker cap, fused scope) | `stream` | **`KEEP`** | Unconditional win: `notify_all` `10–11 → 1`, `cv_waits/wakes` `51/84 → 5/5` (`cg_wd-16 t=10`), `ctxsw` **`-55% to -97%`**, `wall` **`-5.6% to -24.3%`** at `t=10,20`, `Ir` neutral (`-1.1% to +0.2%` on real cal corpora). Needs one small multi-member cap tweak (`ADJUST` note below). |
| **`W6-M2c`** (persistent epoch worker pool) | `stream` | **`ADJUST`** (conditional `KEEP` for multi-member / reused pool; not 1-call single-member default) | Cuts `synth_multimember_2m` wall **`-18.9%` (`r1`) / `-27.7%` (`r5`)** at `t=4`, **`-38.9%` / `-53.3%`** at `t=10`, **`-53.9%` / `-68.4%`** at `t=20` (`drop_us = 0.44–1.74 ms`). On single-member `cg_wd-16` / `synth_dyn_16m`, wall is neutral (`r1: -1.2% to +5.3%`, `r5: -2.9% to +6.9%`), `r5 ctxsw` drops **`-24% to -31%`**, `drop_us` adds `+0.2–0.6 ms`. |
| **`W6-M3a`** (`AdaptiveW6` chunk sizing) | `stream` / `fresh` | **`ADJUST`** (`REJECT` on `fresh`; restrict on `stream`) | **`fresh`:** regresses `synth_dyn_16m t=10` (`Ir +3.38%`, `DLmw_256K +9.00%`, `Bcm +13.18%`, `wall +14.20%`, `ctxsw +26.74%`; `t=20 ctxsw +95.59%`). **`stream`:** helps under-saturated `cg_wd-16 t=4` (`wall -26.29%`), but over-splits `cg_binary-8` (`Ir +19.95%`, `Bcm +22.31%`, `t=20 wall +12.00%`), `synth_stored_3m` (`Ir +41.96%`, `Bcm +102.65%` w/ `b16k`), and `synth_dyn_16m r5 t=10` (`w6_candidate +9.96%` vs `w6_m2 -3.97%`). |
| **`W6-M3b`** (`FixedQuarter256k`) | `stream` & `fresh` | **`REJECT`** | Catastrophic blowup: `synth_multimember_2m fresh` (`+2,653.6% Ir`, `+51,890.4% Bcm`, `+1,694.0% wall`, `+5,100% ctxsw`); `synth_stored_3m stream` (`+115.4% Ir`, `+307.6% Bcm`, `+110% ctxsw`); `cg_binary-8 stream` (`+48.5% Ir`, `+65.3% Bcm`, `t=20 wall +34.9%`). Confirms `832366c2` `d1-quarter-chunks` regression. |
| **`W6-M4`** (SWAR stored-block detector, `dyn_budget_bytes`) | `stream` & `fresh` | **`KEEP` + `ADJUST` (`dyn_budget_bytes = 0`)** | Relative to `b16k`, **`b0`** cuts `synth_stored_3m` by **`-19.79% Ir`, `-68.71% Bcm`, `-30.20% finder_us` (CG)** while costing only **`+0.07% to +0.55% Ir`** (`±0.04% Bcm`) on dynamic corpora. Strictly dominates `b4k` on stored blocks (`-19.79%` vs `-14.85% Ir`) and `synth_multimember_2m` (`+0.07%` vs `+0.65% Ir`). |
| **`W6-M5`** (zero-copy `DirectDecoder` Chunk 0) | `stream` | **`KEEP`** | Strong end-to-end win on `stream`: `cg_wd-16 t=4`: **`-8.33% Ir`, `-11.99% DLmw_256K`, `-30.83% DLmw_20M`, `-8.82% ctxsw`, `-15.83% wall`**; `cg_source-8 t=4`: **`-19.32% Ir`, `-26.85% DLmw_256K`, `-52.99% DLmw_20M`, `-29.04% wall`**; `synth_multimember_2m t=4`: **`-24.57% Ir`, `-31.51% DLmw_256K`, `-35.77% ctxsw`, `-8.03% wall`**. |
| **`W6-M6a`** (same-worker Pass-1 → Pass-2 L2 affinity) | `stream` | **`REJECT`** | Zero consistent L2 or wall gain even at `3/4`–`16/16` affinity hits (`DLmr_256K -0.12% to +19.30%`, `DLmw_256K -0.49% to +15.39%`, `wall -4.07% to +15.25%`). Uncompressed 1 MiB chunk working sets exceed 256 KiB L2. |
| **`W6-M6b`** (LPT descending ordering in `fresh`) | `fresh` | **`REJECT`** | Noise vs `w6_m1` (`dIr -0.18% to +0.10%`, `dDLmr_256K -1.64% to +1.55%`); regresses vs retained W3 `fresh` (`Ir +1.8% to +4.7%`, `DLmr_256K +16% to +21%`, `Bcm +3.1% to +10.0%` on dynamic corpora). |
| **`W6-M7`** (flat-window single-queue `fresh` engine) | `fresh` | **`REJECT`** | Regresses vs retained W3 `fresh` across dynamic & multi-member corpora (`Ir +2.0% to +13.6%`, `DLmr_256K +17.3% to +84.0%`, `ctxsw +11% to +165%`, `wall +1.9% to +23.9%`) and vs `w6_m1` on `synth_multimember_2m` (`DLmr_256K +39.44%`, `DLmw_20M +33.89%`, `ctxsw +100%`). |

---

### Detailed Per-Mechanism Evidence

#### 2.1 `W6-M1`: Exact 192 KiB `RingLinear` vs W5's 384 KiB + Fixed `copy_long_ge32_u8_l2` — **`KEEP`**
`R192K` (`98,304 u16` = `196,608 B`, stride `65,214`) vs `R384KW5Bug` (`196,608 u16` = `393,216 B`, stride `163,518`) increases rewind frequency by **`163,518 / 65,214 = 2.507×`**. On Intel i9-10900K (Comet Lake, **256 KiB unified L2 per physical core**), `R192K` leaves ~64 KiB headroom for Huffman tables, stack, and token tails, whereas `R384KW5Bug` overflows L2 (150%) even at 1 thread/core.

| Corpus (`stream`) | `t` | `dIr_20M` | `dD1mr_256K` | `dDLmr_256K` | `dDLmw_256K` | `dDLmr_20M` | `dDLmw_20M` | Est Extra Rewinds | `dIr / extra_rw` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 4 | `+3.01%` | `+14.23%` | `+7.17%` | **`-24.43%`** | `-3.65%` | `-11.28%` | `154.0` | `+35,117` |
| `cg_wd-16` | 10 | `+3.14%` | `+14.88%` | `+8.78%` | **`-23.00%`** | `+3.73%` | `+0.18%` | `154.0` | — |
| `cg_source-8` | 4 | `+0.05%` | `+7.25%` | `+2.78%` | **`-12.31%`** | `+1.39%` | `-2.50%` | `77.3` | `+567` |
| `cg_binary-8` | 4 | `-1.17%` | `+3.04%` | `+3.47%` | `+2.17%` | `+4.89%` | `+7.71%` | `77.3` | `-27,351` |
| `synth_stored_3m` | 4 | `+1.47%` | `+2.46%` | `-0.00%` | `+1.81%` | `+2.92%` | `-1.04%` | `29.0` | `+12,404` |
| `synth_multimember_2m` | 4 | `+2.05%` | `+19.85%` | `+15.04%` | `-2.08%` | `+5.78%` | `-0.49%` | — | — |
| `synth_dyn_16m` | 10 | `+4.22%` | `+8.99%` | `+4.73%` | **`-27.65%`** | `-2.13%` | `-1.81%` | `321.2` | `+93,862` |

- **Comparison to `frozen_primitive_prices_v2.json`:** v2 regression attributed `ir_per_ring_rewind = 538,883.5 Ir/rewind` to `w5_highthread` (collinear with buffer churn). Direct controlled ablation here measures net rewind cost at only **`+12K to +94K Ir` per extra rewind** (`+3.0%–4.2%` total `Ir`), while saving **`-23% to -28%` `DLmw_256K`** on dynamic text/JSON workloads!
- **Effect of `copy_long_ge32_u8_l2` fix:** `cg_binary-8` actually achieves **net `-1.17%` `Ir`** despite 77 extra rewinds (long non-overlapping matches benefit from `copy_from_slice`), and `cg_source-8` is flat (`+0.05%`).
- **`fresh` confirmation:** `w5_highthread` `fresh` (using `R384KW5Bug`) explodes `DLmw_256K` to `1,043.8K` (`cg_wd-16 t=4`), `534.4K` (`cg_source-8`), `665.7K` (`cg_binary-8`), `2,454.6K` (`synth_dyn_16m t=10`) vs `R192K`'s `572.5K` / `262.8K` / `516.1K` / `1,503.2K` (**`-39% to -51%` writeback reduction** vs W5).
- **Verdict: `KEEP`.** Note SMT caveat: on i9-10900K, two SMT sibling threads on one core share 256 KiB L2 (`2 × 192 KiB = 384 KiB`), so `R192K` delivers its maximum L2 benefit under physical-core concurrency (`t <= 10` / `one-a-core`, consistent with `RECONCILIATION.md` showing `d1-default-20-stream` IPC collapsing `1.37 → 0.82`).

#### 2.2 `W6-M2`: Split CVs, Targeted `notify_one()`, Worker Cap, Fused Scope — **`KEEP`**
On `cg_wd-16 t=10` (`stream`), `notify_all` drops from `11` (`w6_m1`) to **`1`**, and `cv_waits / cv_wakes` drop from **`51 / 84`** (`w6_m1`) to **`5 / 5`** (`w6_m2`). Native `wait4` (`dwall`, `dctxsw`, `spawned_max`) vs `w5_highthread`:

| Corpus (`stream`) | `t=4` | `t=10` | `t=20` |
|---|---|---|---|
| `cg_wd-16` | `-2.12%`, `-17.65%`, `sp=2` | `-5.63%`, **`-79.53%`**, `sp=2` | **`-15.32%`**, **`-92.43%`**, `sp=2` |
| `cg_source-8` | `+12.23%`, `-55.17%`, `sp=1` | `-10.59%`, **`-87.23%`**, `sp=1` | **`-14.48%`**, **`-94.49%`**, `sp=1` |
| `cg_binary-8` | `+5.01%`, `-6.78%`, `sp=3` | `-10.12%`, **`-68.59%`**, `sp=3` | `-9.69%`, **`-83.45%`**, `sp=3` |
| `source-small` | `-0.87%`, `+0.00%`, `sp=3` | `-13.99%`, **`-67.02%`**, `sp=3` | **`-17.21%`**, **`-85.71%`**, `sp=3` |
| `cal_wd-2` | `-6.14%`, `-70.59%`, `sp=1` | `-14.86%`, **`-93.33%`**, `sp=1` | **`-23.21%`**, **`-96.58%`**, `sp=1` |
| `synth_stored_3m` | `-6.77%`, `+22.50%`, `sp=3` | `-17.31%`, **`-57.76%`**, `sp=3` | **`-24.26%`**, **`-74.47%`**, `sp=3` |
| `synth_multimember_2m` | `+0.62%`, `-8.85%`, `sp=3` | `-14.31%`, `-7.96%`, `sp=9` | `-4.17%`, `-7.89%`, `sp=19` |
| `synth_dyn_16m` | `-1.24%`, `-5.26%`, `sp=3` | `-0.51%`, **`-28.23%`**, `sp=8` | `-7.03%`, **`-69.41%`**, `sp=8` |

Cachegrind `Ir` is neutral (`cg_wd-16 t=4: +0.23%`, `t=10: +0.18%`; `cg_source-8: -0.26%`; `cg_binary-8: -1.13%`; `synth_dyn_16m t=10: +1.87%`). Directly attacks the **`99,386 → 237,192` `ctxsw` wall** measured in `832366c2` `d1-default-10/20-stream`.

- **Verdict: `KEEP`.** Minor `ADJUST` recommended: in [pipeline.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/pipeline.rs#L2096), `if cfg.cap_workers && !bounded_by_cand` disables worker capping on multi-member streams, causing `synth_multimember_2m t=20` to spawn `19` threads 16 times for 128 KiB members. Cap workers per member when `provisional_body_end - body <= chunk_bytes` (even if `bounded_by_candidate == true`).

#### 2.3 `W6-M2c`: Persistent Epoch-Based Worker Pool — **`ADJUST` (conditional `KEEP`)**
Comparing `w6_m2c` directly against `w6_m2` (isolated 1-call `r1` and steady-state `--repeat 5` `r5` wall time, `ctxsw`, and `drop_us`):

| Corpus (`stream`) | `t` | `w6_m2c` vs `w6_m2` (`r1` wall) | `r5` wall (`w6_m2c` vs `w6_m2`) | `r5` `ctxsw` | `r5` `drop_us` (`m2c` vs `m2`) |
|---|---:|---:|---:|---:|---:|
| `cg_wd-16` | 4 | `+2.50%` (`29.51` vs `28.79 ms`) | `+0.33%` (`85.26` vs `84.98 ms`) | **`-27.00%`** (`73` vs `100`) | `2,108` vs `1,870 µs` |
| `cg_wd-16` | 10 | `+3.15%` (`29.25` vs `28.35 ms`) | `+6.94%` (`87.16` vs `81.50 ms`) | **`-28.12%`** (`69` vs `96`) | `2,529` vs `1,958 µs` |
| `cg_wd-16` | 20 | `-1.16%` (`28.30` vs `28.63 ms`) | `+0.53%` (`84.76` vs `84.32 ms`) | **`-31.37%`** (`70` vs `102`) | `2,699` vs `2,720 µs` |
| `synth_dyn_16m` | 4 | `-0.66%` (`45.47` vs `45.77 ms`) | `+1.29%` (`137.78` vs `136.03 ms`) | **`-26.32%`** (`140` vs `190`) | `3,124` vs `2,643 µs` |
| `synth_dyn_16m` | 10 | `+2.55%` (`57.04` vs `55.63 ms`) | `-2.86%` (`142.60` vs `146.80 ms`) | **`-23.99%`** (`434` vs `571`) | `3,639` vs `3,374 µs` |
| `synth_dyn_16m` | 20 | `+5.29%` (`57.12` vs `54.25 ms`) | `+0.25%` (`143.15` vs `142.79 ms`) | **`-27.56%`** (`410` vs `566`) | `3,952` vs `3,395 µs` |
| `synth_multimember_2m` | 4 | **`-18.90%`** (`8.89` vs `10.96 ms`) | **`-27.67%`** (`26.00` vs `35.95 ms`) | `+10.09%` (`1167` vs `1060`) | `436` vs `124 µs` |
| `synth_multimember_2m` | 10 | **`-38.89%`** (`12.58` vs `20.59 ms`) | **`-53.25%`** (`34.95` vs `74.77 ms`) | `-11.56%` (`2778` vs `3141`) | `918` vs `189 µs` |
| `synth_multimember_2m` | 20 | **`-53.87%`** (`17.23` vs `37.35 ms`) | **`-68.37%`** (`49.28` vs `155.81 ms`) | **`-29.61%`** (`5037` vs `7156`) | `1,735` vs `356 µs` |

- **Constructor/drop cost:** `drop_us` adds **`+0.24 to +1.38 ms`** for joining up to 19 persistent worker threads on teardown. On 1-call single-member invocations, `w6_m2c` does not beat `w6_m2` (`-1.2% to +5.3%`). On repeated `--repeat 5` single-member calls, it consistently cuts `ctxsw` by `-24% to -31%` while breaking even on wall time (`-2.9% to +6.9%`). On multi-member streams (`16` members), it is a massive win on **both 1-call and `--repeat 5`** (`-54%` to `-68%` at `t=20`).
- **Verdict: `ADJUST`.** Keep `W6-M2` scoped + fused as the clean 1-call single-member default; enable lazy `PersistentPool` in `W6StreamScratch` when either a stream has multiple members (after member 1 is detected) or the caller reuses `W6StreamScratch` across calls. (Also note `m2c_only()` runs `fused_scope: false` — it was not benchmarked combined with fused scope.)

#### 2.4 `W6-M3a`: Stream-Agnostic `AdaptiveW6` Chunk Sizing — **`ADJUST`**
Actual `effective_chunk_bytes` chosen by `AdaptiveW6`:
- `cg_wd-16` (`2.40 MB`): `stream` `512K` (`t=4,10,20`), `fresh` `1024K`
- `cg_binary-8` (`3.50 MB`): `stream` `512K` (`t=4,10,20`), `fresh` `1024K`
- `synth_stored_3m` (`3.15 MB`): `stream` `512K` (`t=4,10,20`), `fresh` `1024K`
- `synth_dyn_16m` (`8.86 MB`): `stream` `1024K / 432K / 384K` (`t=4,10,20`), `fresh` `1024K / 512K / 512K`
- `cg_source-8`, `source-small`, `cal_wd-2`, `synth_multimember_2m`: unchanged (`1024K`).

**`stream` (vs `w5_highthread`, `FixedCaller` 1 MiB):**
- `cg_wd-16 t=4`: `Ir +11.02%`, `DLmr_256K +18.58%`, `DLmw_256K +18.43%`, `Bcm +12.44%`, `ctxsw +67.65%`, **`wall -26.29%`** (`21.68` vs `29.41 ms`) — wins because 3 chunks couldn't saturate 4 cores.
- `cg_wd-16 t=10`: `Ir +11.22%`, `DLmr_256K +18.16%`, `DLmw_256K +18.29%`, `Bcm +12.43%`, `ctxsw +55.91%`, `wall -7.32%` (`t=20: wall -17.89%, ctxsw +11.51%`).
- `cg_binary-8 t=4`: **`Ir +19.95%`**, `DLmr_256K +23.06%`, `DLmw_256K +21.46%`, **`Bcm +22.31%`**, `ctxsw +8.47%`, **`wall +3.32%`** (`t=20: wall +12.00%, ctxsw +33.78%`) — over-splits 4 chunks → 7 chunks, paying extra finder-scan + boundary work (`67.2 Ir/B` repaired finder price in `frozen_primitive_prices_v2.json`).
- `synth_stored_3m t=4`: **`Ir +41.96%`**, **`Bcm +102.65%`**, `ctxsw +52.50%`, `wall -6.58%` (`chunks_found: 7` on `w6_m3a`, compounding `dyn_budget_bytes = 16 KiB` dynamic LUT probes at every extra boundary).
- `synth_dyn_16m t=10`: `Ir +9.52%`, `DLmr_256K +10.22%`, `DLmw_256K +6.79%`, `DLmw_20M -21.51%`, `Bcm +22.07%`, `wall +1.50%` (`t=20: wall +11.36%`). In `--repeat 5` `synth_dyn_16m`, `w6_candidate` (with `AdaptiveW6`) regressed to **`168.09 ms (+9.96%)`** vs `w6_m2` **`146.80 ms (-3.97%)`** at `t=10`!

**`fresh` (cleanly isolated on top of `w3_m3a_lin_composed` in [lib.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/lib.rs#L203-L207)):**
- `synth_dyn_16m t=10` (`1024K → 512K`): **`Ir +3.38%`**, **`DLmr_256K +7.81%`**, **`DLmw_256K +9.00%`**, **`Bcm +13.18%`**, `ctxsw +26.74%`, **`wall +14.20%`** (`55.38` vs `48.49 ms`).
- `synth_dyn_16m t=20` (`1024K → 512K`): `ctxsw +95.59%`, **`wall +10.23%`** (`57.22` vs `51.91 ms`).

- **Alignment with `832366c2` residuals:** On real i9-10900K, shrinking chunks inflated `ctxsw` by **2.09×** (`t=10`: `99,386 → 207,430`) and **1.73×** (`t=20`: `237,192 → 409,426`) and dropped IPC (`1.37 → 1.33` at `t=10`, `0.82 → 0.70` at `t=20`).
- **Verdict: `ADJUST`.** **Disable on `fresh`** (`FixedCaller`). On **`stream`**, raise `W6_ADAPTIVE_FLOOR_LARGE_GZ` from `384 KiB` to **`512 KiB`** (or `768 KiB` for `t >= 16`), and only downsize when `compressed_bytes / caller_chunk < t` so already-saturated streams like `cg_binary-8 t=4` are not over-split.

#### 2.5 `W6-M3b`: `FixedQuarter256k` — **`REJECT`**
- `synth_multimember_2m fresh t=4`: **`Ir +2,653.63%`**, `DLmr_256K +165.47%`, `DLmw_256K +86.07%`, **`Bcm +51,890.43%`**, **`wall +1,694.03%`** (`86.55` vs `4.82 ms`), **`ctxsw +5,100%`** (`t=20: wall +1,589.88%`).
- `synth_stored_3m stream t=4`: **`Ir +115.44%`**, **`Bcm +307.55%`**, `ctxsw +110.00%`, `wall +3.70%` (`t=20: wall +15.90%`).
- `cg_binary-8 stream t=4`: `Ir +48.49%`, `DLmr_256K +34.45%`, `Bcm +65.26%`, `t=20 wall +34.91%`, `fresh t=20 wall +47.59%`.
- `cg_source-8 stream t=4`: `Ir +54.77%`, `Bcm +101.62%`, `ctxsw +117.24%`.
- `synth_dyn_16m stream t=10`: `Ir +16.66%`, `Bcm +44.55%`, `ctxsw +43.15%`.
- **Verdict: `REJECT`.** Unambiguously falsified across both synthetic stress and real calibration corpora, and matches physical `832366c2` `d1-quarter-chunks` degradation.

#### 2.6 `W6-M4`: SWAR Stored-Block Detector (`dyn_budget_bytes ∈ {0, 4096, 16384}`) — **`KEEP` + `ADJUST` (`dyn_budget_bytes = 0`)**
Pure within-engine comparison (`w6_m4_b4k` and `w6_m4_b0` vs `w6_m4` `b16k`, all running `swar_finder` + `decode_stream_w6` at `t=4`):

| Corpus (`stream t=4`) | `b4k` vs `b16k` (`dIr`, `dBcm`, `df_us` CG) | `b0` vs `b16k` (`dIr`, `dBcm`, `df_us` CG) | `b0` `dDLmr_256K` | `b0` `dDLmw_256K` |
|---|---|---|---|---|
| `cg_wd-16` | `+0.28%`, `+0.01%`, `-1.63%` | `+0.37%`, `+0.00%`, `-1.46%` | `+1.70%` | `+0.05%` |
| `cg_source-8` | `+0.36%`, `-0.00%`, `+19.00%` | `+0.39%`, `-0.04%`, `-0.15%` | `-1.33%` | `-0.02%` |
| `cg_binary-8` | `+0.39%`, `+0.01%`, `+7.40%` | `+0.55%`, `+0.03%`, `-3.26%` | `+2.05%` | `-0.12%` |
| `synth_stored_3m` | **`-14.85%`**, **`-50.77%`**, **`-23.03%`** | **`-19.79%`**, **`-68.71%`**, **`-30.20%`** | `+0.21%` | `-0.26%` |
| `synth_multimember_2m` | `+0.65%`, `+0.29%`, `-10.54%` | `+0.07%`, `-0.71%`, `-3.43%` | `+0.07%` | `+0.29%` |

- Native `wait4` wall time (`vs w5_highthread`) also favors **`b0`** over `b16k` at high thread counts: `cg_wd-16 t=10` (`-1.58%` vs `+5.05%`), `cg_binary-8 t=4/10/20` (`-3.80%/+2.62%/+1.40%` vs `+6.55%/+8.12%/+5.01%`), `synth_stored_3m t=20` (`-10.42%` vs `-3.08%`).
- **Verdict: `KEEP` SWAR finder, `ADJUST` `dyn_budget_bytes` from `16384` → `0`.** Zero-cost insurance against stored-block finder penalties (and essential whenever `W6-M3a` creates more boundaries).

#### 2.7 `W6-M5`: Zero-Copy `DirectDecoder` Chunk 0 on Calling Thread — **`KEEP`**
Cachegrind deltas vs `w5_highthread` paired with **native `wait4`** `c0_us`, `wall_ms`, `ctxsw`, and `skew`:

| Corpus (`stream`) | `t` | Native `c0_us` | `dir_c0` | `dIr_20M` | `dDLmw_256K` | `dDLmw_20M` | `dctxsw` | Native `skew` | `dwall` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 4 | `6,626` | `1` | **`-8.33%`** | **`-11.99%`** | **`-30.83%`** | `-8.82%` | `1.010` | **`-15.83%`** |
| `cg_wd-16` | 10 | `10,097` | `1` | **`-8.07%`** | **`-11.46%`** | **`-26.83%`** | **`-13.39%`** | `1.032` | `-3.97%` |
| `cg_wd-16` | 20 | `7,736` | `1` | — | — | — | `-8.22%` | `1.122` | **`-12.35%`** |
| `cg_source-8` | 4 | `5,201` | `1` | **`-19.32%`** | **`-26.85%`** | **`-52.99%`** | **`-27.59%`** | `1.012` | **`-29.04%`** |
| `cg_binary-8` | 4 | `6,016` | `1` | **`-8.37%`** | **`-11.56%`** | **`-14.48%`** | `-10.17%` | `1.006` | `+2.42%` |
| `synth_stored_3m` | 4 | `390` | `1` | `-5.89%` | `-8.92%` | `-9.53%` | `-10.00%` | `1.019` | `-9.42%` |
| `synth_multimember_2m` | 4 | `1,857` | `16` | **`-24.57%`** | **`-31.51%`** | **`-17.38%`** | **`-35.77%`** | `1.991` | `-8.03%` |
| `synth_dyn_16m` | 10 | `5,043` | `1` | `-0.12%` | `-1.76%` | `+6.29%` | `+9.27%` | `1.115` | `-6.19%` |

*(Note: `c0_us` reported in Cachegrind JSON is virtualized under Valgrind; native `wait4` `c0_us` values are shown above.)*
- Eliminates `u16` ring, token stream, Pass-2 replay, and `WriteJob` buffer copy on Chunk 0. One watch item: `cg_source-8 t=4` showed `DLmr_256K +38.39%` (likely `DirectDecoder` + `c0_roll` working set; `DLmr_20M` was `-2.87%` and wall improved **`-29.04%`**), and `synth_dyn_16m t=20` was `+6.64%` wall.
- **Verdict: `KEEP`.**

#### 2.8 `W6-M6a`: Same-Worker Pass-1 → Pass-2 L2 Affinity — **`REJECT`**

| Corpus (`stream`) | `t` | `affinity_hits / kept` | `dIr_20M` | `dDLmr_256K` | `dDLmw_256K` | `dctxsw` | `dwall` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | 4 | `1 / 3` | `+0.24%` | `+2.60%` | `-0.49%` | `+32.35%` | `-1.61%` |
| `cg_wd-16` | 10 | `1 / 3` | `+0.37%` | `+5.70%` | `+0.14%` | `+10.24%` | `-1.99%` |
| `cg_source-8` | 4 | `1 / 2` | `-0.27%` | `+4.42%` | `+0.35%` | `+13.79%` | `+0.59%` |
| `cg_binary-8` | 4 | `3 / 4` | `-1.45%` | `+1.84%` | `+0.96%` | `-1.69%` | `+7.15%` |
| `synth_stored_3m` | 4 | `3 / 4` | `+1.72%` | `-0.12%` | `+1.87%` | `-2.50%` | `+15.25%` |
| `synth_multimember_2m` | 4 | `16 / 16` | `+18.56%` | `+19.30%` | `+15.39%` | `+7.69%` | `+2.90%` |
| `synth_dyn_16m` | 10 | `2 / 9` | `+1.84%` | `+3.45%` | `+0.98%` | `-3.23%` | `-4.07%` |

- Even with `3/4` to `16/16` affinity hits, **no L2 cache miss reduction** materializes because `1 MiB` compressed chunks generate multi-MiB token/output working sets far exceeding 256 KiB L2, and pinning a worker to `pending_item` adds complexity with zero measurable benefit.
- **Verdict: `REJECT`.**

#### 2.9 `W6-M6b`: LPT Descending Ordering in `fresh` — **`REJECT`**
Isolated against `w6_m1` (same `decode_fresh_w6` engine, `R192K`, `swar_finder=false`, `flat_windows=false`), `w6_m6b` is within noise on Cachegrind (`dIr`: `-0.18%` to `+0.10%`, `dDLmr_256K`: `-1.64%` to `+1.55%`, `dDLmw_256K`: `-0.34%` to `+2.37%`, `dDLmw_20M`: `-0.95%` to `+1.09%`) and inconsistent on wall (`-9.65%` on `cg_binary-8`, `+6.79%` on `cg_wd-16 t=10`, `+25.84%` on `synth_multimember_2m`). Against retained W3 `m3a_lin_composed` `fresh`, it inherits `decode_fresh_w6`'s regressions (Section 3).
- **Verdict: `REJECT`.**

#### 2.10 `W6-M7`: Flat-Window Single-Queue `fresh` Engine — **`REJECT`**
Vs `w6_m1` (`fresh`), adding `swar_finder + lpt_order + flat_windows` yields negligible change on single-member corpora (`dIr -0.13% to +0.33%`, `dDLmw_256K +0.04% to +2.46%`) while regressing `ctxsw` (`+136.84%` on `cg_wd-16 t=10`, `+100.00%` on `cg_source-8 t=4`, `+100.00%` on `synth_multimember_2m t=4`) and severely regressing `synth_multimember_2m` (`DLmr_256K +39.44%`, `DLmw_20M +33.89%`, `wall +23.99%`). Vs retained W3 `m3a_lin_composed`, see Section 3.
- **Verdict: `REJECT`.**

---

## 3. High-Thread `fresh` (`t >= 3`) Ruling

**Question:** Does `w6_candidate` `fresh` (or any combination of `W6-M1/M3a/M4/M6b/M7`) earn replacement of **retained W3 `m3a_lin_composed` `fresh`**, requiring non-regressive `DLmw`, `Ir`, and skew/`ctxsw`?

**Ruling: NO — RETAIN W3 `m3a_lin_composed` for `fresh` (`t >= 3`).**

| Corpus (`fresh`) | `t` | `w6_m7` vs W3 (`dIr`, `dDLmr_256K`, `dDLmw_256K`, `dctxsw`, `dwall`) | `w6_candidate` vs W3 (`dIr`, `dDLmr_256K`, `dDLmw_256K`, `dctxsw`, `dwall`) |
|---|---:|---|---|
| `cg_wd-16` | 4 | `+4.83%`, `+17.52%`, `+1.12%`, `+22.73%`, `+1.94%` | `+4.83%`, `+14.62%`, `-0.50%`, `+50.00%`, `+2.09%` |
| `cg_wd-16` | 10 | `+4.63%`, `+22.85%`, `-0.34%`, **`+164.71%`**, `+2.83%` | `+4.65%`, `+20.94%`, `+0.54%`, **`+152.94%`**, **`+12.33%`** |
| `cg_source-8` | 4 | `+2.11%`, `+17.34%`, `+0.47%`, `+11.11%`, `+7.93%` | *(bypassed to `Direct1t`: `-57.45%` Ir, `-24.96%` wall)* |
| `cg_binary-8` | 4 | `+2.85%`, `+19.85%`, `+1.58%`, `+53.85%`, `-4.52%` | `+3.01%`, `+18.70%`, `-0.20%`, `+11.54%`, `-6.58%` |
| `cg_binary-8` | 20 | `dwall +27.03%`, `dctxsw +153.57%` | `dwall +14.63%`, `dctxsw +142.86%` |
| `synth_dyn_16m` | 10 | `+2.01%`, `+18.43%`, `+1.67%`, `+32.56%`, `+7.01%` | **`+5.45%`**, **`+24.43%`**, **`+7.36%`**, **`+66.28%`**, **`+17.49%`** |
| `synth_dyn_16m` | 20 | `dwall +6.65%`, `dctxsw +100.00%` | `dwall +13.33%`, **`dctxsw +300.00%`** |
| `synth_multimember_2m` | 4 | **`+13.62%`**, **`+83.99%`**, **`+48.13%`**, `+100%`, **`+23.89%`** | *(bypassed to `Direct1t`: `+31.94%` Ir, `+101.06%` DLmw_256K)* |
| `synth_stored_3m` | 4 | **`-92.65%`**, `+9.79%`, `+62.21%`, `+25.93%`, **`-73.68%`** | **`-92.61%`**, `+9.74%`, `+61.06%`, `+11.11%`, **`-74.29%`** |

1. **Why W3 `m3a_lin_composed` `fresh` already matches `R192K` L2 writebacks:** W3 `fresh` already uses a 192 KiB ring (`DLmw_256K = 566.4K` on `cg_wd-16 t=4`, vs `w6_m1`'s `572.5K` and W5's buggy `1,043.8K`). So `W6-M1` adds zero L2 writeback gain over W3 `fresh`.
2. **Every dynamic and multi-member corpus fails non-regression:** `decode_fresh_w6` (`w6_m1`/`w6_m6b`/`w6_m7`/`w6_candidate`) pays `+2.0% to +5.5% Ir`, `+14.6% to +24.4% DLmr_256K`, `+11% to +300% ctxsw`, and up to `+27.0% wall` vs W3 `fresh`.
3. **Sole win is stored-block discovery:** On `synth_stored_3m`, W3's `lut_finder` collapses (`322.50M Ir`, `46.51 ms`), whereas `repaired_finder`/`swar_finder` achieves **`23.69M Ir` (`-92.7%`) and `12.24 ms` (`-73.7%`)**. Note that `W6-M3a` must remain **disabled** on `fresh` (`FixedCaller`), because enabling it regresses `synth_dyn_16m t=10/20` (`+14.2%/+10.2% wall`).
4. **Surgical recommendation:** Retain **W3 `m3a_lin_composed` `fresh` (`FixedCaller`)**; if W6 wants the stored-block safety fix on `fresh`, graft **only `W6-M4` (`swar_finder`, `dyn_budget_bytes = 0`)** onto W3's existing `fresh` engine (do **not** swap in `decode_fresh_w6` / `W6-M6b` / `W6-M7` / `W6-M3a`).

---

## 4. Proposed Final Composed `w6_candidate` Dispatch & Confounders

### Recommended Dispatch Specification

| Mode | `t = 1` | `t = 2` | `t >= 3` |
|---|---|---|---|
| **`stream`** | `W5Direct1t` *(unchanged)* | `W5SplitDirect2t` if `gz >= 1 MiB` else `W5Direct1t` *(unchanged)* | `decode_stream_w6` with **`W6-M1`** (`R192K` + fixed `copy_long_ge32_u8_l2`) + **`W6-M2`** (split CVs, `notify_one`, fused scope, worker cap extended to small `bounded_by_candidate` members) + **`W6-M4`** (SWAR finder, **`dyn_budget_bytes = 0`**) + **`W6-M5`** (zero-copy `DirectDecoder` Chunk 0) + **`ADJUST`ed `W6-M3a`** (`floor >= 512 KiB`; downsize only when `gz / caller_chunk < t`) + optional lazy **`W6-M2c`** pool for multi-member / reused-scratch callers. **Drop `W6-M6a` and `W6-M3b`.** |
| **`fresh`** | `W5Direct1t` *(unchanged)* | `W5SplitDirect2t` if `gz >= 1 MiB` else `W5Direct1t` *(unchanged)* | **Retain W3 `m3a_lin_composed` (`FixedCaller`, `R192K`)** — optionally swapping only its finder to `repaired_finder`/`swar_finder(dyn_budget_bytes = 0)` for stored-block safety. **Drop `W6-M3a`, `W6-M3b`, `W6-M6b`, `W6-M7`.** |

*(Also verify whether `synth_multimember_2m` `fresh` `Direct1t` bypass regression `+31.94% Ir / +101.06% DLmw_256K` matters for small multi-member `fresh` inputs — though `wall` was `4.99 vs 4.82 ms`.)*

### Confounders & Limitations Identified

1. **`4-vCPU` devbox vs `10C/20T` i9-10900K:** Native `wait4` timings saturate at 4 cores. `t=10` and `t=20` devbox runs over-subscribe 4 vCPUs, exaggerating lock/wake contention wins while potentially hiding physical cross-core coherence stalls (`40 ns / 196 cyc`) and SMT L2 sharing (`2 × 192 KiB > 256 KiB` per core at `t=20`).
2. **`synth_multimember_2m` bypass confounder (`794,382 B < 2 MiB`):** Because `select_path` compares `compressed_bytes < 2 * chunk_bytes` (`2,097,152 B`), **`w6_candidate` bypassed to `Direct1t`** on `synth_multimember_2m` (producing misleading `-66.1% Ir / -70.5% wall` vs `w5_highthread` on `stream` and `+31.9% Ir / +101.1% DLmw_256K` on `fresh`), whereas `w6_m1`, `w6_m2`, `w6_m2c`, `w6_m4`, `w6_m5`, `w6_m6a` all bypassed `select_path()` in [lib.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/lib.rs#L292-L308) and ran the full high-thread pipeline!
3. **`W6-M2` ablation mixes `swar_finder::scan_member_header_range`:** In Branch 2 (`fused_scope`) of [pipeline.rs](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/pipeline.rs#L1829), header scanning unconditionally calls `swar_finder::scan_member_header_range` even when `cfg.swar_finder == false`. (Block discovery still respects `cfg.swar_finder`.)
4. **`W6-M2` worker-cap gap on multi-member streams:** Line [2096](file:///home/antigravity/lmmx/upigz/research/w6_candidate/src/pipeline.rs#L2096) disables `min(n_init)` capping whenever `bounded_by_candidate == true`, causing `w6_m2` to spawn 19 threads × 16 members on `synth_multimember_2m t=20`.
5. **`W6-M2c` not tested with `fused_scope: true`:** `W6PipeConfig::m2c_only()` sets `fused_scope: false`, confounding the `w6_m2c` vs `w6_m2` delta with separate-vs-fused finder scopes.
6. **`w6_m1`/`w6_m2`/`w6_m4`/`w6_m6a` shared baseline delta vs `w5_highthread`:** All `decode_stream_w6` arms show `+2.0% to +5.5% Bcm` on `cg_wd-16`/`cg_source-8`/`cg_binary-8` and `+13%–18% Ir` on `synth_multimember_2m` relative to `w5_highthread`, reflecting minor codegen/table-builder/loop differences between `upigz_w6_candidate` and `upigz_w5_candidate`. Within-engine comparisons (`b0` vs `b16k`, `w6_m2c` vs `w6_m2`, `w6_m7` vs `w6_m6b` vs `w6_m1`) are unaffected.
7. **Cachegrind `finder_us` / `c0_us` virtualization:** Microsecond fields embedded inside `cachegrind_rows` are Valgrind-slowed (~25×–50×); only `wait4_rows` / `repeat5_rows` timings should be quoted as wall microseconds.

---

## 5. Summary Block

- **Leakage & Hygiene:** `PASS` — `validation_v1_touched: false`, `validation_v2_touched: false`, double SHA-256/name guard verified (25/25 blocked), `#![forbid(unsafe_code)]`, 0 corpus sniffing, `t=1,2` parity exact (`+146–302 Ir` from `check_bounds`; single `cg_wd-16 fresh t=2` `+10,884 DLmw` interleaving note).
- **`KEEP`:** **`W6-M1`** (`R192K` + fixed `copy_long_ge32_u8_l2`: `-23% to -28% DLmw_256K` on dynamic streams for `+3.0%–4.2% Ir`), **`W6-M2`** (`notify_all → 1`, `ctxsw -55% to -97%`, `wall -5.6% to -24.3%` at `t=10,20`), **`W6-M5`** (`-8.1% to -24.6% Ir`, `-11.5% to -31.5% DLmw_256K`, `-4.0% to -29.0% wall` on `stream`).
- **`KEEP` + `ADJUST`:** **`W6-M4`** (use **`dyn_budget_bytes = 0`**: `-19.79% Ir`, `-68.71% Bcm` on `synth_stored_3m` for `+0.07%–0.55% Ir` on dynamic streams).
- **`ADJUST`:** **`W6-M2c`** (conditional lazy pool for multi-member / reused-scratch callers: `-53.9%/-68.4%` on `synth_multimember_2m t=20`, neutral on 1-call single-member), **`W6-M3a`** (`REJECT` on `fresh`; on `stream` raise floor to `>= 512 KiB` and gate on `gz / caller_chunk < t`).
- **`REJECT`:** **`W6-M3b`** (`+2,654% Ir / +1,694% wall` on `synth_multimember_2m fresh`), **`W6-M6a`** (zero L2/wall win even at 16/16 hits), **`W6-M6b`** (noise vs `w6_m1`, regresses vs W3 `fresh`), **`W6-M7`** (regresses vs W3 `fresh` on dynamic/multi-member corpora).
- **High-Thread `fresh` (`t >= 3`) Ruling:** **RETAIN W3 `m3a_lin_composed` (`FixedCaller`, `R192K`)** — optionally grafting only `W6-M4` (`dyn_budget_bytes = 0`) for stored-block safety (`-92.7% Ir / -73.7% wall` on `synth_stored_3m`).
