# Unified Reconciliation v3 (`269128ff` Zero-Refit Readback + W3/W5/W6)

- **Status:** PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)
- **Zero-refit discipline:** All v3 predictions were generated strictly from `frozen_primitive_prices_v3.json` (5 calibration corpora + synthetic probes), `vm_alloc_drop_probe_v3.json` (local Linux VM dimensionless kernel laws), Comet Lake architectural priors, and `upigz_distillate` + `projectors critpath` **before** loading `w3_i9_physical_269128ff_readout.json`.
- **Preserved forecasts untouched:** All 8 original forecast files at `6b02c4e` remain 0-byte diff.
- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.

## 1. Side-by-Side Zero-Refit Readback vs `269128ff` (`cand-D` = `m3a_lin_composed`, ordinary layout)

| Boundary | CP4 (v1 preserved) | CP9 (v2 preserved) | v3 (zero refit) |
|---|---|---|---|
| `streaming` | 4/16 (MAPE 148.74%, bias +147.15%) | 5/16 (MAPE 32.39%, bias -10.78%) | 2/16 (MAPE 35.24%, bias -25.3%) |
| `fresh_4k_call` | 11/16 (MAPE 76.86%, bias +60.53%) | 6/16 (MAPE 37.97%, bias -21.3%) | 4/16 (MAPE 26.86%, bias -12.72%) |
| `fresh_4k_drop` | 11/16 (MAPE 72.12%, bias +58.47%) | 6/16 (MAPE 35.44%, bias -19.21%) | 8/16 (MAPE 24.92%, bias -11.12%) |
| `fresh_thp_call` | 11/16 (MAPE 81.19%, bias +81.19%) | 8/16 (MAPE 31.28%, bias -13.88%) | 5/16 (MAPE 27.6%, bias -8.99%) |
| `fresh_thp_drop` | 12/16 (MAPE 70.86%, bias +65.48%) | 8/16 (MAPE 35.23%, bias -18.9%) | 5/16 (MAPE 27.56%, bias -9.11%) |
| **TOTAL (`cand-D`, 80)** | **49/80 (MAPE 89.95%)** | **33/80 (MAPE 34.46%)** | **24/80 (MAPE 28.44%)** |

- **`cand-J` (`m3a` aligned, 80):** 24/80 in-band, MAPE **27.95%**.
- **`ctrl-D` (`m0` ordinary, 80):** 57/80 in-band, MAPE **30.26%**.
- **`ctrl-J` (`m0` aligned, 80):** 57/80 in-band, MAPE **30.12%**.
- **All 320 cells (`m3a` + `m0`, `D` + `J`):** 162/320 in-band, MAPE **29.19%**.
- **Honest residual note:** All four fresh boundaries improved strongly in MAPE vs CP9 (`fresh_4k_call` 37.97% → 26.86%, `fresh_4k_drop` 35.44% → 24.92%, `fresh_thp_call` 31.28% → 27.60%, `fresh_thp_drop` 35.23% → 27.56%). `streaming` MAPE rose slightly (`32.39%` → `35.24%`, bias `-10.78%` → `-25.30%`) and `cand-D` in-band hits moved `33/80` → `24/80` because subtracting `16.0 * Bcm/B` without refitting `dram_exposed` or `ipc_base_skylake` shifts predictions conservative (`-13.45%` mean bias). No refit was performed on `269128ff`.

## 2. Independent VM Dimensionless Laws (`vm_alloc_drop_probe_v3.json`)

- `thp_over_4k_munmap_ratio`: **0.0711** (`vm_measured_thp_backed`)
- `pf_4k_parallelizable_supported`: **True** (`t2=1.802x`, `t4=3.108x`)
- `thp_contention_slope_per_worker`: **0.0** (measured on 4-vCPU VM)

## 3. Unified W3 / W5 / W6 Reconciliation (`wd-64` & `wd-256`, `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`)

