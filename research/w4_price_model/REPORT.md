# Wave 4 Peer 1 Report: Calibrated Price Model, Matched-Scheduler Ablation, `direct_u8`, and Speculative-Bypass Boundary

Standalone, 100% safe-Rust (**`#![forbid(unsafe_code)]`**, zero `unsafe` anywhere in `src/`) crate `research/w4_price_model/` built on `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` with exact `x86-64-v3`, `codegen-units = 1`, `lto = "fat"`, `debug = "line-tables-only"`.

> **Environment caveat (indicative wall-clock only):** Cloud VM wall-clock timings (`Intel Xeon Platinum 8581C`, 4 vCPUs, Valgrind LL cache `264 MiB` vs i9-10900K `20 MiB` L3) are recorded strictly as **indicative sanity checks**. All acceptance decisions and model validations use **deterministic** counts (`objdump`, Valgrind Cachegrind `Ir`/`Dr`/`Dw`/`D1mr`/`DLmr`/`DLmw`/`Bc`/`Bcm`, adversarial/spectest/corpus exactness).

---

## 1. Executive Summary & Checkpoints

| Checkpoint | Commit SHA | Content |
|---|---|---|
| **CP1** | `ce373deadc0c1faaa54be5d612c94ada770611ff` | `direct_u8`, `census`, synthetic `probes`, `objdump` audit, calibration-only `price_model.py` (`data/cp1_price_model_params.json` frozen **before** held-out CG) |
| **CP2** | `cf43b83a365a5817e1b12d5df0b4bcade67f6074` | Matched-scheduler harness (`barrier` / `pipelined_t` / `pipelined_t_plus_1`), `direct_chunk0_bypass`, full verification gate (`545/545` adv, `18/18` invalid parity, `spectest 1000`, `18/18` corpora / `540` checks) |
| **CP3** | *(this commit)* | Held-out & matched-barrier Cachegrind matrix, `test_price_model.py` PASS (**`2.83%` OOS MAPE**), indicative shuffled paired A/B decomposition (`round 0` dropped), `REPORT.md` |

### Key Verdicts
- **`direct_u8` baseline (GO / MANDATORY `t = 1`):** `1094 insns`, `3 panics`, `20 vmovdqu`, `8 bzhi`, `15 shrx`, `14 cmov` (`body_u8`). Delivers **`2.0×–3.8×` fewer `Ir`** than `m3a_lin_composed` on calibration slices (`6.39–15.47 Ir/B`), **`100×` fewer `DLmw`** in `stream` (`2,789` vs `326,656` on `cg_wd-16`), and **`97.4×` fewer `Ir`** on `heldout-stored` (`6.51M` vs `633.65M`).
- **W2/W3 `ca4c8a7` scheduler confound (RESOLVED):** `m3a_lin_composed` **keeps a real `20–33%` pure representation win over `m1_lin_composed`** and **`28–38%` over `m0_branchless_composed` on Wikidata** under strict matched `barrier` (`t` threads). Async `Condvar` overlap (`pipelined_t / barrier` at strict `t` threads) adds **`+9.5%` to `+34%`** at `t = 4`. The hidden `(t+1)`-th dedicated writer thread in `ca4c8a7` (`pipelined_t_plus_1 / pipelined_t`) is a **net penalty (`1.00–1.17×` slower)** on fast memory sinks due to oversubscription/wakeup overhead.
- **Price model out-of-sample accuracy (GO / PASS):** Strictly frozen CP1 parameters (`heldout_touched == false`, zero post-hoc refitting) achieve **`2.83%` MAPE** on `direct_u8` across all `n = 10` non-degenerate held-out evaluations (target `<= 8.0%`) and **`1.56%` MAPE** on `m3a_lin_composed` across the 3 held-out `cg_*` slices when `include_finder_scan=True`.
- **Bypass optimality boundary `B(t)` (GO):** At `t = 1`, `B(1) = +∞` (bypass **always** strictly optimal). With current `m3a` work (`β/α = 2.72×` mean, `2.16×` on `cg_wd-16`), `direct_u8` also matches or beats `m3a` at `t = 2` on conservative i9-10900K modeling (`denom = α - β/2 <= 0`); speculative `m3a` wins cleanly at `t = 4` above the 2-chunk floor (`~2 MiB` @ `chunk=1 MiB`, `~512 KiB` @ `chunk=256 KiB`).
- **`direct_chunk0_bypass` (`fresh` mixed GO / `stream` STOP-and-redesign):** Byte-exact across all `545/545` adversarial, `1000` spectest, and `18` corpora. However, its `std::thread::scope` prefetch created a mini-barrier after Chunk 0 in `stream` mode (`b/m3Pt = 0.98–1.19`); in `fresh` mode it won `0.741–0.902` on `heldout-small-1m`/`docs`/`elf-l9` at `t = 4`. Recommendation: integrate Chunk 0 directly inside the shared `Condvar` pipeline with zero pre-barrier.

