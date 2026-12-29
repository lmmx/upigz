# Competing Falsifiable Models & Honest Negative Alternatives

**Status:** `HOLD` | **`#39` Archive:** `INVALID` | **Calibration Map:** `{}` (empty)

Six competing alternatives were implemented in [`models.py`](models.py) and evaluated across both **retrospective recovered traces** (`EPYC` + `#39` diagnostic, [`evaluate.py`](evaluate.py)) and **prospective unseen Xeon VM controls** (`S1`–`S5`, [`xeon_eval.py`](xeon_eval.py), frozen before collection), plus a **full-rank `18/18` cross-host transfer audit** ([`interface.py`](interface.py)).

---

## 1. Model Catalog

| Model | Mechanism Structure | Status |
|---|---|---|
| `M0_AdditiveWarm` | Isolated warm-only additive baseline (`t0 + t * walk_unit`, ungated directional signs) | Baseline (falsified) |
| `M1_FirstTourAdditive` | Separates first tour (`t1`) from steady warm tours (`t1 + (t-1) * walk_unit`), ungated directional signs | Baseline (partially improved, still ungated) |
| `M2_OccScaledHeuristic` | Scales steady wall work by `1/base_occ` and predicts `broadcast - signal` wall via `workers <= physical_cores` heuristic (no host proxies) | **Explored & rejected negative alternative** |
| **`M3_ComposableInterface`** | Unadjusted matched-geometry steady increment + anchor-only imbalance interval bound, strict antisymmetry, clock-closure refusal, anchor stability abstention (`<=15%` A/A MAD, `<=20%` half-drift), and hard Tier-4 refusal | **Delivered validated interface** |
| `M4_FairRidge` | Zero-intercept, per-lane parallel-normalized wall / deterministic CPU Ridge (`1/y^2` relative weights, no `#39` or throttled rows) | **Fair linear negative control (falsified)** |
| `M4_FairNNLS` | Same fair per-lane relative-weighted formulation with non-negative least squares (`0` negative weights) | **Fair linear negative control (falsified)** |

---

## 2. Directional Contrast Scorecards (Retrospective vs Prospective)

Ground truth uses within-block paired sign resolution (requiring `>=17/24` or `<=7/24` matching blocks; intermediate block counts are labeled `UNRESOLVED_TIE`).

### Retrospective (`62` contrasts across EPYC + `#39` diagnostic; `56` resolved, `6` ties)

| Model | Called (Resolved) | Correct | Wrong | Accuracy | Called on Ties | Refused (Tier 4 + Closure) |
|---|---:|---:|---:|---:|---:|---:|
| `M0_AdditiveWarm` | 56 | 28 | **28** | 50.0% | 6 | 0 |
| `M1_FirstTourAdditive` | 56 | 32 | **24** | 57.1% | 6 | 0 |
| `M2_OccScaledHeuristic` | 56 | 44 | **12** | 78.6% | 6 | 0 |
| **`M3_ComposableInterface`** | **25** | **25** | **0** | **100.0%** | **0** | **37** (`35` Tier 4 + `2` closure) |

### Prospective on Unseen Xeon VM (`40` contrasts, frozen `models.py`; `33` resolved, `7` ties)

| Model | Called (Resolved) | Correct | Wrong | Accuracy | Called on Ties | Refused (Tier 4 + Closure) |
|---|---:|---:|---:|---:|---:|---:|
| `M0_AdditiveWarm` | 33 | 18 | **15** | 54.5% | 7 | 0 |
| `M1_FirstTourAdditive` | 33 | 24 | **9** | 72.7% | 7 | 0 |
| `M2_OccScaledHeuristic` | 33 | 32 | **1** | 97.0% | 7 | 0 |
| **`M3_ComposableInterface`** | **18** | **18** | **0** | **100.0%** | **0** | **22** (`22` Tier 4 + `0` closure) |

