# Cost Model v3 & Zero-Refit Two-Layout i9-10900K Readback (`269128ff`)

- **Date:** 2026-12-27
- **Research checkpoint:** `research/cfar-perf-interface@e5b080f0bd99302cabe1558bb944adefc0277ef4` (CP10, built on `6b02c4e`)
- **Physical receipt (read-only, zero refit):** `evidence@269128ff8ae104b124a3a3f95a8ef0bd325a778e` (`i9-physical/20261227T055836Z.tar.gz`, 67,536 fresh-process samples, `0` A/A failures, `80/80` `aa_pass=true`)
- **Reference trees (unmodified):** `w3` `ce34024c`, `w5` `cc8d2643`, `w6` `08209bd1` (with `w6_retained` context `15649f7f`)
- **Status:** W5 and W6 physical i9 projections remain **`PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`**. The seven physical calibration probes remain **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**. No i9 dispatch was performed.

## Preserved Original Forecasts

All eight original forecast files at `6b02c4e` remain byte-for-byte untouched (`0`-byte diff):
- `evidence/frozen_primitive_prices.json`, `evidence/frozen_primitive_prices_v2.json`
- `evidence/reconciliation.json`, `RECONCILIATION.md`
- `evidence/w3_i9_oos_readout.json`, `evidence/w3_i9_oos_readout.tsv`
- `i9_calibration/predictions_frozen.json`, `i9_calibration/predictions_frozen.tsv`

## 1. Zero-Refit Readback vs `269128ff` (`cand-D` = `m3a_lin_composed`, ordinary layout)

Layout branch-alignment shift `J/D` across all cells was small and well inside the `±8.5%` resolution floor: time-ratio `J/D` from `report.json` spans `[0.99723, 1.02054]` (`cand`) and `[0.99754, 1.02930]` (`ctrl`); pooled-median throughput `J/D` spans `[0.97787, 1.00064]` (`cand`) and `[0.98086, 1.00530]` (`ctrl`).

| Boundary | CP4 (v1 preserved) | CP9 (v2 preserved) | v3 (zero refit) |
|---|---|---|---|
| `streaming` | 4/16 (MAPE 148.74%, bias +147.15%) | 5/16 (MAPE 32.39%, bias -10.78%) | 2/16 (MAPE 35.24%, bias -25.30%) |
| `fresh_4k_call` | 11/16 (MAPE 76.86%, bias +60.53%) | 6/16 (MAPE 37.97%, bias -21.30%) | 4/16 (MAPE 26.86%, bias -12.72%) |
| `fresh_4k_drop` | 11/16 (MAPE 72.12%, bias +58.47%) | 6/16 (MAPE 35.44%, bias -19.21%) | 8/16 (MAPE 24.92%, bias -11.12%) |
| `fresh_thp_call` | 11/16 (MAPE 81.19%, bias +81.19%) | 8/16 (MAPE 31.28%, bias -13.88%) | 5/16 (MAPE 27.60%, bias -8.99%) |
| `fresh_thp_drop` | 12/16 (MAPE 70.86%, bias +65.48%) | 8/16 (MAPE 35.23%, bias -18.90%) | 5/16 (MAPE 27.56%, bias -9.11%) |
| **TOTAL (`cand-D`, 80)** | **49/80 (MAPE 89.95%)** | **33/80 (MAPE 34.46%)** | **24/80 (MAPE 28.44%)** |

- **`cand-J` (`m3a`, aligned, 80):** 24/80 in-band, MAPE **27.95%**.
- **`ctrl-D` (`m0_branchless_composed`, ordinary, 80):** 57/80 in-band, MAPE **30.26%**.
- **`ctrl-J` (`m0_branchless_composed`, aligned, 80):** 57/80 in-band, MAPE **30.12%**.
- **All 320 cells (`m3a` + `m0`, `D` + `J`):** **162/320** in-band, MAPE **29.19%**.

