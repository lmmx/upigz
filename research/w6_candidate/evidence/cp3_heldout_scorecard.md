# W6-CP3 Zero-Refit Held-Out Validation Scorecard

- **Source SHA-256 Lock:** Verified exact match to W6-CP2 freeze (`9` files, ZERO post-freeze code edits).
- **Corpora:** `25` unseen (`12` v1 + `13` v2). Cachegrind skipped ONLY on `wd-256` (268 MiB raw); `wd-256` fully covered by correctness + sequential `os.wait4`.
- **Runtime:** `300.8s`. CG errors: `0`. Stress failures: `0`.

## Frozen Rule Scorecard (`F1`–`F12`, Zero Refit)
| Rule | Status | Passed / Checked | Observed Range | Frozen Interval |
|---|---|---:|---|---|
| `F1_lowthread_parity` | **FAIL** | 78/80 | `[-3.413, 0.029]` | `[-0.5, 0.5]` |
| `F2_small_bypass_parity` | **PASS** | 28/28 | `[0.0, 0.028]` | `[-0.5, 0.5]` |
| `F3_ht_fresh_dynamic_parity_Ir` | **PASS** | 20/20 | `[1.319, 2.19]` | `[-1.5, 4.0]` |
| `F3_ht_fresh_dynamic_parity_DLmw256K` | **FAIL** | 19/20 | `[-0.914, 5.28]` | `[-12.0, 5.0]` |
| `F4_ht_fresh_stored_win` | **FAIL** | 2/4 | `[-96.38, -95.772]` | `[-96.0, -85.0]` |
| `F5_ht_fresh_mixed_win` | **PASS** | 2/2 | `[-82.878, -82.846]` | `[-90.0, -15.0]` |
| `F6_ht_stream_notify_all` | **PASS** | 90/90 | `[1, 1]` | `[1.0, 1.0]` |
| `F7_ht_stream_ctxsw_cut` | **FAIL** | 51/52 | `[-93.51, -5.88]` | `[-95.0, -15.0]` |
| `F8_ht_stream_dlmw256k_win` | **FAIL** | 36/40 | `[-39.498, 12.113]` | `[-45.0, -5.0]` |
| `F9a_ht_stream_fixed_cb_ir` | **PASS** | 20/20 | `[-16.271, 4.218]` | `[-22.0, 5.0]` |
| `F9b_ht_stream_adaptive_ir` | **FAIL** | 19/20 | `[-16.266, 16.062]` | `[-22.0, 15.0]` |
| `F10_ht_stream_stored_ir` | **PASS** | 8/8 | `[-32.83, -19.387]` | `[-35.0, -5.0]` |
| `F11_multimember_worker_cap` | **FAIL** | 0/6 | `[1, 11]` | `[0.0, 0.0]` |
| `F12_correctness_exactness` | **PASS** | 460/460 | `[0, 0]` | `[0, 0]` |

## Out-of-Interval Observations (Reported Honestly — Zero Refit)
### `F1_lowthread_parity` (2 miss(es))
- `{"corpus": "val2-multimember-large", "mode": "stream", "t": 2, "delta_pct": -0.8054}`
- `{"corpus": "val2-multimember-large", "mode": "fresh", "t": 2, "delta_pct": -3.4125}`
### `F3_ht_fresh_dynamic_parity_DLmw256K` (1 miss(es))
- `{"corpus": "cg_heldout-docs-8", "t": 10, "delta_pct": 5.28}`
### `F4_ht_fresh_stored_win` (2 miss(es))
- `{"corpus": "val2-stored-6", "t": 4, "delta_pct": -96.38}`
- `{"corpus": "val2-stored-6", "t": 10, "delta_pct": -96.345}`
### `F7_ht_stream_ctxsw_cut` (1 miss(es))
- `{"corpus": "w3_binary", "arm": "w6_candidate", "t": 10, "delta_pct": -5.88, "a_ctxsw": 144.0, "b_ctxsw": 153.0}`
### `F8_ht_stream_dlmw256k_win` (4 miss(es))
- `{"corpus": "cg_heldout-docs-8", "arm": "w6_candidate", "t": 10, "delta_pct": -1.982}`
- `{"corpus": "cg_heldout-elf-l9-8", "arm": "w6_candidate", "t": 10, "delta_pct": -0.859}`
- `{"corpus": "w3_binary", "arm": "w6_candidate", "t": 10, "delta_pct": 12.113}`
- `{"corpus": "val2-fast-l1-10", "arm": "w6_candidate", "t": 10, "delta_pct": -3.13}`
### `F9b_ht_stream_adaptive_ir` (1 miss(es))
- `{"corpus": "cg_heldout-logs-l1-8", "t": 10, "delta_pct": 16.062}`
### `F11_multimember_worker_cap` (6 miss(es))
- `{"corpus": "heldout-multimember", "t": 4, "cb": 65536, "delta_pct": 3, "w6_ctxsw": 127.0, "w5_ctxsw": 194.0, "w6_wall_ms": 16.51, "w5_wall_ms": 19.739}`
- `{"corpus": "heldout-multimember", "t": 10, "cb": 65536, "delta_pct": 9, "w6_ctxsw": 413.0, "w5_ctxsw": 670.0, "w6_wall_ms": 19.784, "w5_wall_ms": 26.41}`
- `{"corpus": "heldout-multimember", "t": 20, "cb": 65536, "delta_pct": 11, "w6_ctxsw": 447.0, "w5_ctxsw": 1354.0, "w6_wall_ms": 22.226, "w5_wall_ms": 38.589}`
- `{"corpus": "val2-multimember-large", "t": 4, "cb": 1048576, "delta_pct": 1, "w6_ctxsw": 5.0, "w5_ctxsw": 136.0, "w6_wall_ms": 15.633, "w5_wall_ms": 22.52}`
- `{"corpus": "val2-multimember-large", "t": 10, "cb": 1048576, "delta_pct": 1, "w6_ctxsw": 5.0, "w5_ctxsw": 518.0, "w6_wall_ms": 16.404, "w5_wall_ms": 41.845}`
- `{"corpus": "val2-multimember-large", "t": 20, "cb": 1048576, "delta_pct": 1, "w6_ctxsw": 8.0, "w5_ctxsw": 1103.0, "w6_wall_ms": 16.823, "w5_wall_ms": 40.683}`