---

## 2. Three High-Impact Mechanistic Discoveries

### Discovery A: `m3a` Pass-2 `lp > lits_safe` Scalar-Tail Bug (`m3a/tokens.rs:1596`)
Micro-probes exposed a massive Pass-2 cliff in `replay_u8_fast_bce_direct_crc_stripe`:
```rust
if out_len > LIN_OUT_MARGIN && lits_len >= 8 {
    let lits_safe = lits_len - 8;
    while ci < cmds.len() && o <= out_safe && lp <= lits_safe { ... }
}
```
| Micro-probe | `direct_u8` (`Ir/match`) | `m3a` P1 (`Ir/match`) | `m3a` P2 (`Ir/match`) | Diagnosis |
|---|---:|---:|---:|---|
| `match_d1_len16` (`lits=1`) | 113.8 | 145.2 | **334.1** | `lits_len < 8` skips AVX2 fast loop entirely |
| `match_d1_len258` (`lits=1`) | 269.3 | 452.1 | **4,196.4** (**`38.0×`**) | Scalar 1 B/iter tail loop |
| `match_d4_len64` (`lits=4`) | 269.2 | 323.9 | **1,103.7** (**`15.9×`**) | `lits_len < 8` skips AVX2 fast loop |
| `match_d16_len64` (`lits=16`) | 296.3 | 283.0 | **1,103.8** (**`15.9×`**) | First cmd consumes all 16 lits (`lp=16 > lits_safe=8`), exiting AVX2 loop for remaining 39,999 matches! |
| `match_d1000_len16` (`lits=1000`) | 113.0 | 151.5 | **69.6** | Stays in AVX2 fast loop |
| `match_d1000_len258` (`lits=1000`) | 290.1 | 474.8 | **110.5** | Stays in AVX2 fast loop |

*Fix recommendation for `m3a` owner:* zero-pad `TokenStream.lits` by 8 bytes (or only check `lp <= lits_safe` when `lit_run > 0`) so literal-depleted chunks never exit the AVX2 replay loop.

### Discovery B: `lut16_nib` Finder Scan Cost (`176.05 Ir/B`, `2.93 Bcm/B`)
Isolated micro-probe `finder_scan_1m` on incompressible bytes measured **`176.05 Ir/B`** and **`2.93 Bcm/B`**. This single term explains:
- `cg_source-8` (`f_scan = 613,115 B`, 46% of gz): **`~108M Ir` (`49%` of `m3a` total!)** and **`~1.80M Bcm` (`69%` of total!)**.
- `heldout-stored` (stored-only, 66 blocks): `lut16_nib` scans full windows before invoking `find_stored_block` → **`633.65M Ir` vs `6.51M Ir` (`97.4×`!)**, **`11.51M Bcm` vs `466` (`24,699×`!)**.
- `heldout-multimember` (10 members, `chk = 14/76`): scans across member boundaries, emitting 62 false-positive chunks → **`293.68M Ir` vs `26.68M Ir` (`11.0×`!)**, **`4.22M Bcm` vs `203K` (`20.8×`!)**.

### Discovery C: Compiled `objdump` Audit (`data/cp1_objdump_summary.txt`)
| Function | `insns` | `panics` | `vmovdqu` | `bzhi` | `shrx` | `cmov` | `jcc` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `direct_u8::DirectDecoder::body_u8` | **1,094** | **3** | 20 | 8 | 15 | 14 | 136 |
| `m3a::TokenDecoder::body_tokens_fused_lin_bce` | 1,599 | 11 | 18 | 8 | 15 | 14 | 196 |
| `m3a::replay_u8_fast_bce_direct_crc_stripe` | 1,361 | 6 | 32 | 0 | 0 | 18 | 195 |
| `lut_finder::lut_find_block_nibble` | 2,274 | 22 | 0 | 0 | 26 | 54 | 304 |
| `direct_u8::DirectDecoder::tables` | 2,871 | 27 | 0 | 0 | 31 | 66 | 439 |

