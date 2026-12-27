# W6-CP2 Frozen Pre-Held-Out Forecasts

- **Status:** `FROZEN BEFORE HELD-OUT EXECUTION` (`validation_v1_touched: false`, `validation_v2_touched: false`).
- **i9-10900K Projections:** `PROJECTED — UNVALIDATED UNTIL PHYSICAL i9 RUN (NO REFIT ON 832366c2)`.

## 1. Locked W6-CP2 Dispatch (Zero Corpus Sniffing)
| Mode | `t = 1` | `t = 2` | `t >= 3` (`gz < 2*cb`) | `t >= 3` (`gz >= 2*cb`) |
|---|---|---|---|---|
| `stream` | `w5/direct_1t` | `w5/split_direct_2t` (`>=1 MiB`) | `w5/direct_1t` | `w6/stream_ht_cp2`: `M1` (`R192K` + slice `l2_copy`) + `M2` (split CVs, targeted `notify_one`, fused scope, multi-member cap) + `M4` (`b0` SWAR) + `M5` (zero-copy `DirectDecoder` Chunk 0) + adjusted `M3a` (floor `512 KiB`, only if `n_caller < t`) |
| `fresh` | `w5/direct_1t` | `w5/split_direct_2t` (`>=1 MiB`) | `w5/direct_1t` | `w6/fresh_w3_swar_b0`: exact retained W3 `m3a_lin_composed` + `W6-M4` (`b0` SWAR) + `repaired_gzip`, `FixedCaller` |

**Rejected (kept as explicit ablations only):** `W6-M3b` (`FixedQuarter256k`), `W6-M3a` on `fresh`, `W6-M6a` (`l2_affinity`), `W6-M6b` (fresh LPT), `W6-M7` (fresh flat-window single-queue). **Conditional ablation:** `W6-M2c` (`persistent_pool`).

## 2. Falsifiable Pre-Held-Out Prediction Rules (12 v1 + 13 v2 Corpora)
| ID | Scope | Baseline | Metric | Frozen Prediction |
|---|---|---|---|---|
| `F1_lowthread_parity` | All v1+v2 corpora, t in {1, 2}, stream & fresh | `w5_candidate` | Ir delta (%) | `[-0.5, 0.5]` |
| `F2_small_bypass_parity` | small_bypass corpora (gz < 2*caller_cb), t in {4, 10, 20}, stream & fresh | `w5_candidate` | Ir delta (%) | `[-0.5, 0.5]` |
| `F3_ht_fresh_dynamic_parity` | dynamic_ht corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed) | `w3_m3a_lin_composed` | Ir delta (%) and DLmw_256K delta (%) | `Ir [-1.5, 4.0], DLmw_256K [-12.0, 5.0]` |
| `F4_ht_fresh_stored_win` | stored_only corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed) | `w3_m3a_lin_composed` | Ir delta (%) | `[-96.0, -85.0]` |
| `F5_ht_fresh_mixed_win` | stored_mixed corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed) | `w3_m3a_lin_composed` | Ir delta (%) | `[-90.0, -15.0]` |
| `F6_ht_stream_notify_all` | Single-member dynamic_ht/stored_only HT stream, t in {4, 10, 20} | `w5_highthread` | notify_all_calls per member | `exact 1` |
| `F7_ht_stream_ctxsw_cut` | dynamic_ht HT stream, t in {10, 20} | `w5_highthread` | ctxsw delta (%) | `[-95.0, -15.0]` |
| `F8_ht_stream_dlmw256k_win` | dynamic_ht single-member HT stream, t in {4, 10} | `w5_highthread` | DLmw_256K delta (%) | `[-45.0, -5.0]` |
| `F9a_ht_stream_fixed_cb_ir` | dynamic_ht single-member HT stream, t in {4, 10} (w6_stream_ht vs w5_highthread) | `w5_highthread` | Ir delta (%) | `[-22.0, 5.0]` |
| `F9b_ht_stream_adaptive_ir` | dynamic_ht single-member HT stream, t in {4, 10} (w6_candidate vs w5_highthread) | `w5_highthread` | Ir delta (%) | `[-22.0, 15.0]` |
| `F10_ht_stream_stored_ir` | stored_only HT stream, t in {4, 10, 20} (w6_stream_ht and w6_candidate vs w5_highthread) | `w5_highthread` | Ir delta (%) | `[-35.0, -5.0]` |
| `F11_multimember_worker_cap` | multimember HT streams (w6_stream_ht vs w5_highthread), t in {4, 10, 20} | `w5_highthread` | spawned_workers_max | `<= 0` |
| `F12_correctness_exactness` | All 12 v1 + 13 v2 corpora, all arms, t in {1, 2, 4, 10, 20}, fresh & stream | `n/a` | SHA-256 mismatch / panic / hang count | `exact 0` |