All four fresh boundaries improved substantially in MAPE under zero-refit v3. `streaming` MAPE ticked up slightly (`32.39% → 35.24%`) and `cand-D` in-band hits moved `33/80 → 24/80` because adding the `16.0 * Bcm/B` Skylake branch penalty without refitting `dram_exposed` or `ipc_base_skylake` shifts predictions conservative (`-13.45%` mean bias). No refit was performed on `269128ff` or `832366c2`.

## 2. Four-Axis Residual Diagnosis (`evidence/residual_diagnosis_269128ff.{json,md}`)

1. **Branch:** CP9 used flat `ipc=2.264` with zero `Bcm/B * 16.0` penalty (omitting `+9.74` cyc/B on `source` `64K`, `+2.51` on `binary` `256K`, and `+1.55` on `wd-64` `1M`). Diagnostic runs also caught a Valgrind >=3.22 requirement to pass `--cache-sim=yes` explicitly alongside `--branch-sim=yes` so `D1mr/D1mw/DLmr/DLmw` are emitted.
2. **Cache:** CP9 streaming fell back to `cal_wd-2` (`L3m=0`), while fresh `t=1` forced `DRAM >= 1/64` line/B. Exact 20 MiB Cachegrind shows `m0_branchless_composed` incurs `3.3–4.6×` higher `DLm_20M/B` than `m3a_lin_composed` (`source 64K`: `0.1547` vs `0.0386`; `binary 256K`: `0.0556` vs `0.0170`; `wd-64 1M`: `0.1022` vs `0.0220`).
3. **Scheduling:** CP9 hardcoded `1 MiB` chunks instead of `plan.json` (`source=64K`, `binary=256K`), and `projectors/src/main.rs` `critpath` lacked `--workers` and `--cap` overrides. Both were fixed, and `CoordModel` (`BroadcastCoord`, `TargetedW6`, `LockFreeFresh`) was added.
4. **Faults:** `critpath.rs` gained `aux_bytes`, `pf_4k_parallelizable`, separate `munmap_thp_ns_per_b`, and `thp_contention_slope` (all backward-compatible; `cargo test` `13/13` ok, `lean_cost_verify.py` `34/34` 0-FAIL).

## 3. Independent Cost Model v3 & Unseen `validation_v3`

- **Independent local VM probe (`evidence/vm_alloc_drop_probe_v3.json`, `thp_backed=true`, 4 vCPU, zero i9 input):** `thp_over_4k_munmap_ratio = 0.0711`, `pf_4k_parallelizable_supported = true` (`t2=1.802×`, `t4=3.108×`), `aux_fault_pages_per_mib_4k = 256.16` vs `thp = 0.66`. Caveat (Peer 6 W1): a cold `64m t=1` THP spike (`67.6 ms` vs `5.3 ms` at `t=2`, `2.7 ms` at `t=4`) masked `thp_contention_slope` on 4 vCPU (`0.0`).
- **Triple zero-leakage guard (`price_model_v3.py`, `test_price_model_v3.py` `5/5` ok):** blocks `name`, `gz_sha256`, and `raw_sha256` across v1 (`17`), v2 (`13`), and fresh disjoint v3 (`10`, `corpus_split_v3.json`) corpora.
- **Measured synthetic micro-probes:** `stored+crc = 1.508 Ir/B`, `dyn_blk = 12,117`, `fix_blk = 19,175`, `finder_w3 = 157.15`, `finder_rep = 67.21`, `finder_w6_swar = 52.18 Ir/B` (`3.0×` lower than W3, `1.29×` lower than W5 repaired).
- **Held-out `validation_v3` (`evidence/validation_deltas_v3.{json,tsv}`, `88/90 OK`):**
  - Standard dynamic (`n=36`): `Ir` MAPE **4.4%**, `L2m_256K` **13.3%**, `DLm_20M` **18.1%**, `Bcm` **96.0%** (entropy shift on synthetic `text-l9` `236.5%` and `fast-l1` `93.9%`; `json` `9.4%`).
  - Mechanism deltas: **17/20 sign match** (e.g., `m0 → m3a DLm_20M` `-79.9%` obs / `-85.0%` pred on `val3-json-l6-12`; `w3 → w6 fresh_swar Ir` `-96.3%` / `-96.0%` on `val3-stored-4`; `w5 → w6 stream_ht Ir` `-5.8%` / `-6.1%` on `val3-json-l6-12`).
  - Two `ERROR` rows: `master_fast_u8_t1` on multi-member corpora (`val3-multimember-16`, `val3-bgzf-64m`; stderr truncated at 200 chars). High relative % errors on tiny denominators (`stored Bcm`, `sub16k`, `tiny`, and `val3-stored-4` `m0_to_m3a_dlm20m` `+617,528.57%`) are retained honestly.