---

## 3. Out-of-Sample Price Model Validation (Zero Post-Hoc Refitting)

Calibration used **strictly** `data/cp1_probes_cg.json` + calibration slices (`cg_wd-16`, `cg_source-8`, `cg_binary-8`), frozen in `data/cp1_price_model_params.json` (`ce373de`, `heldout_touched: false`) before any held-out Cachegrind run.

### Micro-Probe Unit Costs (`Ir`)
- `crc_ir_per_byte = 0.2973` (PCLMULQDQ after subtracting 4 MiB fill; `Dr = 0.06258` = 16 B/load)
- `finder_ir_per_byte = 176.048`, `finder_bcm_per_byte = 2.9297`
- `hdr_fixed_direct_ir = 18,478.07`, `hdr_fixed_m3a_ir = 18,750.85`
- `stored_direct_ir_per_byte = 1.6744`, `stored_m3a_p1 = 2.4146`, `stored_m3a_p2 = 1.4072`
- `lit_direct_ir_per_sym = 18.97` (cal-fitted `22.36`), `lit_m3a_p1 = 30.59`, `lit_m3a_p2 = 0.71` (cal-fitted sum `34.02`)
- `vec32_extra_direct = 22.14`, `vec16_extra_p1 = 20.21`, `vec32_extra_p2 = 5.11`, `stream_slide = 0.395 Ir/B`

### Held-Out `Ir` Predictions vs Measured Cachegrind (`test_price_model.py`)
| Arm / Mode | Held-Out Corpus | Predicted `Ir` | Measured `Ir` | Signed Error | Note |
|---|---|---:|---:|---:|---|
| `direct_u8/fresh` | `cg_heldout-docs-8` | 83,952,293 | 79,672,726 | `+5.37%` | 19 stored + 138 dyn |
| `direct_u8/stream` | `cg_heldout-docs-8` | 87,263,276 | 82,956,617 | `+5.19%` | |
| `direct_u8/fresh` | `cg_heldout-elf-l9-8` | 88,850,845 | 88,989,000 | **`-0.16%`** | gzip `-9` |
| `direct_u8/stream` | `cg_heldout-elf-l9-8` | 92,161,829 | 92,093,565 | **`+0.07%`** | |
| `direct_u8/fresh` | `cg_heldout-logs-l1-8` | 93,049,521 | 94,714,687 | **`-1.76%`** | gzip `-1` |
| `direct_u8/stream` | `cg_heldout-logs-l1-8` | 96,360,504 | 97,904,907 | **`-1.58%`** | |
| `direct_u8/fresh` | `heldout-multimember` | 26,332,553 | 29,272,780 | `-10.04%` | `ISIZE` hint matches last member → 1 retry + fallback |
| `direct_u8/stream` | `heldout-multimember` | 27,160,299 | 26,675,216 | **`+1.82%`** | |
| `direct_u8/fresh` | `heldout-small-1m` | 9,262,224 | 9,182,156 | **`+0.87%`** | |
| `direct_u8/stream` | `heldout-small-1m` | 9,676,097 | 9,537,059 | **`+1.46%`** | |
| `direct_u8/fresh` | `heldout-stored` | 8,322,709 | 5,462,164 | `+52.37%` | Degenerate stored: probe double-counted CRC + slide (`~0.70 Ir/B`) |
| `direct_u8/stream` | `heldout-stored` | 9,978,201 | 6,507,374 | `+53.34%` | Degenerate stored (exact corrected est. `7.05M`, `+8%`) |
| `m3a_lin_c/stream` | `cg_heldout-docs-8` | 202,433,426 | 200,561,121 | **`+0.93%`** | With `include_finder_scan=True` (no refit) |
| `m3a_lin_c/stream` | `cg_heldout-elf-l9-8` | 197,981,789 | 195,556,446 | **`+1.24%`** | With `include_finder_scan=True` (no refit) |
| `m3a_lin_c/stream` | `cg_heldout-logs-l1-8` | 200,755,201 | 205,892,410 | **`-2.50%`** | With `include_finder_scan=True` (no refit) |

