# Wave 1 Cost-Model Postmortem ("Records by the Book")

Base commit: `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`  
Pre-audit model commit: `464344829532c8e30defff78e9a93930e3ab6ef3` (`research/w1-cost-model`)  
Cross-reference: `research/adversarial_suite/WAVE1-AUDIT.md` (`w1-audit-control`), `CONTROL-DIAGNOSIS.md`, `redecode_census/REPORT.md`, `sparse_direct/REPORT.md`, `token_summary/REPORT.md`.

> **Evidence discipline:** Cloud VM wall-clock timings (`Intel Xeon Platinum 8581C`, 4 vCPU, no PMU) are **indicative only** and are never i9 acceptance evidence. Deterministic counts (Cachegrind `Ir`, `D1mr`, `DLmr`, `DLmw`, `Bcm`, token B/B, marker fractions, backward reachability) and `objdump` codegen findings are exact for their binaries and corpora.

---

## 1. Wave 1 Predicted vs Observed (Every Arm)

| Arm / Mechanism | Wave 1 Model Prediction (`4643448`) | Wave 1 Measured Observation | Error / Direction | Root Cause of Discrepancy | Status After Audit |
|---|---|---|---|---|---|
| **`M0_safe` (`src/par.rs` control)** | `p1_ratio = 1.58x` blamed on `PW=4`; `par.rs:421-428` cited as resolve bottleneck; `cold resize` uncharged | `u16_full / u8_direct` = **`1.155x Ir` safe** (`1.041x` unchecked)! Hard branch at **`src/par.rs:236-238`** = **`47.2% Ir` (`682.3M`) / `66.8% Bcm` (`9.96M`)**! Cold `Vec::resize(..., 0)` = **`16.1% Ir` (`232.1M`)** | **Right total, WRONG attribution** | Blamed `PW=4` copy width instead of accidental hard branch + bounds check + `w.len()`/`as_ptr()` reload in `decompress` Resolve (`par.rs:236-238`) | **FIXED** (`p1 = 1.155x/1.041x`, `pass2 = 1.10 + 4.10*m`, cold `0.45 cyc/B` on parallel `u16_full`, added `M0_repaired_branchless`) |
| **`zcat -P1` (`main.rs:531` anomaly)** | Diagnosed `want_len + 128 KiB` vs `fast.rs:601` `1 MiB` doubling (`553 MiB` RSS, `0.515 GB/s` CI) | Confirmed verbatim: `calloc` is demand-zero (`0.0 ms`, 2 faults), `resize(2x)` at 99.65% triggers **`+65,557 minflt`**, `295.5 → 551.6 MB RSS`, **`+114–128 ms`**! | **CONFIRMED** | Minor nuance: `calloc` does not eagerly zero upfront; doubling is the entire defect vs `libdeflate-gunzip` | **CONFIRMED** (`parallel` guard added so cold `u16` zeroing is not charged to 1T `u8`) |
| **`M1` (`u16` ring + re-decode)** | `p1_ratio = 1.22x` `u8`; `64 KiB` (128 KiB) ring; `1.16x` M0 on Wikidata, loses on `source`/`binary` | `census-redecode`: `u16_ring / u8_direct` = **`0.98–1.09x` safe**, **`1.08–1.16x` unchecked** (`wd-256`), total **`2.00–2.10x` `u8`** (beats naive `2.3–3.0x`!). `token-summary` v2 `RingLinear`: **`1.171x` `u8`** (`63.9 ms` vs `54.5 ms`), beats `Ring64k` by `1.5–2.0x`! | **Slightly conservative (better than predicted)** | `RingLinear` avoids modulo wrap checks, **but** Wave 1 allocated **320 KiB** (spills i9 256 KiB L2 by +64.6 KiB!) | **UPDATED** (`p1 = 1.171x`, `ring_bytes = 192 KiB` L2-resident) |
| **`M2a` (`u8` + 1-bit bitmap + sparse)** | `p1_ratio = 1.25x`, `repr_cyc = 0.22 + 0.85*m` → **`10.42 GB/s` (`1.39x` M0)** | `sparse-direct`: constructor alone = **`3.477x u8_direct`** (`206.9 ms` vs `59.5 ms`, `~1.79B Ir`, **`+696M D refs`**), total = **`1.638x M0`** (`0.249 GB/s`)! (Patcher alone was `2.48x` faster than M0's hard branch!) | **REFUTED (~2.5× overoptimistic)** | Assumed cheap per-byte bitmap/index update; per-marker-byte bookkeeping on 31.4% fragmented markers (mean run `2.995 B`) quadrupled `Ir` & tripled `D` refs. Also used `2 B u16 marker_idx` (`2*m` B/B), not `1 B` high byte | **STOPPED** (constructor set to `3.477x`, `status="STOPPED"`) |
| **`M2b` (dead-marker switch)** | `10.42 GB/s` (same as M2a; `M2b_M5_M6` = `14.12 GB/s`) | `sparse-direct`: fired on **`0.00%`** of chunks & bytes across `wd-64` and `source` (7/7 blocks to EOF); **`+13.9%` constructor overhead** (`3.960x u8_direct`) | **REFUTED** | `live_markers` RMW adds `+185M Ir` and `+357M D refs` for zero fires on Wikidata | **STOPPED** (`3.960x`, `status="STOPPED"`, incl. `M2b_M5_M6`) |
| **`M2c` (sparse span patch log)** | Not separately modeled in W1 | `sparse-direct`: mean run **`2.995 < 4.0`** on `wd-64` 1 MiB; `1.839 B/B` (8B) / `2.258 B/B` (12B) > `M2a` (`1.753 B/B`); **`3.505x u8_direct` ctor**; `+6.21M` indirect branches | **REFUTED** | Fragmented Wikidata marker runs (~2 B median) make span descriptors worse than index stream | **STOPPED** (`3.505x`, `status="STOPPED"`) |
| **`M3a-lin` (compact tokens + replay)** | `tok = 3.0 * sym/B = 0.363 B/B`; `64 KiB` ring; `repr = 0.35 + 2.2*sym/B = 0.62 cyc/B` (unpriced `u16` ring copies) → `12.07 GB/s` streaming | `token-summary` v2: **`tok = 0.2347 B/B`** (`wd-64`), **`0.4169`** (`source`), **`0.4108`** (`binary`)! Fused `RingLinear` + tokens = **`1.077x` M1 ring** (`1.261x u8_direct`), fast replay = **`0.408x u8_direct`** (`2.67 GB/s`)! Total = **`0.7217x M0`**, **`0.7803x M1_lin`**! | **Token size overstated (+55%); ctor ring copies under-priced; ring 320 KiB spilled i9 L2; omitted `+0.5 B/B` fresh-output RFO** | Split-lane `lits: Vec<u8> + cmds: Vec<u32>` averaged `1.93 B/sym` on Wikidata (not `3.0`). Fresh-output 4 KiB pages add `+0.5 B/B` RFO (`~2.12 B/B` DRAM vs `1.62 B/B` streaming) | **UPDATED & ACTIVE** (measured `tok_b_per_b`, `1.077x` M1 ring ctor, `0.408x` replay, `<=192 KiB` ring, `+0.5 B/B` fresh RFO in `mode.output_dram_b_per_b=1.5`) |
| **`M3b` (tokens-only + demand `Φ_k`)** | Not modeled in W1 | `token-summary` v2: **`s_m3b_ctor = 0.778x u8_direct`** (`1.397 GB/s`!), `s_m3b_phi = 0.575x` (visiting `99.84%` of `cmds`), total = **`0.7582x M0`** (`wd-64`), **`1.4605x M0`** (`source` — `32K` init dominates tiny 1 MB corpus!) | **New discovery** | Tokens-only Huffman pass beats `u8_direct` by **22%** because it skips match copies! Only `Φ_k` construction remains expensive | **DEFERRED** (superseded in Wave 2 by **M3c Jump-Backward `Φ_k`**) |
| **`M3c` (jump-backward `Φ_k`)** | Not modeled in W1 | `census-redecode` backward reachability: **`0.91%–7.36%` output bytes**, **`0.89%–4.29%` tokens** on Wikidata (`14.12% / 17.71%` `source`, `2.29% / 2.02%` `binary`)! | **Gate triggered (`< 25%`)** | 95–99% of LZ77 copy work is dead w.r.t. `Φ_k`. Added `M3c_jump_phi` slot parameterized by `backward_reach_byte_frac` & `backward_reach_tok_frac` | **CANDIDATE** (awaiting W2 `w2-m3c-jump-phi` measured price!) |
| **`M4` (parallel tree `WindowMap` scan)** | `11.25 GB/s` streaming (`1.48x` M0) on `128 KiB` chunks | `sparse-direct`: `serial_dense` = `41.6 us` (`0.37 ms` = **0.25%** of `wd-64` 1 MiB decode). 4T `blelloch`/`chunked` = **`0.45–0.83x`** vs `serial_dense`! | **REFUTED at 1 MiB chunking** | At 1 MiB chunks (`n=9`), window handoff is negligible; 2x compose work contends on memory/cache | **STOPPED** (`status="STOPPED"`) |
| **`source_6` / `binary_6` ratios** | Placeholders: `source_6 = 4.5x`, `binary_6 = 3.0x` | Actual `/home/antigravity/upigz-corpora/`: `source.tar.gz` = **`3.670x`** (`1,423,360 / 387,871`), `binary.tar.gz` = **`3.546x`** (`17,428,480 / 4,914,340`) | Stale placeholders | Placeholder ratios pre-dated the shared corpora manifest | **FIXED** (exact ratios plugged in; session-1 64 MiB source noted separately!) |

---

## 2. Corpus Disambiguation Note (`source_6`)

**Do NOT conflate the two source corpora:**
- **Session-1 64 MiB source corpus** (used in `docs/journal/2026-11-22-*` and `sota-source`): `67,108,864 B` raw, `sym/B = 0.237`, `libdef = 8.69 insn/B`, `sota-source = 0.657 GB/s`, marker death median `1.6 MiB`.
- **Shared Wave 1/2 `source.tar.gz`** (`/home/antigravity/upigz-corpora/source.tar.gz`): `1,423,360 B` raw / `387,871 B` compressed (**`3.670x`**), only **1 speculative chunk** at `256 KiB` (`sym/B = 0.1201`, `0/7` blocks die because total length `< 1.6 MiB`).

`model.py` updates `comp_ratio = 3.670`, `tok_b_per_b = 0.4169`, `backward_reach_byte_frac = 0.1412`, `backward_reach_tok_frac = 0.1771`, while keeping session-1's `libdef` calibration separate so `validate_against_repo()` continues to test `sota-source` apples-to-apples.

---

## 3. All 5 Wave 1 Audit Fixes Applied

1. **`M2a` / `M2b` / `M2c` constructor prices & `STOPPED` status:** Updated to `sparse-direct`'s measured `3.477x` (`M2a`), `3.960x` (`M2b`), and `3.505x` (`M2c`) `u8_direct`; marked `STOPPED` across `STRATEGIES`, `ceilings`, `summary`, `breakeven`, and `M2b_M5_M6`. (Also corrected `M2a` DRAM aux to `u16 marker_idx = 2*m B/B + 0.125 bitmap`, noting it exceeds M0's `4.0 B/B` at `m = 1.0`!)
2. **`M3a-lin` & `M3c`:** Plugged measured token footprints (`0.2347` `wd-64`, `0.4169` `source`, `0.4108` `binary`), `<= 192 KiB` L2-resident rewind ring (`M1` and `M3a-lin`), measured `1.077x` M1 ring ctor (`1.261x u8_direct`) and `0.408x` replay ratios, fresh-output `+0.5 B/B` RFO (`~2.12 B/B` central DRAM vs `1.62 B/B` streaming), and added **`M3c_jump_phi`** parameterized by `backward_reach_byte_frac` / `backward_reach_tok_frac`.
3. **F3 attribution & cold zeroing:** Fixed `u16_full` Pass-1 to measured `1.155x` safe / `1.041x` unchecked (not `1.58x`), moved dominant cost to `src/par.rs:236-238` hard-branch resolve (`1.10 + 4.10 * m` cyc/B), charged cold `Vec::resize(..., 0)` (`0.45 cyc/B` on parallel fresh `u16_full` buffers, `232.1M Ir = 16.1%`), and added **`M0_repaired_branchless`** as the fair control arm.
4. **Corpus ratios & `census.json` list loader:** Updated `source_6 = 3.670x` and `binary_6 = 3.546x`; added `load_census_entry()` + nested-field support in `CorpusProfile.apply_census()` so `model.py breakeven --census .../data/census.json` parses the 16-entry list cleanly (with optional `--chunk-bytes`).
5. **Tests & export:** `python3 research/cost_model/test_model.py` passes **16/16** unit/dimensional/physics/CLI tests and **16/16** repo validation checks; regenerated `research/cost_model/baseline_predictions.json`.