**Why `M2_OccScaledHeuristic` was rejected despite `97.0%` prospective resolved accuracy:**
1. It made **12 wrong calls retrospectively** (including `#39` `signal/4096/4 vs 1` wall `0.9426x` and `inside/outside` CPU sign flips) and **1 wrong call prospectively** on `xeon_bcast_vs_signal_n3_shared/wall` (`1.4330x`, `23/24` positive), where its `workers <= physical_cores` rule predicted `-1` because it cannot distinguish dedicated vs shared issuer placement on the same host.
2. It recklessly emitted directional calls on **all `6` retrospective and `7` prospective unresolved ties** (`alloc_vs_inside`, `n4 inside_vs_outside/cpu`, `smt_walk/wall`), whereas `M3` refused every single one (`0` tie calls).

---

## 3. Tour Composition (`M0`–`M3`) — Including Honest Caveats

| Suite | Clock | `M0_AdditiveWarm` med / worst | `M1_FirstTourAdditive` med / worst | `M2_OccScaledHeuristic` med / worst | `M3_ComposableInterface` med / worst (status) |
|---|---|---:|---:|---:|---:|
| Retro `return_path` (5-tour, 6 cells) | Wall | `20.92%` / `78.26%` | `8.32%` / `15.22%` | `4.28%` / `9.48%` | `8.32%` / `14.17%` (`4` pred, `2` abstained) |
| Retro `return_path` (5-tour, 6 cells) | CPU | `13.33%` / `78.10%` | `7.51%` / `9.35%` | `7.51%` / `9.35%` | `7.51%` / `9.35%` (`4` pred, `2` abstained) |
| Retro `panel_vm` (1-tour unanchored, 4 cells) | Wall | `7.05%` / `89.50%` | `7.05%` / `89.50%` | `7.05%` / `89.50%` | Refused all `4/4` (no `t=1` anchor) |
| Retro `panel_vm` (4-tour, 4 cells) | CPU | `7.64%` / `83.16%` | `3.54%` / `8.07%` | `3.54%` / `8.07%` | `3.54%` / `8.07%` (`4` pred) |
| **Prospective Xeon `S2` (5-tour seed `7402`, 8 cells)** | **Wall** | `25.66%` / `51.94%` | `14.53%` / `36.35%` | `7.40%` / `31.33%` | **`12.09%` / `17.70%`** (`6` pred, `2` abstained) |
| **Prospective Xeon `S2` (5-tour seed `7402`, 8 cells)** | **CPU** | `22.65%` / `45.95%` | `11.28%` / `32.43%` | `11.28%` / `32.43%` | **`11.28%` / `32.43%`** (`8` pred, `0` abstained) |

**Honest negatives documented transparently:**
- **Why `M2` had lower wall median on Xeon (`7.40%` vs `12.09%`) yet remains physically wrong:** Scaling steady loop iterations by `1/base_occ` (`occ ≈ 0.78 -> +28%`) misattributes fixed wakeup/handoff idle gaps onto loop steps. On EPYC `return_path` `8/single/wall` it degraded `-1.06%` to `+9.48%`, and on Xeon `8/aligned/wall` it again flipped the lowest-error multi-worker cell from `-3.82%` to `+6.62%`. Its lower overall Xeon wall median occurs solely because all 8 Xeon cells carried negative `M1` residuals (`-3.8%` to `-36.3%`) that `1/occ` upward bias accidentally offset while still missing `20/aligned/wall` by `-31.33%`.
- **Tight threshold boundary & CPU drift miss on `M3`:** On Xeon wall, `M3`'s `15%` anchor-only A/A MAD gate abstained cleanly on `20/aligned/wall` (`0.1516`) and `20/staggered/wall` (`0.1642`), while passing `20/lane/wall` (`0.1470`, `-17.70%` error). On CPU, all 8 anchors stayed below `15%` A/A MAD so `M3` predicted `8/8` and hit `-32.43%` / `-28.08%` on `20/aligned` and `20/staggered` due to the chronological bimodal shift starting at block 9 (`half_drift = 38.6%` / `24.2%`). `ComposableInterface.compose_tours()` in [`interface.py`](interface.py) adds CP62's `20%` `anchor_half_drift` gate to surface this failure mode explicitly without modifying frozen `models.py`.

---

## 4. Fair Linear Negative Controls (`M4_FairRidge`, `M4_FairNNLS`) — Including Full-Rank `18/18` Transfer

