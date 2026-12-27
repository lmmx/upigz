# Frozen Rank & Abstention Gates (v4-TAGE Mixed Contrasts)

- **Status:** Frozen prior to scoring `269128ff` and prior to any W5/W6 physical i9 run.
- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.
- **Zero leakage:** `genson_vm_prices_used=false`, `refit_on_832366c2=false`, `refit_on_269128ff=false`.

## Gate Definitions

- **`G1_validity_and_pmu`:** All required PMU events present, numeric, positive (cycles/instructions), scheduled >= 80%; actual call/drop wall times present (never cycles/GHz); n_cells > 0.
- **`G2_directional_rank`:** On non-abstained paired contrasts (`R_low > 1.0` -> `PREDICT_A_FASTER`, `R_high < 1.0` -> `PREDICT_B_FASTER`), observed sign must match predicted sign >= 80%.
- **`G3_abstention_accounting`:** Pairs whose correlated `[R_low, R_high]` interval (including ±8.5% JCC alignment band) spans 1.0 are marked `PREDICT_ABSTAIN` and tracked separately without inflating or penalizing directional accuracy.
- **`G4_boundary_monotonicity`:** Wherever drop wall is measured, `obs_gbs_drop <= obs_gbs_call` (tolerance 0.01%).

## Frozen Verdict Counts by Contrast Group

| Group | `PREDICT_A_FASTER` | `PREDICT_B_FASTER` | `PREDICT_ABSTAIN` |
|---|---:|---:|---:|
| `w3_m3a_vs_m0` | 80 | 0 | 0 |
| `w6_stream_vs_w3_m3a` | 15 | 0 | 3 |
| `w6_stream_vs_w5_ht` | 0 | 0 | 9 |
| `quarter_chunk_w3_vs_w3` | 3 | 0 | 3 |
| `quarter_chunk_w3_vs_w6` | 0 | 4 | 2 |
| `w6_fresh_dynamic_guard` | 0 | 2 | 22 |
| `w5_direct_1t_vs_w3_m3a` | 3 | 0 | 0 |
| `w5_direct_1t_vs_master` | 3 | 0 | 0 |
