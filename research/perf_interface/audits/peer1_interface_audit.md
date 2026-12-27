# Independent Peer Review 1: Distillate & Projector Interface

**VERDICT: PASS WITH NOTES**

Scope: independent code, runtime, and evidence audit of `research/perf_interface/` covering `projectors/`, `distillate/`, `DISTORTION_REPORT.md`, retained JSON evidence under `evidence/validation/` and `evidence/projections/`, and repository hygiene. No source files or evidence JSONs were modified.

---

## Summary of Findings

| Severity | Count | Key items |
|---|---:|---|
| `BLOCKER` | 0 | — |
| `WARNING` | 4 | (1) `cg_binary-8` 6A cache/footprint traces truncated inside chunk 0; (2) systematic `critpath` vs VM `mean_active_workers` gaps on `heldout-multimember`, `heldout-stored`, `cg_wd-16` `master`, and `wd-64`; (3) latent SMT scaling bug in `critpath.rs:356-363` (`scale < 1.0` for `physical_cores < active < eff_workers`); (4) `combine.json`/`compute.json` use hardcoded placeholder CPI/instruction hints rather than `core.json` outputs |
| `NOTE` | 8 | Minor rounding discrepancies in `DISTORTION_REPORT.md`, `decoder.rs` minor logging omissions, `critpath.rs` `spawn_us`/overlap-factor nuances, `cap` coupling in `decoder.rs`, `cache.rs` NT-store remote invalidation, `heldout-tiny-64k` size check, `i9_multicore_sweep_note` approximation check, and `PROTOCOL.md` branch-name mention |

---

## 1. `projectors/` Audit

**Test suite:** `cargo test --release --manifest-path research/perf_interface/projectors/Cargo.toml` → **11 passed, 0 failed, 0 ignored** (0.01 s).

### Verified Correct
- **`core_model.rs::combine()` (`src/core_model.rs:696-707`):** Stage-name lookup fix verified. Previously indexed `lat.stages[si]` directly, which misindexed or panicked when `latency::project()` skipped zero-record stages (`src/latency.rs:178`). Now uses `.iter().find(|(name, _)| name == st)` for both `lat` and `lat_l1`, and emits `stage has no memory accesses in log` cleanly. Confirmed in `combine.json`: `replay_resolve` reports absent cleanly on `master_fast_u8_stream_src_small` and `w5_direct_1t_stream_cal_wd2`.
- **`critpath.rs` bounds & modes:** Across all 816 retained configurations in `critpath.json`, **0 bound violations** (`mean_active_workers <= total_threads`, `peak_active_workers <= total_threads`, and `mean_active_workers <= 1.0` for every `n_chunks == 1` config). `cap` backpressure correctly gates `Stage::Pass1` (`t.chunk >= consumed + dag.cap`). Output modes (`streaming_reused`, `fresh_calloc_4k`, `fresh_madv_hugepage`, `fresh_map_hugetlb`) cleanly separate `call_only_us` from `drop_included_us`, and `fresh_madv_hugepage` populates `thp_caveat`.
- **`footprint.rs`:** Fenwick-tree LRU stack distance (`prefix(t) - prefix(t0 + 1)`) accurately computes Mattson reuse distances across `CAPS` from 32 KiB to 20 MiB.
- **`cache.rs` & `latency.rs`:** Hierarchy, LRU/DIP, inclusive/non-inclusive L3, stream prefetcher, fill-buffer / load-buffer / store-buffer replay, and `lib.rs` unit tests are structurally sound.

### Findings
- **`WARNING` — Latent SMT speedup bug (`projectors/src/critpath.rs:356-363`):**
  `time_scale_for_active(active_workers)` computes `(active_workers as f64) / eff_workers.max(1.0)`, where `eff_workers` is calculated from `dag.workers` rather than `active_workers`. With defaults (`physical_cores=10`, `smt_gain=1.22`) and `dag.workers=20`, `eff_workers = 12.2`. When `active_workers = 11` or `12`, the multiplier is `0.9016` or `0.9836` (`< 1.0`), making tasks run *faster* than alone on a physical core. This bug was **not triggered** in retained `critpath.json` (0 `t=20` configs ran faster than `t=10`) only because `max(n_chunks) == 10` (`wd-64.json.gz`), capping concurrent workers at 10. It will trigger on any `>10`-chunk corpus at `workers > 10`.