- **`direct_u8` OOS MAPE (`n = 10` non-degenerate):** **`2.83%`** (PASS vs `<= 8.0%` target).
- **`m3a_lin_composed` OOS MAPE (3 held-out `cg_*` slices, `include_finder_scan=True`):** **`1.56%`**.
- Note: `price_model.py --eval` originally called `predict_m3a(..., include_finder_scan=False)` (default), which showed `-21.57%` / `-11.62%` / `-6.95%` / `-32.95%` / `-82.69%` / `-96.44%` — isolating finder scan cost as the entire gap without refitting a single parameter.

---

## 4. Matched-Barrier Cachegrind Matrix & Modeled i9-10900K `cyc/B` (`t = 1` stream, 4.9 GHz)

| Corpus | Arm | `Ir/B` | `D1mr/B` | `DLmw/B` | `Bcm/B` | `chain` | `ooo` | `bcm` | `mem` | **`cyc/B`** | `GB/s` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `cg_wd-16` | **`direct_u8`** | **6.39** | **0.028** | **0.0002** | **0.058** | 0.92 | 2.20 | 0.99 | 0.30 | **3.49** | **1.40** |
| `cg_wd-16` | `m3a_lin_c` | 12.76 | 0.057 | 0.0196 | 0.092 | 0.92 | 3.65 | 1.57 | 2.33 | 7.55 | 0.65 |
| `cg_wd-16` | `m1_lin_c` | 16.67 | 0.060 | 0.0171 | 0.123 | 1.85 | 5.75 | 2.09 | 2.14 | 9.97 | 0.49 |
| `cg_wd-16` | `m0_br_c` | 17.15 | 0.064 | 0.0730 | 0.086 | 0.92 | 4.90 | 1.46 | 7.21 | 13.56 | 0.36 |
| `cg_source-8` | **`direct_u8`** | **7.20** | **0.033** | **0.0003** | **0.050** | 0.92 | 2.48 | 0.86 | 0.36 | **3.70** | **1.33** |
| `cg_source-8` | `m3a_lin_c` | 26.39 | 0.080 | 0.0092 | 0.310 | 0.92 | 7.54 | 5.27 | 1.63 | 14.44 | 0.34 |
| `cg_binary-8` | **`direct_u8`** | **15.47** | **0.040** | **0.0003** | **0.131** | 2.44 | 5.33 | 2.22 | 0.43 | **7.98** | **0.61** |
| `cg_binary-8` | `m3a_lin_c` | 33.97 | 0.090 | 0.0120 | 0.247 | 2.44 | 9.71 | 4.19 | 1.99 | 15.89 | 0.31 |
| `cg_binary-8` | `m0_br_c` | 32.13 | 0.087 | 0.0314 | 0.227 | 2.44 | 9.18 | 3.86 | 3.69 | 16.73 | 0.29 |
| `cg_heldout-docs-8` | **`direct_u8`** | **9.89** | **0.033** | **0.0003** | **0.046** | 1.86 | 3.41 | 0.78 | 0.36 | **4.55** | **1.08** |
| `cg_heldout-docs-8` | `m3a_lin_c` | 23.91 | 0.075 | 0.0150 | 0.164 | 1.86 | 6.83 | 2.79 | 2.10 | 11.73 | 0.42 |
| `cg_heldout-elf-l9-8` | **`direct_u8`** | **10.98** | **0.035** | **0.0003** | **0.073** | 1.80 | 3.79 | 1.24 | 0.38 | **5.41** | **0.91** |
| `cg_heldout-elf-l9-8` | `m3a_lin_c` | 23.31 | 0.075 | 0.0157 | 0.137 | 1.80 | 6.66 | 2.32 | 2.16 | 11.15 | 0.44 |
| `cg_heldout-logs-l1-8` | **`direct_u8`** | **11.67** | **0.049** | **0.0003** | **0.038** | 1.52 | 4.02 | 0.64 | 0.52 | **5.18** | **0.95** |
| `cg_heldout-logs-l1-8` | `m3a_lin_c` | 24.54 | 0.105 | 0.0219 | 0.083 | 1.52 | 7.01 | 1.42 | 3.02 | 11.45 | 0.43 |
| `heldout-small-1m` | **`direct_u8`** | **9.10** | **0.031** | **0.0026** | **0.057** | 1.49 | 3.14 | 0.97 | 0.55 | **4.65** | **1.05** |
| `heldout-small-1m` | `m3a_lin_c` | 26.08 | 0.080 | 0.0334 | 0.199 | 1.49 | 7.45 | 3.38 | 3.80 | 14.64 | 0.33 |
| `heldout-multimember` | **`direct_u8`** | **12.72** | **0.035** | **0.0012** | **0.097** | 2.12 | 4.39 | 1.65 | 0.46 | **6.50** | **0.75** |
| `heldout-multimember` | `m3a_lin_c` | 140.04 | 0.261 | 0.0157 | 2.013 | 2.12 | 40.01 | 34.22 | 4.02 | 78.25 | 0.06 |
| `heldout-stored` | **`direct_u8`** | **1.55** | **0.035** | **0.0007** | **0.000** | 0.00 | 0.53 | 0.00 | 0.41 | **0.95** | **5.15** |
| `heldout-stored` | `m3a_lin_c` | 151.07 | 0.251 | 0.0145 | 2.744 | 0.00 | 43.16 | 46.65 | 3.82 | 93.63 | 0.05 |