| corpus | t | boundary | `w3_m3a_1m` | `w3_m3a_256k` | `w5_ht_1m` | `w6_retained` (`1m`) |
|---|---:|---|---:|---:|---:|---:|
| wd-64 | 4 | `streaming` | 2.08 | 2.20 | 2.78 | 2.98 |
| wd-64 | 4 | `fresh_4k_call` | 1.93 | 2.02 | 2.44 | 1.97 |
| wd-64 | 4 | `fresh_4k_drop` | 1.77 | 1.85 | 2.20 | 1.81 |
| wd-64 | 4 | `fresh_thp_call` | 1.97 | 2.06 | 2.50 | 2.01 |
| wd-64 | 4 | `fresh_thp_drop` | 1.95 | 2.05 | 2.48 | 2.00 |
| wd-64 | 10 | `streaming` | 3.39 | 4.26 | 4.78 | 4.91 |
| wd-64 | 10 | `fresh_4k_call` | 3.30 | 4.37 | 4.29 | 3.38 |
| wd-64 | 10 | `fresh_4k_drop` | 2.87 | 3.65 | 3.60 | 2.93 |
| wd-64 | 10 | `fresh_thp_call` | 3.28 | 4.33 | 4.26 | 3.36 |
| wd-64 | 10 | `fresh_thp_drop` | 3.24 | 4.27 | 4.20 | 3.32 |
| wd-64 | 20 | `streaming` | 3.32 | 5.10 | 4.63 | 4.78 |
| wd-64 | 20 | `fresh_4k_call` | 3.25 | 5.20 | 4.24 | 3.33 |
| wd-64 | 20 | `fresh_4k_drop` | 2.83 | 4.22 | 3.56 | 2.90 |
| wd-64 | 20 | `fresh_thp_call` | 3.21 | 5.11 | 4.18 | 3.29 |
| wd-64 | 20 | `fresh_thp_drop` | 3.18 | 5.03 | 4.12 | 3.26 |
| wd-256 | 4 | `streaming` | 2.31 | 2.34 | 3.06 | 3.25 |
| wd-256 | 4 | `fresh_4k_call` | 2.10 | 2.12 | 2.72 | 2.14 |
| wd-256 | 4 | `fresh_4k_drop` | 1.92 | 1.93 | 2.42 | 1.95 |
| wd-256 | 4 | `fresh_thp_call` | 2.15 | 2.16 | 2.79 | 2.19 |
| wd-256 | 4 | `fresh_thp_drop` | 2.13 | 2.15 | 2.77 | 2.17 |
| wd-256 | 10 | `streaming` | 4.56 | 5.28 | 6.37 | 7.12 |
| wd-256 | 10 | `fresh_4k_call` | 4.45 | 4.95 | 5.70 | 4.53 |
| wd-256 | 10 | `fresh_4k_drop` | 3.70 | 4.05 | 4.54 | 3.76 |
| wd-256 | 10 | `fresh_thp_call` | 4.41 | 4.90 | 5.64 | 4.49 |
| wd-256 | 10 | `fresh_thp_drop` | 4.35 | 4.83 | 5.54 | 4.43 |
| wd-256 | 20 | `streaming` | 5.63 | 6.41 | 7.78 | 8.17 |
| wd-256 | 20 | `fresh_4k_call` | 5.64 | 5.97 | 7.01 | 5.72 |
| wd-256 | 20 | `fresh_4k_drop` | 4.50 | 4.71 | 5.33 | 4.55 |
| wd-256 | 20 | `fresh_thp_call` | 5.54 | 5.85 | 6.84 | 5.61 |
| wd-256 | 20 | `fresh_thp_drop` | 5.44 | 5.75 | 6.70 | 5.51 |

## 4. Disclosed Faults in Frozen Reference Trees (Unmodified)

- **`FAULT-1-MATCH-BEFORE-MEMBER-START`** (PR #32 (230aa59) / 15649f7f): Distance check validated against buffer offset instead of member history start; accepted crafted CRC-matching streams referencing pre-member bytes. Affected: w5 cc8d2643 (decode_stream_direct & fresh t=1), w6 08209bd1. Fixed in: `w6_retained (15649f7f) / #32 (230aa59)`.
- **`FAULT-2-BGZF-HEADER-OK-OM2`** (15649f7f / 462fcc3): Finder rejected BFINAL=1 single-block next members, causing O(M^2) scan slowdown on many-small-member BGZF files. Affected: w3 ce34024c (m3a/m1), w5 cc8d2643 (parallel decoders), w6 08209bd1. Fixed in: `w6_retained (15649f7f) swar_finder header_ok`.
- **`FAULT-3-INCOMPLETE-DYNAMIC-HUFFMAN`** (15649f7f / 462fcc3): W3 token table builder accepted incomplete dynamic Huffman codes when CRC matched; strict builder adds <=0.4% Ir on coded blocks. Affected: w3 ce34024c (m3a/m0), w6 08209bd1 fresh w3_tokens.rs. Fixed in: `w6_retained (15649f7f) w3_tokens.rs strict table builder`.
