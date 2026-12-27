# Zero-Refit v4-TAGE Readback vs Physical i9-10900K Receipt `269128ff`

- **Strict zero refit:** `refit_on_269128ff=false`, `genson_vm_prices_used=false`.

## 1. `cand-D` (`m3a_lin_composed`, 80 cells): CP4 vs CP9 vs v3 vs v4-TAGE

| Model | Hits | MAPE | Mean Bias |
|---|---:|---:|---:|
| CP4 (v1 preserved) | 49/80 | 89.95% | +82.56% |
| CP9 (v2 preserved) | 33/80 | 34.46% | -16.82% |
| CP10 (v3 preserved) | 24/80 | 28.44% | -13.45% |
| **CP11 (v4-TAGE zero refit)** | **33/80** | **28.35%** | **-13.25%** |

- **`ctrl-D` (`m0_branchless_composed`, 80):** 59/80, MAPE **30.19%**, bias `-20.0%`.
- **All 320 cells (`m3a`+`m0`, `D`+`J`):** 186/320, MAPE **29.11%**, bias `-16.4%`.

## 2. Frozen Gates G2/G3 on 80 Paired `m3a` vs `m0` Contrasts (`269128ff`)

- **G2 (`rank_min_correct_fraction >= 0.80`):** **`PASS`** (`78/80` = `0.975`, `0` abstained).

| Contrast (non-pass or notable) | Pred Ratio `[lo, cen, hi]` | Obs Ratio | Pred | Actual | Outcome |
|---|---|---:|---|---|---|
| `m3a_vs_m0_source_64k_t1_streaming` | `[1.3744, 1.7635, 2.2373]` | 0.994 | `PREDICT_A_FASTER` | `PREDICT_B_FASTER` | **FAIL** |
| `m3a_vs_m0_source_64k_t10_streaming` | `[1.4347, 1.7528, 2.1789]` | 1.230 | `PREDICT_A_FASTER` | `PREDICT_A_FASTER` | **PASS** |
| `m3a_vs_m0_source_64k_t20_streaming` | `[1.3752, 1.6767, 2.0741]` | 1.130 | `PREDICT_A_FASTER` | `PREDICT_A_FASTER` | **PASS** |
| `m3a_vs_m0_binary_256k_t1_streaming` | `[1.4084, 1.9675, 2.7296]` | 0.956 | `PREDICT_A_FASTER` | `PREDICT_B_FASTER` | **FAIL** |
| `m3a_vs_m0_wd-256_1024k_t1_streaming` | `[1.7684, 2.4065, 3.2284]` | 1.402 | `PREDICT_A_FASTER` | `PREDICT_A_FASTER` | **PASS** |
| `m3a_vs_m0_wd-256_1024k_t10_streaming` | `[1.7848, 2.449, 3.7723]` | 2.794 | `PREDICT_A_FASTER` | `PREDICT_A_FASTER` | **PASS** |
| `m3a_vs_m0_wd-256_1024k_t20_streaming` | `[1.8695, 2.4926, 3.2426]` | 2.423 | `PREDICT_A_FASTER` | `PREDICT_A_FASTER` | **PASS** |