- **`NOTE` — `mean_active_workers` vs `idle_frac` denominator (`critpath.rs:653-655`):**
  `mean_active_workers` divides `total_work_us` by `decode_wall_us` (including `spawn_us`), whereas `idle_frac` divides by `active_wall = decode_wall_us - spawn_us`. Minor inconsistency when `spawn_us > 0`.
- **`NOTE` — Fresh-mode overlap factor (`critpath.rs:738`):**
  `call_only_us = (decode_wall_us + alloc_touch_us * 0.65).max(alloc_touch_us)` uses a hardcoded `0.65` overlap constant that is uncalibrated until host profiling.
- **`NOTE` — NT-store remote invalidation (`cache.rs:365-377`):**
  `access_nt_store` removes the line from core `c`'s L1/L2 and L3, but does not back-invalidate other cores' L1/L2 under `inclusive_l3`. Negligible for single-core or disjoint-region runs.

---

## 2. `distillate/` Audit & CLI Checks

### Code Inspection (`distillate/src/decoder.rs`)
- **`HuffTable::decode` (`decoder.rs:377-411`):** Properly chains `inp_dep -> main-table e_dep -> subtable e_dep` and returns `e_dep`. Main decode loops (`decoder.rs:1106, 1180, 1434, 1445`) capture and pass `sym_dep`/`dist_dep` into emitted load/store records.
- **6A extinction invariant (`decoder.rs:1071-1092, 1151-1172, 1301-1324`):** Properly tracks live markers via a power-of-2 sliding ring (`live_marker_ring`), fires on stored/literal/match paths only when `chunk_win_out_len >= WINDOW && marker_alive == 0`, asserts `v < 256` on the concrete seed window, and gates 6A OFF in `fresh` mode for `w5 highthread` (`decoder.rs:228`).
- **`ring_u16` rewind (`decoder.rs:1051-1061, 1125-1137, 1269-1298`):** Correctly copies the trailing `WINDOW` entries to `[0..WINDOW)` and resets `ring_cursor = WINDOW` on stored, literal, and match paths.
- **Exactness gate (`decoder.rs:725-772, 1556-1564`):** Independently inflates with `miniz_oxide`, checks CRC-32 and ISIZE, and enforces `full_decoded == ref_out` before writing `.dstl`/`.dag`.
- **`master par_m0` limits (`decoder.rs:775-782`):** Confirmed against `git show master:src/par.rs` (lines 185, 196) and `master:src/main.rs` (single-member `gz_body(&inp, 0)`). Rejects multi-member streams and streams `< 32 KiB`.

### Targeted CLI Checks (all `/tmp` scratch files removed)

| Command | Corpus | Result | Key output |
|---|---|---|---|
| `record --impl w5 --arm highthread --mode stream --threads 4 --chunk-bytes 1048576` | `binary.tar.gz` | `rc=0`, `exact_verified: true` | `chunks=5`, `extinct_6a_chunks=4`, `token_cmds=144086`, `handoff_bytes=985473` |
| `record --impl w5 --arm highthread --mode fresh --threads 4 --chunk-bytes 1048576` | `binary.tar.gz` | `rc=0`, `exact_verified: true` | `extinct_6a_chunks=0` (6A cleanly gated OFF in fresh mode) |
| `record --impl master --arm par_m0 --mode stream --threads 4 --chunk-bytes 131072` | `heldout-tiny-64k.tar.gz` | `rc=0`, `exact_verified: true` | 65,536 B raw (`>= 32 KiB`), 28,040 B gz, `chunks=1`, `direct=true` |
| `record --impl master --arm par_m0 --mode stream --threads 4 --chunk-bytes 131072` | synthetic 16 KiB `.gz` | `rc=1` | `DISTILL_ERROR: master par_m0 rejects streams shorter than 32 KiB window (src/par.rs:185)` |
| `record --impl master --arm par_m0 --mode stream --threads 4 --chunk-bytes 131072` | `heldout-multimember.gz` | `rc=1` | `DISTILL_ERROR: master par_m0 rejects multi-member gzip (structural limit F4)` |

### Findings
- **`NOTE` — `master par_m0` per-chunk vs whole-stream check (`decoder.rs:779`):**
  `master:src/par.rs:185,196` rejects any *individual chunk* shorter than 32 KiB, whereas `decoder.rs:779` only checks `ref_out.len() < WINDOW`. `heldout-tiny-64k.tar.gz` is 64 KiB raw (`>= 32 KiB`), so acceptance with `n_chunks=1` is accurate.