---

## 4. Updated Pre-Wave-2 i9-10900K Ceilings (`wikidata_6`, 10T, GB/s)

| Strategy | Status | `streaming_reused` | `fresh_4k_call_only` | `fresh_thp_2m` | 10T Bound (`stream` / `4k`) | 10T DRAM (`stream`) |
|---|---|---:|---:|---:|---|---:|
| `M0_safe` | CONTROL | 6.19 | 6.05 | 6.36 | dram / cpu | 5.66 B/B |
| `M0_unchecked` | CONTROL | 6.19 | 6.19 | 6.36 | dram / dram | 5.66 B/B |
| `M0_repaired_branchless` | CONTROL | 6.19 | 6.19 | 6.36 | dram / dram | 5.66 B/B |
| `M1_unchecked` (`<=192K` ring) | ACTIVE | 8.61 | 7.32 | 8.16 | cpu / cpu | 1.73 B/B |
| `M2_bitmap_sparse` | **STOPPED** | 5.04 | 4.57 | 4.88 | cpu / cpu | 3.31 B/B |
| `M2b_dead_switch` | **STOPPED** | 4.53 | 4.15 | 4.40 | cpu / cpu | 3.31 B/B |
| `M2c_span_log` | **STOPPED** | 5.01 | 4.54 | 4.85 | cpu / cpu | 3.31 B/B |
| `M3_tokens` (`M3a-lin <=192K`) | ACTIVE | **10.85** | **8.88** | **10.15** | cpu / cpu | 2.13 B/B |
| `M3c_jump_phi` (est., W2 pending) | CANDIDATE | **13.56** | **10.62** | **12.50** | cpu / cpu | 2.13 B/B |
| `M3_M5_M6` (combined target) | ACTIVE | **16.29** | **12.29** | **14.81** | cpu / cpu | 2.12 B/B |

**Key implication for Wave 2:** `M0_repaired_branchless` jumps **1T** from `1.07 → 1.65 GB/s` and **4T** from `3.66 → 5.47 GB/s` (`streaming`), yet still hits the exact same **`6.19 GB/s` DDR4 wall** at `8–10T`. Beating `6.2 GB/s` requires cutting aux DRAM (`M1`, `M3a-lin`, or `M3c`). Wave 2's unified audit harness (`research/w2_bench/`) will measure `M3a-lin`, `M3c`, `M1_lin`, and `M0_repaired_branchless` head-to-head and plug actual Wave 2 residuals back into `model.py`.