## 4. W3 / W5 / W6 Reconciliation (`PROVISIONAL`) & Disclosed Faults

Under identical v3 boundaries (`wd-256`, `t=10` `streaming`, `PROVISIONAL`): `w3_m3a_1m = 4.56`, `w3_m3a_256k = 5.28`, `w5_highthread_1m = 6.37`, `w6_retained` (`w6_stream_ht_1m`) = `7.12 GB/s`. On `wd-64` `t=20` `streaming`, quarter-chunk `w3_m3a_256k` (`5.10 GB/s`) outpaces `1 MiB` `w6_stream_ht_1m` (`4.78 GB/s`) due to the 10-chunk cap. Fresh `t>=3` `w6_fresh_w3_swar_1m` tracks `w3_m3a_1m` within `+0.03..+0.09 GB/s` on Wikidata.

Three faults remain disclosed without modifying frozen reference trees:
1. **`FAULT-1-MATCH-BEFORE-MEMBER-START`** (`#32` `230aa59`): match distance checked against buffer offset rather than member start in frozen W5 `decode_stream_direct` / fresh `t=1` and W6 `08209bd1`.
2. **`FAULT-2-BGZF-HEADER-OK-OM2`** (`15649f7f`): finder rejected `BFINAL=1` single-block next members, causing `O(M^2)` slowdown on many-small-member BGZF streams in frozen W3/W5/W6 `08209bd1`.
3. **`FAULT-3-INCOMPLETE-DYNAMIC-HUFFMAN`** (`15649f7f`): W3 token table builder accepted incomplete dynamic Huffman codes when CRC matched; strict builder in `w6_retained` costs `<= 0.4%` `Ir`.

## 5. Independent Peer 6 Audit

`research/perf_interface/audits/peer6_v3_and_269128ff_audit.md` returned **`PASS WITH WARNINGS`** (`0` blockers, `4` warnings, `1` info):
- Verified `0`-byte diff on all 8 preserved forecasts, `5/5` triple leakage guard, `0` overlap across 40 corpora, `480/480` readout rows matching raw `269128ff` tarball within `0.00005`, `13/13` projector tests, `34/34` Lean-Rust check, `3/3` `test_score_i9_cal`, zero edits outside `research/perf_interface/`, and clean attribution.
- Warnings `W1`–`W4` documented above (cold `t=1` THP spike on 4-vCPU VM; truncated `ERROR` notes & `val3-stored-4` outlier; `ARCH` combines 13 CP4 constants verbatim plus 3 new unrefit v3 priors; `layout_j_over_d_range` time-ratio vs throughput-ratio convention). `I1` (dead conditional in `price_model_v3.py`) removed before committing CP10.

## 6. Why the Seven Physical Probes Remain Prepared Only

`i9_calibration/PROTOCOL.md` records what `269128ff` resolved (`J/D` layout shift, `4K`/`THP` drop costs, `m3a`/`m0` `minflt`, stream vs fresh scaling, THP multi-thread inversion). What remains unidentified on physical i9-10900K is all W5/W6 paths, isolated per-decode `perf` counters, `dram_exposed_upigz`, loaded L3 latency curve, coherence ping-pong latency, and `t=10/20` THP contention. The seven probes stay **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.