- **`NOTE` — Minor `dstl` logging omissions in `decoder.rs`:**
  Stored-block `ring_u16` rewind (lines 1051–1058) updates `ops.ring_rewinds` without emitting `log.copy(...)` (unlike literal/match rewinds); non-direct stored blocks still emit `log.copy` targeting `regs.out` (line 1029); and trailing/extinction sentinel pushes (lines 1078, 1158, 1310, 1341) omit `log.st(regs.tok_cmds, ...)`. Does not affect decode exactness or `cost_ops`.
- **`NOTE` — `cap` coupled to output mode (`decoder.rs:1596`):**
  `cap = chunks_meta.len()` in `fresh` mode vs `threads + 2` in `stream` mode. On `wd-64.json.gz` (`n_chunks=10`), this gives `w5_highthread` at `t=4` lower `call_only_us` in `fresh_madv_hugepage` (`21,101.1 µs`) and `fresh_map_hugetlb` (`20,795.8 µs`) than in `streaming_reused` (`21,828.1 µs`), while `drop_included_us` remains higher (`24,120.6` / `23,815.3` vs `21,828.1 µs` due to `drop_munmap_us = 3,019.5 µs`).

---

## 3. Evidence JSONs & `DISTORTION_REPORT.md` Audit

### Validation Checks A, B, C
- **Check A (`check_a_simulator.json`):** Table values match raw JSON across all 5 cases (`ir_diff_pct`: `+0.0117%` to `+0.0362%`; `d1_diff_pct`: `-0.1427%` to `+0.0201%`; `ll_256k_diff_pct`: `-1.6008%` to `-0.1210%`; `ll_20m_diff_pct`: `+0.0055%` to `+0.0175%`).
- **Check B (`check_b_semantic_vs_lackey.json`):** All 5 cases have `lackey_stage_isolated: true`. Every reported line count, page count, access count, delta (`-47.38%`, `-49.28%`, `-2.90%`, `-2.68%`, `-32.51%`), and real `w3`/`w5` working-set ratio (`4.77×` on `source-small`, `6.71×` on `cal_wd-2`) matches raw JSON exactly.
- **Check C (`check_c_distortion.json`):** Cachegrind table and shuffled paired wall-clock table match raw JSON exactly (`event_drop_med_us = 444.55 µs` vs `event_call_med_us = 16,403.91 µs` on `w5_ht_fresh_t4_wd16`).
- **`NOTE` — Minor prose rounding in `DISTORTION_REPORT.md`:**
  - Line 33 writes `+0.006% to +0.017%` for `LL20M`, while the table shows `+0.005%` to `+0.018%` and raw JSON is `0.0055%` to `0.0175%`.
  - Line 91 writes `≤0.05% D1m`, while raw `w3_m3a_stream_t1_wd16` is `-0.0546%`.
  - Line 90 writes `~1–3 ms fixed overhead`, while measured `traced_med_ms - uninst_med_ms` spans `0.13 ms` to `1.75 ms` (`traced_med_ms - event_call_med_us` spans up to `3.60 ms` including startup/IO).

### `cache.json` & `footprint.json`
- **`WARNING` — `cg_binary-8` 6A ON/OFF cache comparison truncated inside chunk 0:**
  `cache.json` includes `w3_m3a_comp_stream_bin8`, `w5_ht_stream_bin8`, and `w5_ht_fresh_bin8`, and `footprint.json` shows `meta.extinct_6a_chunks = 0 / 3 / 0` with `handoff_bytes` dropping from `3,708,574` to `657,915` (`5.6×`) and `aux_bytes_peak` from `1,539,897` to `195,366` (`7.9×`). However, **all three records have `truncated: true`** at `--max-recs 1,500,000`. As a result, `w3_m3a_comp_stream_bin8` and `w5_ht_stream_bin8` are **byte-for-byte identical** in `cache.json` (`DRAM=0, L3=26849, L2=13090, L1=1534861, load_rec_L2miss=9097, line_acc=1574800`) and `footprint.json` (`lines=26977, KiB=1686.1`), because tracing stopped before chunks 1–3 where 6A fires. `w5_ht_fresh_bin8` differs (`DRAM=139520`, `lines=139511`) only due to `alloc_touch` / cold first-touch pass, not 6A. (`w5_ht_stream_multimember` is also `truncated: true`.) Re-run with a higher or unbounded `--max-recs` (or per-chunk sampling starting at chunk 1) before citing `cg_binary-8` cache-level 6A numbers.