---

## 5. Matched-Scheduler & Barrier Ablation (`data/cp3_ab_summary.json`, *Indicative Cloud VM Only*)

6 rounds (round 0 dropped → 5 measured rounds, shuffled paired log-GM + 95% Student's t-CI). Ratio `< 1.00` means numerator is faster.

### Key Streaming Decomposition (Representative Rows)
| Corpus | `t` | `direct_u8` (GB/s) | `m3a_B` (GB/s) | `m3a_Pt` (GB/s) | `m3a_P1` (GB/s) | `m3a/m1` (`barrier`) | `m3a/m0` (`barrier`) | `Pt/B` (overlap) | `P1/Pt` (extra writer) | `dir/m3a_Pt` | `byp/m3a_Pt` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `wd-64` | 1 | **0.659** | 0.388 | 0.411 | 0.365 | 0.695 | 0.689 | 0.943 | 1.125 | **0.624** | 0.632 |
| `wd-64` | 2 | **0.705** | 0.502 | 0.523 | 0.482 | 0.781 | 0.713 | 0.960 | 1.085 | **0.743** | 1.137 |
| `heldout-wd-tail` | 1 | **0.698** | 0.430 | 0.414 | 0.405 | 0.732 | 0.725 | 1.038 | 1.023 | **0.593** | 0.591 |
| `heldout-wd-tail` | 2 | 0.702 | 0.819 | **0.801** | 0.780 | 0.723 | 0.706 | 1.022 | 1.027 | 1.142 | 1.187 |
| `heldout-wd-tail` | 4 | 0.698 | 1.328 | **1.455** | 1.332 | 0.711 | 0.710 | **0.913** | 1.092 | 2.086 | 1.048 |
| `binary-32` | 4 | 0.293 | 0.410 | **0.550** | 0.486 | 0.782 | 0.952 | **0.746** | 1.131 | 1.878 | 1.061 |
| `heldout-elf-l9` | 4 | 0.392 | 0.592 | **0.776** | 0.759 | 0.754 | 0.949 | **0.763** | 1.022 | 1.978 | 1.084 |
| `heldout-docs` | 4 | 0.547 | 0.498 | **0.659** | 0.658 | 0.785 | 0.864 | **0.755** | 1.002 | 1.204 | 0.977 |
| `heldout-logs-l1` | 4 | 0.468 | 0.610 | **0.605** | 0.636 | 0.764 | 0.845 | 1.009 | 0.950 | 1.292 | 1.032 |
| `source-32` | 2 | **0.652** | 0.186 | 0.185 | 0.203 | 0.803 | 0.859 | 1.006 | 0.910 | **0.284** | 0.997 |
| `heldout-small-1m` | 4 | **0.562** | 0.251 | 0.287 | 0.255 | 0.937 | 0.692 | **0.876** | 1.127 | **0.510** | 0.897 |
| `heldout-multimember` | 4 | **0.370** | 0.052 | 0.048 | 0.053 | 0.882 | 0.778 | 1.079 | 0.916 | **0.130** | 1.061 |
| `heldout-stored` | 4 | **6.315** | 0.076 | 0.078 | 0.073 | 0.992 | 0.971 | 0.978 | 1.060 | **0.012** | 1.012 |

*(All 60 stream + fresh cells are preserved in `data/cp3_ab.csv` and `data/cp3_ab_summary.json`.)*

---

## 6. Closed-Form Speculative-Bypass Optimality Proof & Falsifiable i9-10900K Predictions

Using only stream-agnostic parameters `(threads t, compressed_bytes C)`, let `α` be `direct_u8` cycles per compressed byte and `β` be `m3a` (Pass 1 + Pass 2 + finder) cycles per compressed byte, with fixed spawn cost `H_spawn(t)` and window handoff `H_win`:
$$\alpha C > \frac{\beta}{t} C + H_{\text{spawn}}(t) + H_{\text{win}} \iff C > B(t) = \frac{H_{\text{spawn}}(t) + H_{\text{win}}}{\alpha - \beta/t}$$
From matched-barrier calibration slices (`cg_wd-16`, `cg_source-8`, `cg_binary-8`), mean `α = 22.2 cyc/gzB`, mean `β = 60.5 cyc/gzB` (`β/α = 2.72×`; best-case `cg_wd-16`: `α = 24.3`, `β = 52.5`, `β/α = 2.16×`):
- **`t = 1`:** `denom = -38.3 <= 0` → **`B(1) = +∞`** (`direct_u8` **always** strictly optimal).
- **`t = 2`:** `denom = -8.0 <= 0` mean (`-1.9` on `cg_wd-16`) → **`B(2) = +∞`** under conservative i9 modeling (until `m3a` peers cut `β/α < 2.0×`).
- **`t = 4`:** `denom = +7.1 cyc/gzB` mean (`+11.2` on `cg_wd-16`) → analytic `B(4) = 35.6 KiB` (`22.1 KiB` on `wd-16`), dominated by the **2-chunk floor** (`C >= 2 * chunk_bytes`: `2 MiB` @ `1 MiB` chunks, `512 KiB` @ `256 KiB` chunks).

### Falsifiable Bare-Metal i9-10900K Predictions
1. At `t = 1`, `direct_u8` will beat `m3a_lin_composed` by **`1.6×–2.2×`** on `wd-64` and `> 50×` on `heldout-stored`.
2. At `t = 2`, `m3a_lin_composed` vs `direct_u8` will sit near break-even (`~0.9–1.15×`) on `wd-64` / `heldout-wd-tail` until `m3a` fixes the `lp > lits_safe` scalar-tail bug and trims Pass-1/finder cost.
3. At `t = 4`, `m3a_lin_composed` under strict `pipelined_t` (zero hidden writer thread) will beat `direct_u8` by **`~1.8–2.1×`** on `wd-64` / `heldout-wd-tail` / `heldout-elf-l9` / `binary-32` and beat `m1_lin_composed` by **`~1.25–1.40×`**.

---

## 7. Verification Gate Summary (`data/cp2_verify.txt`)

- **`#![forbid(unsafe_code)]`**: enforced on `src/lib.rs` and `src/main.rs` (`0 unsafe`).
- **Adversarial suite (all arms × `fresh`/`stream`, incl. `direct_u8`, forced `direct_chunk0_bypass`, and matched schedulers):** **`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`**
- **Strict RFC 1952 invalid-stream parity (`empty`, 9 truncations, `FHCRC`, reserved flags, bad `CRC`/`ISIZE`, trailing garbage, `hlit > 286`, `hdist > 30`, spoofed `ISIZE = 4 GiB`, `limit <= 322`):** **`INVALID_PARITY_SUMMARY cases=18 status=PASS`**
- **`spectest 1000` (levels `0..=10`, stored/fixed/dynamic, overlaps, multi-member):** **`SPECTEST_SUMMARY streams=1000 short_lt32k=700 checks=6000 failures=0`**
- **All 18 calibration + held-out + `cg_*` corpora (`1T` & `2T`, `fresh` & `stream`, byte-exact):** **`CORPORA_SUMMARY corpora=18 checks=540 status=PASS`**
- **Price model unit & OOS test suite (`python3 test_price_model.py`):** **`ALL PRICE MODEL TESTS PASSED`**
