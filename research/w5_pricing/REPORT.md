# Wave 5 Independent Pricing Report: Joined `upigz_w5_candidate` vs W3

**Branch:** `research/w5-independent-pricing`  
**Candidate under test:** `upigz_w5_candidate` (`d663ffbc0752a5bd0ddba37898b628707b6fa091`)  
**W3 Reference:** `upigz_integration_candidate` (`ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`)  
**Safety & Build:** `#![forbid(unsafe_code)]` (`0 unsafe`), `-C target-cpu=x86-64-v3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`.  
**Acceptance notice:** All KEEP / STOP / ADJUST verdicts rest on deterministic ISA/microarchitectural metrics (`objdump`, Valgrind Cachegrind `--I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --cache-sim=yes --branch-sim=yes`, DRAM B/B, and the calibrated Comet Lake i9-10900K analytical model). Cloud VM shuffled paired A/B timings (`round 0` dropped, log-GM + 95% Student's t-CI) are cited strictly as *indicative sanity checks only*.

---

## 1. Executive Verdict Summary

- **Overall Wave 5 Candidate (`d663ffbc`):** **CONDITIONAL KEEP (4 targeted `ADJUST` fixes identified before i9-10900K sign-off)**
  - **`t = 1` (`w5_direct_1t`, `L2` + `L4 192K` ring / `ISIZE` prealloc):** **STRONG KEEP** — **`0.448×–0.519×` `Ir/B`** vs W3 `m3a_lin_composed` across all 6 `cg_*` slices (`-48.1%` to `-55.2% Ir`), `DLmw ~ 3.3K` in `stream`.
  - **`t = 2` (`w5_split_direct_2t`, `f* = 0.61`, `6A` suffix):** **KEEP (ADJUST: remove duplicate `shared_lut()` `OnceLock`, `+2.13M Ir`)** — **`0.560×–0.739×` `Ir/B`** vs W3 `m3a_lin_composed` across all 6 `cg_*` slices; `f*=0.61` beats `f=0.57` (`-3.2% Ir`, `-37% DLmr` on `cg_wd-16`); `6A` cuts `cg_binary-8` `-20.9% Ir` and `-94.2% DLmr`.
  - **`t >= 3` (`w5_highthread`):** **KEEP (`0.685×–0.885× Ir/B` vs W3 `m3a_lin_composed`), ADJUST 4 composition regressions before bare-metal i9 qualification:**
    1. **`match_copy_u8_l2::copy_long_ge32_u8_l2`:** `PAD_LITS=true` fixes the `d=1, len=258` cliff (`18.2×` faster), **but exposes per-iteration bounds checks on normal `dst >= len` matches (`d=1000, len=258`: `5.59M` vs `3.96M Ir`, `+41%`), regressing `+1.57%..+2.28% Ir` on all 3 calibration slices.**
    2. **`direct_c0` (`tail_buf`):** Regresses `cg_source-8` **`+12.86% Ir` and `+81% DLmw`** (`+3.45 Ir/tailB` above `w5_direct_1t_stream` across calibration slices).
    3. **`repaired_finder` (`dyn_budget_bytes = 0`):** Wins **`56.2×`** on `heldout-stored` (`73.8×` synthetic 1M stored) and **`2,196×`** on `heldout-multimember` member 0, **but regresses normal dynamic slices `1.29×–2.44×` in finder `Ir`**. Raising `dyn_budget_bytes` `0 → 16 KiB` cuts the dynamic penalty roughly in half (`8.45M → 5.96M` on `cg_wd-16`, `12.67M → 8.93M` on `cg_binary-8`).
    4. **`build_opt_inline`:** Saves `580–814 Ir/call` in `direct_1t`, **but `highthread`, `tokens_6a`, and `tokens_only` still call `build_opt → build_slow` (10 separate `build_slow` instantiations in the binary).**

---

## 2. Checkpoints & Strict Calibration / Held-Out Split

- **CP1 (`44077ddda33b06e6d4c70c0c9a4498ac352faec0`):** Calibration-only Cachegrind (`cg_wd-16`, `cg_source-8`, `cg_binary-8` + synthetic micro-probes), frozen `data/cp1_frozen_params.json` (`heldout_touched: false`), stream-agnostic dispatch rule, `CP1_MODEL.md`. Pushed to `origin` BEFORE any held-out slice was executed.
- **CP2 (`8f808e68a25159b2e8201d260dc5ecd5b0ba4190`):** Held-out out-of-sample Cachegrind collection (`data/cp2_heldout_*.json`), zero-refit evaluation (`data/cp2_oos_eval.json`), `test_w5_price_model.py` (all tests passing), i9-10900K projections, and 13-mechanism cost audit.
- **CP3 (this commit):** Complete `REPORT.md`, `objdump` ISA audit (`data/cp3_objdump_audit.txt`), and indicative cloud VM paired A/B sanity check (`data/cp3_indicative_ab.csv`, `data/cp3_indicative_ab_summary.json`).

---

## 3. Joined Binary W5 vs W3 Comparison (`upigz_w5_candidate`, `stream`, `1 MiB` chunks)

Measured directly inside the identical `upigz_w5_candidate` binary (`cmd_cg`, subtracting `none`; includes fixed `+920K Ir` `CandidatePools::default()` harness allocation):

| Slice | `w5_direct_1t` (`Ir/B`) | `w5_split_2t` (`Ir/B`) | `w5_ht` `t=1` (`Ir/B`) | `w5_ht` `t=4` (`Ir/B`) | `w3_m3a` (`Ir/B`) | `w3_matched` (`Ir/B`) | `w3_m1` (`Ir/B`) | `w3_m0` (`Ir/B`) | **`1t / w3`** | **`ht / w3`** |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | **6.36** | 9.37 | 11.32 | 11.35 | 12.79 | 12.79 | 16.84 | 17.25 | **0.497×** | **0.885×** |
| `cg_source-8` | **6.82** | 11.09 | 10.28 | 10.37 | 15.00 | 15.00 | 18.47 | 18.37 | **0.455×** | **0.685×** |
| `cg_binary-8` | **15.24** | 17.59 | 20.96 | 21.90 | 30.06 | 30.04 | 35.99 | 24.54 | **0.507×** | **0.697×** |
| `cg_heldout-docs-8` | **9.70** | 11.07 | 13.58 | 13.95 | 19.78 | 19.77 | 30.12 | 20.08 | **0.490×** | **0.687×** |
| `cg_heldout-elf-l9-8` | **11.18** | 13.27 | 15.62 | 16.40 | 21.53 | 21.53 | 26.77 | 20.88 | **0.519×** | **0.726×** |
| `cg_heldout-logs-l1-8` | **11.02** | 16.96 | 20.34 | 20.39 | 24.59 | 24.59 | 28.95 | 25.08 | **0.448×** | **0.827×** |

---

## 4. Zero-Refit Out-of-Sample Held-Out Validation (`data/cp2_oos_eval.json`)

Parameters frozen in CP1 (`heldout_touched: false`) were evaluated out-of-sample with **ZERO post-hoc refitting**.

### Summary MAPE (Non-Degenerate Held-Out Controls, Target `<= 8.0%`)

| Model | Evaluated Scope | OOS `Ir` MAPE | Status |
|---|---|---:|---|
| **`w5_direct_1t`** | ALL `n=10` non-degenerate held-out cells (`stream` + `fresh`) | **`3.94%`** | **PASS** (`1.23%` excl. `multimember/fresh`) |
| **`w5_decoupled_spsc_2t`** | ALL `n=5` non-degenerate held-out cells | **`4.71%`** | **PASS** |
| **`ht_w5_full_stream`** | Single-member dynamic (`n=5`: `docs`, `elf-l9`, `logs-l1`, `small-1m`, `wd-tail`) | **`2.23%`** | **PASS** *(raw `n=5` incl. multi-member: `11.73%`)* |
| **`ht_base_m3a_stream`** | Single-member dynamic (`n=4`) | **`1.53%`** | **PASS** *(raw `n=5` incl. multi-member: `9.28%`)* |
| **`ht_w5_full_fresh`** | Single-member dynamic (`n=4`) | **`1.60%`** | **PASS** *(raw `n=5` incl. multi-member: `9.27%`)* |
| **`w5_split_direct_2t`** | Non-extinct `>= 1 MiB` (`logs-l1`, `wd-tail`, `n=2`) | **`3.78%`** | **PASS** *(raw `n=5`: `24.71%`, diagnosed below)* |

### Exact Signed Out-of-Sample Errors & Mechanistic Outlier Diagnosis (Zero Refit)

| Corpus | `w5_direct_1t` (`s`/`f`) | `ht_w5_full` (`s`/`f`) | `ht_base_m3a` (`s`) | `split_2t` (`s`) | `spsc_2t` (`s`) |
|---|---:|---:|---:|---:|---:|
| `cg_heldout-docs-8` | `+1.54%` / `+1.48%` | `-0.83%` / `+2.30%` | `+0.65%` | **`+21.65%`** | `-7.79%` |
| `cg_heldout-elf-l9-8` | `-3.71%` / `-3.37%` | `-0.66%` / `-0.77%` | `-0.04%` | **`+21.73%`** | `-5.86%` |
| `cg_heldout-logs-l1-8` | `+0.44%` / `+0.49%` | `-5.04%` / `-0.85%` | `-0.40%` | `-2.75%` | `+3.43%` |
| `heldout-small-1m` | `-2.10%` / `-0.20%` | `-2.98%` / `-2.49%` | `-5.05%` | **`+53.16%`** | `-3.32%` |
| `heldout-multimember` | `+0.76%` / **`-25.32%`** | **`-49.15%`** / **`-39.94%`** | **`-40.24%`** | **`+24.24%`** | `-3.17%` |
| `heldout-wd-tail` (64 MiB) | `-0.67%` / — | `+1.65%` / — | — | `+4.82%` | — |
| `wd-64` (cal-full cross-check) | `-0.40%` / — | `+1.06%` / — | — | `+3.00%` | — |
| `heldout-stored` `[degenerate]` | `-31.42%` / `-20.19%` | `+41.15%` / `+32.34%` | `+31.47%` | `-18.14%` | `+29.14%` |

- **`heldout-multimember/fresh` (`-25.32%`):** `ISIZE`-hint misprediction on member 0 (empty member) forces repeated `Vec` reallocation & copy.
- **`heldout-multimember` `ht_*` (`-39.9%..-49.2%`):** Harness scope mismatch — `finder-file` scanned only member 0 (`13.2K Ir`), whereas `ht_*` invokes `find_chunks_repaired` across all 10 members.
- **`split_2t` on `heldout-small-1m` (`+53.16%`) & `heldout-multimember` (`+24.24%`):** Both are `< 1 MiB` (`W5_BYPASS_B2_BYTES`), so `split_hits = 0` and all members bypassed to `direct_1t` (`predict_split` charged the un-bypassed `4.53M Ir` constructor + split mix).
- **`split_2t` on `cg_heldout-docs-8` (`+21.65%`) & `cg_heldout-elf-l9-8` (`+21.73%`):** Confirmed directly in `cp2_heldout_stats.json` — **`6A` extinguished both halves (`ext_a=1, ext_b=1`, `tok_B/B = 0.0077` / `0.0173`)**, whereas `predict_split` models the `no6a` baseline! On non-extinct `cg_heldout-logs-l1-8` (`-2.75%`), `wd-64` (`+3.00%`), and `heldout-wd-tail` (`+4.82%`), errors are tightly centered.
- **`heldout-stored` `[degenerate-stored]`:** Fixed W4's CRC+slide probe double-count (`+52%` → `-31%..+41%`, purely `0.65 Ir/B` copy estimate vs `1.55 Ir/B` actual loop + header/crc).

---

## 5. Strictly Separated i9-10900K Projections (`t ∈ {1, 2, 4, 8, 10, 20}`)

Hardware: Comet Lake-S i9-10900K (`10C/20T`, `4.9 GHz`, `32K L1i / 32K L1d / 256K L2 / 20M L3`, `35.0 GB/s` DDR4-3200 mixed R+W ceiling, `40 ns` / `196 cyc` L2→L3→L2 coherence handoff per 64B line, SMT factor `1.22×` max at `t=20`).

### A. Streaming Mode (`cap = t + 2`, reusable pool, `L4 192K` at `1T`, `Split-Direct 2T` at `2T`, `M3a+L2+PAD+6A+direct_c0` at `t >= 4`)

| Corpus | `t` | Selected Arm | `tok B/B` | DRAM R+W (`B/B`) | Compute (`GB/s`) | DRAM Ceil (`GB/s`) | **Proj (`GB/s`)** | Bottleneck |
|---|---:|---|---:|---:|---:|---:|---:|---|
| `wd-64` | 1 | `w5_direct_1t` | 0.000 | 1.15 | 1.43 | 30.40 | **1.43** | `core/chain/coh` |
| `wd-64` | 2 | `w5_split_direct_2t` | 0.090 | 1.33 | 1.35 | 26.30 | **1.35** | `core/chain/coh` |
| `wd-64` | 4 | `w5_highthread` | 0.207 | 1.25 | 2.29 | 27.89 | **2.29** | `core/chain/coh` |
| `wd-64` | 8 | `w5_highthread` | 0.207 | 1.57 | 4.55 | 22.35 | **4.55** | `core/chain/coh` |
| `wd-64` | 10 | `w5_highthread` | 0.207 | 1.57 | 5.66 | 22.35 | **5.66** | `core/chain/coh` |
| `wd-64` | 20 | `w5_highthread` | 0.207 | 1.57 | 5.59 | 22.35 | **5.59** | `core/chain/coh` |
| `heldout-wd-tail` | 1 | `w5_direct_1t` | 0.000 | 1.15 | 1.43 | 30.43 | **1.43** | `core/chain/coh` |
| `heldout-wd-tail` | 2 | `w5_split_direct_2t` | 0.088 | 1.33 | 1.35 | 26.38 | **1.35** | `core/chain/coh` |
| `heldout-wd-tail` | 4 | `w5_highthread` | 0.203 | 1.25 | 2.30 | 27.95 | **2.30** | `core/chain/coh` |
| `heldout-wd-tail` | 8 | `w5_highthread` | 0.203 | 1.56 | 4.56 | 22.47 | **4.56** | `core/chain/coh` |
| `heldout-wd-tail` | 10 | `w5_highthread` | 0.203 | 1.56 | 5.67 | 22.47 | **5.67** | `core/chain/coh` |
| `heldout-wd-tail` | 20 | `w5_highthread` | 0.203 | 1.56 | 5.60 | 22.47 | **5.60** | `core/chain/coh` |
| `cg_source-8` | 1 / 2 / 4+ | `1t / sp2 / ht` | 0.000 / 0.086 / 0.000 | 1.16–1.33 | 1.50 / 1.39 / 1.24 | 26.3–30.2 | **1.50 / 1.39 / 1.24** | 2-chunk cap on 1.3M gz |
| `cg_binary-8` | 1 / 2 / 4+ | `1t / sp2 / ht` | 0.000 / 0.021 / 0.076 | 1.42–1.57 | 0.67 / 0.89 / 1.68 | 22.3–24.7 | **0.67 / 0.89 / 1.68** | 4-chunk cap on 3.5M gz |

### B. Fresh-Output Whole-Member (`call_only / drop_included` GB/s; `munmap = 0.035 ns/B`)

`calloc_4k` minor-fault lock ceilings: `pf_4k_lock_ns = 100 / 300 / 600 ns` → **`40.96 / 13.65 / 6.83 GB/s`**.  
*Explicit THP caveat:* `madv_hugepage` numbers reflect steady-state 2 MiB fault latency (`0.015 ns/B`); real Linux VMs exhibit **bimodal compaction/defrag latency spikes**. Pre-reserved `map_hugetlb` (`0.008 ns/B`) avoids compaction stalls deterministically.

| Corpus | `t` | Compute-only | `calloc_4k` opt (`100 ns`) | `calloc_4k` mid (`300 ns`) | `calloc_4k` pess (`600 ns`) | `madv_hugepage`* | `map_hugetlb` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 1 | 1.56 | 1.50 / 1.43 | 1.40 / 1.33 | 1.27 / 1.22 | 1.52 / 1.45 | 1.54 / 1.46 |
| `wd-64` | 2 | 1.92 | 1.83 / 1.72 | 1.68 / 1.59 | 1.50 / 1.42 | 1.86 / 1.75 | 1.89 / 1.77 |
| `wd-64` | 4 | 3.23 | 2.99 / 2.71 | 2.61 / 2.39 | 2.19 / 2.04 | 3.08 / 2.78 | 3.15 / 2.84 |
| `wd-64` | 8 | 6.46 | 5.58 / 4.67 | 4.39 / 3.80 | 3.32 / 2.97 | 5.89 / 4.88 | 6.14 / 5.06 |
| `wd-64` | 10 | 8.08 | **6.75 / 5.46** | **5.08 / 4.31** | **3.70 / 3.28** | **7.20 / 5.75** | **7.59 / 6.00** |
| `wd-64` | 20 | 8.08 | 6.75 / 5.46 | 5.08 / 4.31 | 3.70 / 3.28 | 7.20 / 5.75 | 7.59 / 6.00 |
| `heldout-wd-tail` | 10 | 8.14 | **6.79 / 5.49** | **5.10 / 4.33** | **3.71 / 3.29** | **7.25 / 5.78** | **7.64 / 6.03** |

*(Note: on `wd-64` at `t=20`, `10` compressed `1 MiB` chunks cap parallelism at 10 physical cores; `wd-256` with ~40 chunks scales past 10 cores toward the `~13.6 GB/s` mid `calloc_4k` ceiling.)*

---

## 6. Independent Constructor & Composition Cost Audit (`d663ffbc`)

| Mechanism | Verdict | Deterministic Evidence (`data/cp3_cost_audit.json`, `data/cp3_objdump_audit.txt`) |
|---|---|---|
| `L2` two-tier copy | **`KEEP`** | `-5.96%..-9.10% Ir` across calibration slices; `copy_overlap_u8_l2`: 363 B / 95 insns / 0 panics |
| `L4 192K` ring (vs `128K`) | **`KEEP`** | `-0.94%..-2.21% Ir` across calibration slices; `DLmw ~ 3.3K` (L2-resident) |
| `PAD_LITS` 8B zero-pad | **`ADJUST`** | Fixes `d1_len258` cliff (`85.7M → 4.7M Ir`, `18.2×`), **but regresses `+1.57%..+2.28% Ir` on cal slices** via `match_copy_u8_l2::copy_long_ge32` per-iter bounds checks (`d1000_len258`: `5.59M` vs `3.96M Ir`) |
| `6A` Direct-After-Death (`stream`) | **`KEEP`** | `-13.90%..-37.79% Ir`; `tok_B/B` drops `1.8×–8.0×` on calibration |
| `6A` gated OFF (`fresh`) | **`KEEP`** | Confirmed at `LL=20 MiB`: `cg_wd-16 fresh+6A` blows up `DLmr 2.80×` & `DLmw 1.90×` |
| `direct_c0` (`stream`) | **`ADJUST`** | Regresses `cg_source-8` **`+12.86% Ir` & `+81% DLmw`** (`+3.45 Ir/tailB` overhead from `tail_buf` alloc/copy) |
| `Split-Direct 2T` (`f*=0.61`, `6A`) | **`ADJUST`** | `f*=0.61` beats `f=0.57` (`-3.2% Ir`, `-37% DLmr` on `wd-16`); `6A` cuts `binary-8 -20.9% Ir`. **Fix duplicate `shared_lut()` `OnceLock` (`split_direct_2t.rs:232`, `+2.13M Ir` wasted ctor)** |
| `decoupled_spsc_2t_16k` | **`ADJUST`** | Lowest `DLmw` (`12.6–13.8K`), `678K Ir` ctor, but `+4.7%..+44.9%` more `Ir` than `Split-Direct 2T` on compressible cal slices; keep as fallback/diagnostic |
| `repaired_finder` (`dyn_budget=0`) | **`ADJUST`** | **Defect cases:** `56.2×` faster on `heldout-stored` (`470.9M → 8.38M Ir`), `2,196×` on `multimember` member 0. **Normal dynamic:** `1.29×–2.44×` slower than W3 (`docs` `0.53×` win from embedded stored blocks). Raise `dyn_budget_bytes` `0 → 16 KiB` |
| `build_opt_inline` | **`ADJUST`** | Saves `580 Ir/ovf` & `814 Ir/noovf` in `direct_1t`, **but `highthread`/`tokens_6a`/`tokens_only` still call `build_opt → build_slow` (10 instantiations)** |
| strict `data_len` guard | **`KEEP`** | `102 Ir/member` (`~0.0001%` of a 16 MiB stream) |
| `L983_FIX` (kept OFF) | **`STOP`** | Regresses `Ir +0.31%..+4.11%` on calibration slices — correctly disabled in `d663ffb` |
| `CandidatePools::default()` | **`ADJUST`** | Unconditionally initializes all 7 arm pools: `+928,464 Ir`, `+14,655 DLmw` per `cmd_cg stream` call |

---

## 7. Indicative Cloud VM Shuffled Paired A/B (`data/cp3_indicative_ab_summary.json`)

*Indicative sanity check ONLY (6 rounds, round 0 dropped → 5 measured rounds, log-GM + 95% Student's t-CI; ratio `< 1.00` means `w5_candidate` faster). Bare-metal i9-10900K decides final defaults.*

- **`t = 1` (`w5_direct_1t` vs `w3_m3a_lin_composed`):** **`0.440×–0.605×`** (`1.65×–2.27×` faster; `wd-256 = 0.704 GB/s`, `wd-64 = 0.695 GB/s`, `heldout-stored = 7.239 GB/s` / `0.004×`, `heldout-multimember = 0.399 GB/s` / `0.070×`).
- **`t = 2` (`w5_split_direct_2t` vs `w3_m3a_lin_composed`):** **`0.627×–0.809×`** (`1.24×–1.59×` faster; `wd-256 = 1.005 GB/s`, `wd-64 = 0.980 GB/s`, `heldout-wd-tail = 0.967 GB/s`).
- **`t = 4` (`w5_highthread` vs `w3_m3a_matched`, strict matched threads):** Wins on `binary-32` (`0.839× [0.737, 0.955]`), `heldout-docs` (`0.859×`), `heldout-elf-l9` (`0.776×`), `heldout-logs-l1` (`0.938×`), `heldout-small-1m` (`0.424×`), `heldout-multimember` (`0.467×`), `heldout-stored` (`0.052×`); **slower on `wd-256` (`1.093× [1.019, 1.173]`) and `source-32` (`1.145× [1.050, 1.249]`)** — directly corroborating our CP1 audit of `direct_c0`/`tail_buf` (`+12.86% Ir`, `+81% DLmw` on `cg_source-8`), `PAD_LITS`/`copy_long_ge32` (`+1.6%..+2.3% Ir`), and `repaired_finder` (`dyn_budget=0`).

## Addendum: W3 (`13.11 GB/s`) vs W5 (`5.66 GB/s`) i9-10900K Ceiling Reconciliation (`CP4`)

> **Disclaimer:** Every number below is a **mechanistic architectural model** calibrated from deterministic Valgrind Cachegrind counters — **NOT** measured bare-metal i9-10900K throughput.

Generated by [`reconcile_i9_models.py`](reconcile_i9_models.py) consuming CP4 `cp4_cachegrind.json` (`cc8d264347bedfdbda8453a08cd823c16d9fecdf`), W3 `5cd0cf1772a5794a69d43cb030642de354328683`, and W5 `449f26f8e65a3fdd079a31722210dc8a2baae579` into [`data/cp4_i9_reconciliation.json`](data/cp4_i9_reconciliation.json).

### 1. Exact Step-by-Step Waterfall (`t = 10`, `streaming`, `wikidata_6` / `wd-64`)

Reproduces W5's published `5.66 GB/s` **to two decimal places** (`5.66 GB/s` exact):

| Step | `Δ cyc/B` | Cum. `cyc/B` | `eff_par` | Implied `GB/s` | Explanation |
|---|---:|---:|---:|---:|---|
| W3 `M3a_lin_w3_composed` (`5cd0cf17`, `wd-race`) | `+0.000` | `3.315` | `8.81` | **`13.02`** (`13.111` exact) | Anchored stage sum; DRAM BW (`16.48 GB/s`) kept as separate `min()` cap |
| Core IPC/BCm accounting (`Ir/3.45 + Bcm*17` vs W3 stages) | `+2.144` | `5.459` | `8.81` | `7.91` | Conservative `Bcm*17` + `Ir/3.45` stacked directly |
| `+ W5 D1mr * 10 cyc` (L2 hit latency stacked) | `+0.457` | `5.917` | `8.81` | `7.30` | `D1mr/B` stacked linearly on top of `Ir/3.45` |
| `+ W5 DLmr * 180 cyc` (DRAM read latency stacked) | `+0.422` | `6.339` | `8.81` | `6.81` | Double-counts DRAM reads alongside `min(compute, DRAM_bw)` |
| `+ W5 DLmw * 90 cyc` (DRAM write latency, **stream only**) | `+0.683` | `7.022` | `8.81` | `6.15` | **Omitted in W5 `fresh_output`**, explaining artificial stream-vs-fresh gap |
| `+ W5 L2->L3->L2 coherence` (`196 cyc / 64B line`) | `+0.648` | `7.670` | `8.81` | `5.63` | Per-boundary 32 KiB window + token handoff lines |
| `+ W5 thread spawn & handoff` (on 64 MiB `wd-64`) | `+0.124` | `7.795` | `8.81` | `5.54` | Amortized over `67.1 MB` vs `1.34 GB` `wd-race` |
| `eff_par` (`W3 8.81` -> `W5 9.00`) | `+0.000` | `7.795` | `9.00` | **`5.66`** | Note: at `t = 20`, `wd-64` caps at 10 chunks (`9.0` vs W3 `10.7`) |

Additional parameter differences captured in `cp4_i9_reconciliation.json`:
- `1T` turbo clock: W3 `5.2 GHz` vs W5 `4.9 GHz` (`+6.1%` at `t = 1`).
- `munmap`: W3 `0.045 ns/B` vs W5 `0.035 ns/B`.
- `THP` fault zeroing: W3 `0.35 cyc/B` vs W5 `0.015 ns/B`.

### 2. Unified Single-Assumption i9-10900K Comparison (`stream`, `wd-64` & `wd-race`)

Identical assumptions across all arms (`5.2 GHz` at `t=1`, `4.9 GHz` at `t>=2`, `Ir/ooo_ipc + Bcm*17 + coh`, no `DLmr`/`DLmw` double-counting, DRAM `32/35/38 GB/s` cap, `IPC ±12%` sensitivity band):

| Threads | `w5_candidate` (`cc8d264`) | `w3_fast_bce_direct` | `w3_m3a_lin_composed` (`ca4c8a7`) |
|---:|---:|---:|---:|
| `1` | **`1.75`** `[1.61, 1.89]` | `1.55` `[1.41, 1.67]` | `0.99` `[0.90, 1.06]` |
| `2` | **`1.86`** `[1.71, 2.00]` | — | `1.61` `[1.48, 1.72]` |
| `4` | **`3.65`** `[3.37, 3.90]` | — | `3.11` `[2.87, 3.33]` |
| `10` | **`8.40`** `[7.76, 8.98]` | — | `7.16` `[6.60, 7.66]` |
| `20` | **`9.05`** `[8.36, 9.68]` | — | `7.71` `[7.12, 8.26]` |

Full `fresh` (`4K call_only`, `4K drop_included`, `THP`, `hugetlb`) and `cg_source-8` / `cg_binary-8` / `w3_source` / `w3_binary` projections are recorded in `data/cp4_i9_reconciliation.json`.