- **`NOTE` — `i9_multicore_sweep_note`:** Present in `cache.json` and accurately explains the representative per-core row (`log c-1`). Spot-checking `c * DRAM_per_core` against exact `# cache:` aggregate `DRAM fills` agrees within `0.02%–3.0%` (`master c=4`: `3,960` vs `4,003`; `master c=10`: `419,650` vs `419,230`; `w3 c=4`: `556` vs `573`; `w5_ht_fresh c=4`: `170,404` vs `170,442`).

### `core.json`, `compute.json`, `combine.json`
- **`core.json`:** Verified both `skylake` and `sapphirerapids` models with `rc=0` and empty stderr for `master` (6 syms, 7 rows), `w3` (5 syms, 19 rows), and `w5` (6 syms, 62 rows).
- **`WARNING` — Hardcoded inputs in `compute.json` / `combine.json`:**
  `run_projectors.py:340-357` feeds fixed `--core` CPIs (`huff_decode=11.0`, `replay_resolve=6.0`, `crc=0.12`) into `combine` and heuristic instruction multipliers into `compute`, rather than deriving them from `core.json`'s `llvm-mca-18` results. Outputs are structurally valid demonstrations of the projectors, not calibrated `core.json` joins.

### `critpath.json` Coverage & Comparison Against `active_workers_vm.json`
- **Config counts verified:** `70/70` on `binary.tar.gz`, `wd-64.json.gz`, and 9 other corpora; `46/70` on `heldout-multimember.gz` (`master par_m0`'s 24 configs honestly excluded).
- **`WARNING` — Systematic `mean_active_workers` divergences vs uninstrumented VM (`os.wait4` `cpu/wall`):**

| Corpus | Impl | Mode | `t` | VM `w_eff` | VM wall (ms) | `critpath` `w` | `n_chunks` | Delta (`cp - vm`) | Ratio (`cp/vm`) | Root cause |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `cg_wd-16` | `master` | `stream` | 2 | 1.718 | 31.45 | **0.907** | 3 | −0.811 | 0.53× | Unpipelined `cp_coherence_us = 8,545.7 µs` (43% of wall) on full `sym_u16_buf` |
| `cg_wd-16` | `master` | `stream` | 4 | 1.787 | 29.68 | **0.907** | 3 | −0.880 | 0.51× | Same; pushes `mean_active_workers < 1.0` despite 3 chunks |
| `cg_wd-16` | `w3` | `stream` | 4 | 1.782 | 24.64 | 1.478 | 3 | −0.304 | 0.83× | Close (placeholder durations + coherence) |
| `cg_wd-16` | `w5` | `stream` | 4 | 1.490 | 21.38 | 1.551 | 3 | +0.061 | 1.04× | Close |
| `cg_wd-16` | `w5` | `fresh` | 4 | 1.837 | 19.99 | 1.551 | 3 | −0.286 | 0.84× | Close |
| `wd-64` | `w3` | `stream` | 4 | 2.859 | 50.81 | **3.556** | 10 | +0.697 | 1.24× | Over-predicts parallelism (placeholder stage costs, no host contention) |
| `wd-64` | `w3` | `fresh` | 4 | 2.666 | 50.61 | **3.716** | 10 | +1.050 | 1.39× | Same (identical DAG to `w5 fresh`) |
| `wd-64` | `w5` | `stream` | 4 | 2.714 | 47.92 | **3.481** | 10 | +0.767 | 1.28× | Same |
| `wd-64` | `w5` | `fresh` | 4 | 2.644 | 58.51 | **3.716** | 10 | +1.072 | 1.41× | Same (`cap=10`, 6A gated OFF) |
| `wd-64` | `master` | `stream` | 4 | 2.973 | 66.24 | **2.439** | 10 | −0.534 | 0.82× | Serial `sym_u16_buf` coherence penalty |
| `heldout-multimember` | `w3` | `stream` | 4 | 1.264 | 11.39 | **3.010** | 10 | +1.746 | **2.38×** | Flat DAG lacks inter-member serialization barrier |
| `heldout-multimember` | `w3` | `fresh` | 4 | 0.964 | 10.09 | **2.863** | 10 | +1.899 | **2.97×** | Real binaries decode members sequentially |
| `heldout-multimember` | `w5` | `stream` | 4 | 0.956 | 7.10 | **2.902** | 10 | +1.946 | **3.04×** | Real binaries decode members sequentially |
| `heldout-multimember` | `w5` | `fresh` | 4 | 0.958 | 7.16 | **2.863** | 10 | +1.905 | **2.99×** | Real binaries decode members sequentially |
| `heldout-stored` | `w3` | `stream` | 4 | 2.512 | 43.52 | **1.000** | 1 | −1.512 | **0.40×** | `find_dynamic_block()` only matches `BTYPE=2`, emits `n_chunks=1` |
| `heldout-stored` | `w3` | `fresh` | 4 | 2.478 | 51.49 | **1.000** | 1 | −1.478 | **0.40×** | Same |
| `heldout-stored` | `w5` | `stream` | 4 | 1.518 | 11.47 | **1.000** | 1 | −0.518 | **0.66×** | Same (note real `w5` wall regressed 6.83 → 11.47 ms at `t=4`) |
| `heldout-stored` | `w5` | `fresh` | 4 | 1.514 | 14.10 | **1.000** | 1 | −0.514 | **0.66×** | Same |

*(Additional cross-check: on `binary.tar.gz` at `t=4` `stream`, `w3` `2.539` vs `3.071`, `w5` `2.236` vs `3.454`, `master` `2.557` vs `1.932` — same direction as `wd-64`. On `source.tar.gz` and `heldout-small-1m.tar.gz`, `n_chunks=1` matches `w_eff ≈ 0.92–1.05`.)*

---

## 4. Attribution & Repository Hygiene

- **`git diff master -- Justfile bench/ src/`:** Empty (0 lines). Production code, `Justfile`, `bench/workstation-queue.txt`, and `master` are completely untouched.
- **Attribution scan across `research/perf_interface/` (excluding `target/`):** Zero AI/model/tool attribution strings found. The only substring match outside code identifiers (`ring_cursor`) and VM filesystem paths (`/home/antigravity/...`) is a literal reference to an existing upstream PR branch name (`claude/project-thread-ic1szz` for PR `#24`) in `research/perf_interface/i9_calibration/PROTOCOL.md:51`.

---

## 5. Resolution of Findings (Pre-CP3 Commit)

1. **`WARNING` 1 (`cg_binary-8` 6A truncation):** Resolved. Re-ran `w3_m3a_comp_stream_bin8`, `w5_ht_stream_bin8`, and `w5_ht_fresh_bin8` untruncated (`--max-recs 12000000`, `truncated: false`). Now `cache.json` and `footprint.json` genuinely separate all three: `w3` (`extinct_6a=0`, `DRAM=422`, `L2m_ld=163,444`), `w5 stream` (`extinct_6a=3`, `DRAM=3,781`, `L2m_ld=201,044`), and `w5 fresh` (`extinct_6a=0`, `DRAM=208,865`, `L2m_ld=162,778`).
2. **`WARNING` 2 (`critpath` vs VM `mean_active_workers` gaps):** Recorded explicitly and carried forward into CP4 reconciliation (`RECONCILIATION.md` documents the inter-member serialization barrier missing on `heldout-multimember`, `find_dynamic_block` returning `n_chunks=1` on `heldout-stored`, and unpipelined `sym_u16_buf` coherence on `master par_m0`).
3. **`WARNING` 3 (SMT `time_scale_for_active` bug):** Resolved in `projectors/src/critpath.rs` — now computes `eff_active` at the instantaneous `active_workers` count and clamps the slowdown factor to `>= 1.0`. Rebuilt with 0 warnings; 11/11 unit tests pass.
4. **`WARNING` 4 (`compute.json`/`combine.json` placeholder CPIs):** Annotated explicitly via `_note` fields in both JSONs; CP4 reconciliation joins `core.json` `llvm-mca-18` outputs directly.
5. **`NOTE` (rounding in `DISTORTION_REPORT.md`):** Updated `LL20M` prose (`+0.0055% to +0.0175%`), `D1m` bound (`<= 0.055%`), and traced-vs-uninst wall delta (`0.13-1.75 ms`).

