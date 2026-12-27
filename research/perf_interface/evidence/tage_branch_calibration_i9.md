# Independent Comet Lake-S i9-10900K TAGE / Skylake-PHR / ITTAGE Calibration

- **Transferred machinery:** `lmmx/polars-genson@2ce636d135f2f4e8dfb42c176644155af364873b` (`branch.rs`, `branch_trace.rs`, single-thread `core_branch_probe.rs`).
- **Strict independence:** `genson_vm_prices_used=false`, `refit_on_832366c2=false`, `refit_on_269128ff=false`, calibration-only (`source-small`, `cal_wd-2`).
- **Skylake/Comet Lake-S architectural priors:** `cond_mispredict_cyc={low:19.0, central:16.0, high:14.0}`, `ind_mispredict_cyc={low:21.0, central:18.0, high:16.0}`, `fe_uop_width_fused=4.0`, `fe_taken_branch_cyc=0.5` (SKL150 LSD note).

## 1. Predictor Archetype Verification (`upigz_distillate core-branch-probe` -> `branch-sim`)

| Kernel | Slide | HSW/SKL PHR cond% | TAGE cond% | Toy cond% | ITTAGE ind miss | Toy ind miss |
|---|---|---:|---:|---:|---:|---:|
| `br_periodic16` | `dstl_pie_ref` | 0.06% | 0.04% | 18.76% | 0 | 0 |
| `br_prng50` | `dstl_pie_ref` | 24.98% | 24.79% | 25.84% | 0 | 0 |
| `ind_fsm16` | `dstl_pie_ref` | 0.01% | 0.01% | 0.01% | 19 | 20000 |
| `ind_prng8` | `dstl_pie_ref` | 0.01% | 0.01% | 0.01% | 17374 | 17467 |
| `loop_periodic8` | `dstl_pie_ref` | 0.02% | 0.03% | 15.63% | 0 | 0 |

## 2. Unmodified Frozen upigz Decoders (Calibration-Only)

| Corpus | Arm Family | `skylake_phr / toy` | `tage / toy` | `fused / insn` | `taken / insn` | `ind share` |
|---|---|---:|---:|---:|---:|---:|
| `source-small` | `master_fast_u8` | 1.052 | 0.970 | 0.209 | 0.046 | 0.001 |
| `source-small` | `w3_m3a_lin_composed` | 1.027 | 0.951 | 0.101 | 0.052 | 0.000 |
| `source-small` | `w3_m0_branchless_composed` | 1.026 | 0.948 | 0.106 | 0.056 | 0.000 |
| `source-small` | `w5_direct_1t` | 1.079 | 1.000 | 0.135 | 0.050 | 0.001 |
| `source-small` | `w5_highthread` | 0.961 | 0.850 | 0.098 | 0.057 | 0.000 |
| `source-small` | `w6_stream_ht` | 1.068 | 0.928 | 0.097 | 0.053 | 0.000 |
| `source-small` | `w6_fresh_w3_swar` | 1.060 | 0.928 | 0.106 | 0.051 | 0.000 |
| `cal_wd-2` | `master_fast_u8` | 1.005 | 0.952 | 0.194 | 0.047 | 0.001 |
| `cal_wd-2` | `w3_m3a_lin_composed` | 0.944 | 0.908 | 0.119 | 0.056 | 0.001 |
| `cal_wd-2` | `w3_m0_branchless_composed` | 0.914 | 0.863 | 0.142 | 0.073 | 0.001 |
| `cal_wd-2` | `w5_direct_1t` | 0.984 | 0.941 | 0.133 | 0.057 | 0.001 |
| `cal_wd-2` | `w5_highthread` | 0.885 | 0.804 | 0.102 | 0.064 | 0.001 |
| `cal_wd-2` | `w6_stream_ht` | 1.048 | 0.944 | 0.105 | 0.060 | 0.001 |
| `cal_wd-2` | `w6_fresh_w3_swar` | 0.967 | 0.905 | 0.123 | 0.056 | 0.001 |