## 3. Metadata-Only Validation Dispatch Plan
| Corpus | Split | Category | `gz_bytes` | `caller_cb` | `t=4` stream cb | `t=10` stream cb | `t=20` stream cb | `t>=3` fresh path |
|---|---|---|---:|---:|---:|---:|---:|---|
| `cg_heldout-docs-8` | `validation` | `dynamic_ht` | 3,473,493 | 1,048,576 | 1,048,576 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `cg_heldout-elf-l9-8` | `validation` | `dynamic_ht` | 2,518,955 | 1,048,576 | 629,738 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `cg_heldout-logs-l1-8` | `validation` | `dynamic_ht` | 2,104,800 | 1,048,576 | 526,200 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `heldout-multimember` | `validation` | `multimember` | 782,569 | 65,536 | 65,536 | 65,536 | 65,536 | `w6/fresh_w3_swar_b0` |
| `heldout-small-1m` | `validation` | `small_bypass` | 285,980 | 262,144 | 262,144 | 262,144 | 262,144 | `w5/direct_1t` |
| `heldout-stored` | `validation` | `stored_only` | 4,194,652 | 1,048,576 | 1,048,576 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `heldout-tiny-64k` | `validation` | `small_bypass` | 28,040 | 65,536 | 65,536 | 65,536 | 65,536 | `w5/direct_1t` |
| `heldout-wd-tail` | `validation` | `dynamic_ht` | 10,082,923 | 1,048,576 | 1,048,576 | 1,048,576 | 524,288 | `w6/fresh_w3_swar_b0` |
| `w3_binary` | `validation` | `dynamic_ht` | 4,914,340 | 1,048,576 | 1,048,576 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `w3_source` | `validation` | `small_bypass` | 387,871 | 1,048,576 | 1,048,576 | 1,048,576 | 1,048,576 | `w5/direct_1t` |
| `wd-256` | `validation` | `dynamic_ht` | 40,095,641 | 1,048,576 | 1,048,576 | 1,048,576 | 1,048,576 | `w6/fresh_w3_swar_b0` |
| `wd-64` | `validation` | `dynamic_ht` | 10,152,896 | 1,048,576 | 1,048,576 | 1,048,576 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-bin-elf-10` | `validation_v2` | `dynamic_ht` | 17,668,079 | 1,048,576 | 1,048,576 | 1,048,576 | 883,403 | `w6/fresh_w3_swar_b0` |
| `val2-dense-l9-10` | `validation_v2` | `dynamic_ht` | 2,562,187 | 1,048,576 | 640,546 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-docs-12` | `validation_v2` | `dynamic_ht` | 2,322,742 | 1,048,576 | 580,685 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-fast-l1-10` | `validation_v2` | `dynamic_ht` | 3,506,752 | 1,048,576 | 1,048,576 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-jsonl-16` | `validation_v2` | `dynamic_ht` | 3,125,483 | 1,048,576 | 781,370 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-large-48m` | `validation_v2` | `dynamic_ht` | 9,405,111 | 1,048,576 | 1,048,576 | 940,511 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-mixed-stored-dyn-6` | `validation_v2` | `stored_mixed` | 3,732,084 | 1,048,576 | 1,048,576 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-multimember-large` | `validation_v2` | `multimember` | 2,482,246 | 1,048,576 | 620,561 | 524,288 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-pylib-10` | `validation_v2` | `small_bypass` | 1,903,805 | 1,048,576 | 1,048,576 | 1,048,576 | 1,048,576 | `w5/direct_1t` |
| `val2-short-bypass-1500k` | `validation_v2` | `small_bypass` | 1,710,817 | 1,048,576 | 1,048,576 | 1,048,576 | 1,048,576 | `w5/direct_1t` |
| `val2-stored-6` | `validation_v2` | `stored_only` | 6,291,959 | 1,048,576 | 1,048,576 | 629,195 | 524,288 | `w6/fresh_w3_swar_b0` |
| `val2-sub32k-16k` | `validation_v2` | `small_bypass` | 3,347 | 65,536 | 65,536 | 65,536 | 65,536 | `w5/direct_1t` |
| `val2-tiny-48k` | `validation_v2` | `small_bypass` | 9,549 | 65,536 | 65,536 | 65,536 | 65,536 | `w5/direct_1t` |

## 4. Unvalidated i9-10900K (10C/20T) Projection (`wd-64`, 5 Distinct Boundaries, Zero Refit)
- Frozen `wd-64 t=10` `w5_highthread` streaming anchor (CP9): `6.725` GB/s `[4.582, 8.457]`.
- Instruction-only scaled W6 `w6_stream_ht` (`cal Ir Δ`: `cg_wd-16=-4.90%`, `synth_dyn_16m=+2.40%`): `6.81` GB/s `[4.475, 8.892]` *(excludes unmodeled i9 gains from `-55..-80% ctxsw`, `-23% DLmw_256K`, and `notify_all=1`)*.
- `fresh_4k_call` (`wd-64 t=10`, W6 = W3 + SWAR `b0`): `2.746` GB/s `[1.838, 3.683]`.
- `fresh_4k_drop` (`wd-64 t=10`, W6 = W3 + SWAR `b0`): `2.444` GB/s `[1.613, 3.397]`.
- `fresh_thp_call` / `fresh_thp_drop`: exact parity with retained W3 `m3a_lin_composed` (measure directly on physical i9).

## 5. What a Future Physical i9-10900K Test Would Decide
- Does W6-M1 exact R192K ring recover L2 residency on i9-10900K at t=10 (1 thread/core) vs t=20 (2 SMT siblings sharing 256 KiB L2)?
- How much of the 832366c2 streaming gap (IPC 1.37 at t=10 / 0.82 at t=20, 99k/237k ctxsw) is closed by W6-M2 split CVs + targeted notify_one + fused scope + multi-member cap?
- Does W6-M5 zero-copy DirectDecoder Chunk 0 lower real i9 wall time and tail latency (p95/p50) without stalling worker startup?
- Does adjusted W6-M3a (floor 512 KiB, only when n_caller < t) match or beat FixedCaller on wd-64 / wd-256 without causing binary/stored regression?
- Does lazy W6-M2c PersistentPool justify its Drop/Arc overhead on real multi-member streams and repeated-call CLI/library workloads?
- Does W6-M4 (SWAR b0) keep dynamic-stream overhead <1% on real i9 hardware while cutting stored/mixed wall time?