To ensure the rejection of linear price models is not a strawman, both `M4_FairRidge` and `M4_FairNNLS` use zero intercepts, per-lane parallel wall normalization, `1/y^2` relative weights, and strictly exclude `#39`, throttled rows, and unclosed CPU rows.

### A. EPYC `panel_vm` (`30` clean non-page cells, `12` features) → Out-of-Study & Cross-Host

| Target (Matched Non-Page) | Cells | `M4_FairRidge` Wall Med / Worst | `M4_FairNNLS` Wall Med / Worst | `M4_FairNNLS` CPU Med / Worst |
|---|---:|---:|---:|---:|
| In-sample EPYC `panel_vm` | 30 | `4.55%` / `72.03%` | `8.11%` / `72.35%` | `11.43%` / `66.47%` |
| Out-of-study EPYC `return_path` | 19 | `11.48%` / `90.18%` | **`21.51%` / `226.14%`** | `15.94%` / `94.66%` |
| Out-of-study EPYC `rotation` | 8 | `8.50%` / `19.77%` | `7.85%` / `21.52%` | `6.91%` / `8.64%` |
| **Prospective cross-host Xeon VM** | **102** | `52.29%` / `187.41%` | **`55.37%` / `102.60%`** | **`41.73%` / `83.24%`** |
| Cross-host `#39` i9 diagnostic | 71 | `87.97%` / `531.77%` | **`71.89%` / `542.39%`** | **`66.58%` / `223.26%`** |

### B. Full-Rank `18/18` Xeon Controls (`nullity=0`, `cond=15.804`) → Cross-Host EPYC & `#39`

Does solving algebraic rank deficiency (`18/18`, `nullity=0`) rescue a fair linear NNLS model across hosts? **No.** Even on **matched non-page targets** (and even when removing all 3 ratio-failing Xeon cases to train on `113` clean-ratio cells that retain exact rank `18/18`), cross-host transfer collapses:

| Training Set (`rank=18/18, nullity=0`) | Target | Cells | `M4_FullRank_Xeon_Ridge` Wall Med / Worst | `M4_FullRank_Xeon_NNLS` Wall Med / Worst | `M4_FullRank_Xeon_NNLS` CPU Med / Worst |
|---|---|---:|---:|---:|---:|
| All Xeon Arm A (`120` cells) | **EPYC matched non-page** | 30 | `59.67%` / `165.60%` | **`58.90%` / `175.77%`** | **`53.20%` / `186.49%`** |
| Clean-ratio Xeon Arm A (`113` cells) | **EPYC matched non-page** | 30 | `59.64%` / `166.31%` | **`58.76%` / `174.23%`** | **`53.22%` / `186.26%`** |
| All Xeon Arm A (`120` cells) | **`#39` matched non-page** (incl. `cpu`) | 70 | `126.39%` / `1,515.99%` | **`129.57%` / `1,676.84%`** | **`120.72%` / `754.44%`** |
| Clean-ratio Xeon Arm A (`113` cells) | **`#39` matched non-page** (incl. `cpu`) | 70 | `125.79%` / `1,519.94%` | **`129.59%` / `1,684.74%`** | **`120.73%` / `753.63%`** |
| All Xeon Arm A (`120` cells) | EPYC all families (incl. `pages`) | 42 | `79.93%` / `517.01%` | `71.56%` / `517.01%` | `57.81%` / `398.83%` |
| All Xeon Arm A (`120` cells) | `#39` all families (incl. `pages`) | 112 | `130.74%` / `1,671.83%` | `130.74%` / `2,354.66%` | `121.02%` / `830.01%` |

Note on all-family `pages` rows: Xeon's own `unmap_mb` feature pools 4 KiB base-page unmap (`~7.0 ms`) and 2 MiB THP unmap (`~0.31 ms`) without backing separation (`-95.5%` in-sample error on `base/unmap`), which further inflates all-family worst errors (`517%` / `2,355%`). Reporting the **matched non-page** rows (`58.9%` EPYC, `129.6%` `#39`) and **clean-ratio** sensitivity rows (`58.8%` EPYC, `129.6%` `#39`) confirms the cross-host collapse holds completely independently of `S5_pages` or THP compaction carryover.
