# Preregistered Minimal i9-10900K Calibration Protocol

> **STATUS: PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.**
> **DO NOT RUN OR QUEUE WHILE FROZEN W3 QUALIFICATION (PR `#24`, commits `ce34024c` / `e08462a3`) IS PENDING OR ACTIVE.**
> This directory is **not** wired into `Justfile` or `bench/workstation-queue.txt`.

The availability statements below describe CP11. The [v5 results](../V5_REPORT.md)
also use the later W6 archive at `8f1a13e9`, which includes W5 controls.
That archive did not run this PMU protocol. [Replay both layouts
offline](#cfar-v5-offline-replay) to check the grid and scorer.

## Purpose

The CFAR performance interface (`research/perf_interface/`) validates cache simulation accuracy
(Check A: ≤0.14% D1, ≤0.06% 20M LL), semantic distillate footprint (Check B: −1.64% to −2.85% on
W5 direct/HT pools, +5.82% to +7.14% on W3 M3a pools and `master` `fast_u8`), and instrumentation
distortion (Check C: ≤0.65% `Ir`, ≤0.15% `D1`, ≤0.55% `LL`) on the 4-vCPU cloud VM.

## What `832366c2` Already Observed vs What Remains Unmeasured

The overnight W3 physical i9-10900K receipt (`832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba`,
`i9-qual-overnight/20261227T013206Z.tar.gz`) already measured **W3 `m3a_lin_composed`** (`Track B VALID_PASS`, `Track A VALID_PASS`, M3a variability persists in 8/48 cells):
- **Clock:** `ghz ≈ 4.89–4.90 GHz` all-core (`d1-*.perf`).
- **Drop cost:** `calloc_4k` physical `drop_ns_b = 0.049–0.060 ns/B`; `madv_hugepage` physical `drop_ns_b = 0.0016–0.0019 ns/B` (~30× lower than 4 KiB).
- **W3 `d1` aggregate IPC & tail:** `d1-default-10-stream` `IPC = 1.37` (vs `2.264` `llvm-mca` prior), `d1-default-20-stream` `IPC = 0.82` with `ctxsw` jumping `99k → 237k` and `cache-misses` `9.06B → 10.86B`.

**What valid two-layout physical i9 receipt `269128ff` (`i9-physical/20261227T055836Z.tar.gz`, 67,536 samples) additionally resolved (zero refit):**
- **Branch-alignment `J/D` layout shift:** Candidate `[0.99723, 1.02054]` (`<= 2.05%`), control `[0.99754, 1.0293]` (`<= 2.93%`) — well inside the `±8.5%` resolution floor, ruling out JCC alignment as the cause of CP9's `34.46%` MAPE.
- **Fresh `4K` vs `THP` drop costs:** `calloc_4k` `drop_ns_b = 0.0281–0.0467 ns/B` vs `madv_hugepage` `drop_ns_b = 0.0015–0.0056 ns/B` (`~0.0016 ns/B` on `wd-256`, ~28× lower than CP9's hardcoded `0.045 ns/B`).
- **Fresh `minflt` aux-buffer gap:** `m3a_lin_composed` faults `82,303–83,577` pages on `wd-256` vs `m0_branchless_composed` `250,651–251,435` (~3× more).
- **Stream vs fresh high-thread scaling:** On `wd-256`, `stream` (`broadcast_coord`) regresses `6.64 → 6.27 GB/s` (`cpu_ms 357.6 → 736.4 ms`) from `t=10 → 20`, whereas `fresh` (`lockfree_fresh`) scales `5.90 → 7.15 GB/s` (`cpu_ms 376.3 → 574.7 ms`).
- **THP multi-thread contention inversion:** `madv_hugepage` call is faster than `calloc_4k` at `t=1,4` (`1.12–1.14×` on Wikidata) but slower at `t=10,20` (`0.92×` at `t=10`, `0.73×` at `t=20` on `wd-256`).

**Still unmeasured on physical i9-10900K (the 7 probes below remain `PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`):**
- **All W5 `cc8d2643` and W6 `08209bd1`/`15649f7f` paths** (`w5_direct_1t`, `w5_split_direct_2t`, `w5_highthread`, `w6_stream_ht`, `w6_fresh_w3_swar`, `w3_fast_bce_direct`).
- **Isolated `perf` counters per decode** (`cycles`, `instructions`, `branch-misses`, `LLC` misses).
- **The 7 micro-probes below** (idle/loaded L3 curve, coherence ping-pong, isolated `alloc_drop`, `default` vs `jcc32` alignment pairs, and `t=6` vs `t=7` `dram_exposed`).

## The 7 Unidentified Hardware Parameters

| # | Parameter | Why VM / CG / MCA cannot identify it | Provisional prior & provenance | Measured by (`run_i9_cal.sh`) |
|---|---|---|---|---|
| 1 | `dram_exposed_upigz` | True-LRU spill counts transfer, hardware prefetcher hiding does not | `0.131` (mibz2 Open 6–7T) to `1.0` (unhidden worst case) | `perf stat` LLC miss vs cycle delta across `t ∈ {1, 6, 7, 10}` warm pool |
| 2 | `l3_latency_vs_request_rate` | Ring-bus queueing curve depends on physical L3 slices & total request rate (not core count alone) | `11.0–24.6 ns` (`k=1..10`, mibz2 pointer-chase probe) | `probe_l3_k{1,2,4,6,8,10}.tsv` + 8-lane loaders (`loader_k*.tsv`) + `perf` `LLC.REFERENCE` |
| 3 | `per_stage_core_cycles_ipc_badspec` | `llvm-mca` misses front-end µop-cache/JCC/move-elim & Callgrind mispredict error (`832366c2` saw `IPC=1.37` on W3 `d1-default-10-stream` vs `2.264` MCA prior) | `Skylake dispatch=4` core projector + Callgrind branch sim | `perf stat` (`cycles`, `instructions`, `branches`, `branch-misses`) for `master`, W3, W5 (`default` + `jcc32`) |
| 4 | `coherence_handoff_ns_per_line` | VM hypervisor scheduling inflates cross-core latency (`107.7 ns` on cloud VM) | `40 ns` (`196 cyc` @ 4.9 GHz, provisional) | `coherence_pingpong` in `probe_idle.tsv` |
| 5 | `pf_4k_lock_ns(t)` & `madv_hugepage` tail | `mmap_lock` / zone-lock scaling depends on physical core count & kernel (`832366c2` fresh `t=10/20` beat CP4's `300 ns/4K` ceiling) | `100 / 300 / 600 ns` per 4 KiB fault (`opt/mid/pess`) | `alloc_drop` (`t ∈ {1, 2, 4, 10}`) + `fresh_t10` `perf stat` |
| 6 | `munmap_ns_per_byte(t)` | TLB shootdown scales with physical active cores (`832366c2` observed `0.049–0.060 ns/B` 4K, `0.0016–0.0019 ns/B` THP) | `0.025 / 0.045 / 0.070 ns/B` (provisional) | `alloc_drop` `drop_ns_b` (`t ∈ {1, 2, 4, 10}`) |
| 7 | `freq_ghz(t)` & `smt_factor(20)` | Thermal/all-core turbo curve & Comet Lake HT gain on upigz loops (`832366c2` saw `4.89 GHz` all-core & `t=10→20` stream collapse) | `5.2 GHz` (1T) / `4.9 GHz` (all-core), SMT `1.22×` | `ghz` in `probe_idle.tsv` + `cycles / wall` at `t ∈ {1, 10, 20}` |

## Legacy v2 `cc8d2643` Selected-Path & Ablation Mapping (`wd-64`, `cb=1 MiB`)

Each legacy cell in `legacy_v2/` and `predictions_frozen.json` (`upigz-i9-cal-frozen-predictions-v2`)
carries an explicit `dispatch_role` and `actual_resolved_path`:

| Cell label | CLI arm | `mode` / `t` | `actual_resolved_path` (`cc8d2643`) | `dispatch_role` |
|---|---|---|---|---|
| `master_fast_u8_t1` | `master_fast_u8` | `stream` / `1` | `master/fast_u8` | `control` |
| `w3_fast_bce_direct_stream_t1` | `w3_fast_bce_direct` | `stream` / `1` | `w3/w3_fast_bce_direct` | `control` |
| `w3_m3a_stream_t{1,4,6,7,10,20}` | `m3a_lin_composed` | `stream` / `1..20` | `w3/m3a_lin_composed` | `control` |
| `w3_m3a_fresh_t10` | `m3a_lin_composed` | `fresh` / `10` | `w3/m3a_lin_composed` | `control` |
| `w5_cand_stream_t1` | `w5_candidate` | `stream` / `1` | `w5/direct_1t` | `selected` |
| `w5_cand_stream_t2` | `w5_candidate` | `stream` / `2` | `w5/split_direct_2t` | `selected` |
| `w5_cand_stream_t{4,6,7,10,20}` | `w5_candidate` | `stream` / `4..20` | `w5/highthread` | `selected` |
| `w5_cand_fresh_t1` | `w5_candidate` | `fresh` / `1` | `w5/direct_1t` | `selected` |
| `w5_cand_fresh_t2` | `w5_candidate` | `fresh` / `2` | `w5/split_direct_2t` | `selected` |
| `w5_cand_fresh_t10` | `w5_candidate` | `fresh` / `10` | **`w3/m3a_lin_composed`** (retained W3) | `selected` |
| `w5_ht_fresh_ablation_t10` | `w5_highthread` | `fresh` / `10` | `w5/highthread` | **`ablation`** |

## Pre-registered Rules (Frozen Before Data — Hardened in CP11)

1. **Refusal gates:** `run_i9_cal.sh` refuses to run if `kernel.perf_event_paranoid > 1`, `perf` is
   absent, `python3` is absent, or any required corpus or layout is missing. It records
   exact SHA-256 digests of all present corpora (`wd-64`, `cg_wd-16`, plus `wd-256`, `source`,
   `binary`) and `git rev-parse HEAD`.
2. **Actual call/drop wall time ONLY (CP11):** `run_i9_cal.sh` records `duration_time`, saves
   stdout to `stdout_<cell>.txt`, and writes `wall_<cell>.json` (`call_wall_s`, `drop_wall_s`,
   `drop_inc_wall_s`, `raw_bytes`, `threads`, `chunk_bytes`, `boundary`). `score_i9_cal.py`
   **forbids** aggregate `cycles / GHz` fallback under all circumstances and rejects any cell
   missing required drop wall timing.
3. **PMU completeness, scheduling & zero-cell rejection (CP11):** Every scored cell must report
   numeric `cycles`, `instructions`, `branches`, `branch-misses`, `LONGEST_LAT_CACHE.REFERENCE`,
   and `LONGEST_LAT_CACHE.MISS` (not `<not supported>` / `<not counted>`), positive `cycles` /
   `instructions`, and `pct_running >= 80.0%` with nonzero `running_ns`. Bundles yielding zero
   scored cells return `status="INVALID"` (`reason="zero_cells_scored"`).
4. **Independent Comet Lake-S TAGE/ITTAGE calibration (CP11):** `run_i9_cal.sh` Step 1b runs
   `upigz_distillate core-branch-probe --out core_branch_probe_i9.json` so `br_prng50` and
   `ind_prng8` calibrate physical i9-10900K mispredict penalties directly (zero Genson VM prices).
5. **Alignment sensitivity check:** Every planned `perf` cell is measured in `default` and `jcc32`. Any
   cell where `|cycles(jcc32)/cycles(default) - 1| > 0.085` is flagged as alignment-sensitive by
   `score_i9_cal.py` and excluded from tight parameter point-fitting.
6. **Mixed contrasts & frozen Gates G1–G4 (CP11):** See `rank_abstention_gates_frozen.{json,md}`
   and `predictions_frozen_v4_contrasts.{json,tsv}` covering `source/64K`, `binary/256K`,
   `wd-64/1M&256K`, and `wd-256/1M&256K`.
7. **No refit of qualified gates:** Outputs update only the CFAR interface calibration; they never
   retroactively modify PR `#24` (`ce34024c` / `e08462a3`) or queued W6 (`15649f7f`).
8. **Preserved prior forecasts:** `predictions_frozen.{json,tsv}` (CP4/CP9) and
   `predictions_frozen_v3.{json,tsv}` (CP10) remain untouched.
9. **Single tarball back:** Ends with `bash bench/bundle.sh "$DIR"`. Scored via:
   ```bash
   python3 research/perf_interface/i9_calibration/score_i9_cal.py <EXTRACTED_BUNDLE_DIR> \
     research/perf_interface/i9_calibration/predictions_frozen_v4_contrasts.json \
     research/perf_interface/i9_calibration/rank_abstention_gates_frozen.json
   ```

## Relationship to Existing Frozen Work

- **Does NOT touch:** `master`, PR `#24` (frozen commits `ce34024c` / `e08462a3`),
  `research/i9-qualification-ready`, `bench/workstation-queue.txt`, `Justfile`, or any
  `ready/*` tag (`ready/bench-i9-race`, `ready/bench-i9-w6`).
- **Status:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.


## CP12 resolves Peer 7 W1

Use these commands from `research/perf_interface` for the **offline** check.

```sh
bash i9_calibration/run_i9_cal.sh --dry-run
python3 -m unittest discover -s i9_calibration -v
```

The shell takes this path before reading workstation state. It never invokes a decoder,
`perf`, a probe, a bundler, Git or a queue. Add `--out NEW_DIR` to retain the synthetic
bundles, then use rule 9 on `NEW_DIR/v4`. Without it the fixtures are temporary. The
summary is [checked in](../evidence/i9_grid_dry_run.json). The synthetic timing rule
is deliberately unrelated to the forecast. Its G2 failure tests the negative case.
A separate round trip from frozen central throughputs tests the positive case.
Neither test measures predictive accuracy.

| Grid | Distinct commands per layout | Scored rows per layout | Paired tests per layout |
|---|---:|---:|---:|
| v2 controls and ablations | 20 | 20 | 0 |
| v3 schema replay, synthetic only | 126 | 208 | 0 |
| v4 mixed | 147 | 223 | 149 |

`grid.plan` is the single source of filenames for fixtures and measurement. It groups
by decoder, corpus, chunk, threads, backing and layout. For example, the W6 fresh
command at `wd-64`, 1 MiB and four threads writes the same observation under both
`w6_fresh_w3_swar_wd-64_1024k_t4_fresh_4k_call` and
`w6_fresh_w3_swar_wd-64_1024k_t4_fresh_4k_drop`, with the appropriate boundary
in each wall file. Each name also carries its layout suffix. The 71 stream commands
and 76 fresh commands (44 calloc and 32 THP) cover all 223 rows. Only W3 uses
`madv_hugepage` here. No W6 or W5 heap allocation is relabelled as THP. Some v3
projections are hypothetical, so the live path has no v3 loop.

The scorer checks both layouts, all pairs, duplicate keys, PMU scheduling columns,
finite values, output identity, wall metadata, and equality of the two fresh
records apart from key and boundary. It compares a drop prediction to throughput
including the actual release. A missing, extra or ambiguous join invalidates the
grid. `grid.json` identifies fixture versus measured bundles and binds the forecast
by SHA-256 of canonical JSON. The primary `gates` and `band_checks` fields are
for default. The corresponding `jcc32_*` fields are independent checks. An
unmeasured pair never counts as a measured abstention.

### Decoder checks before any future approved measurement

The wrapper uses local Git objects `15649f7f` (W3 qualification, W5 and retained
W6 crates) and `7e092a6` (safe master byte kernel). The W5 code in this tree
includes the later direct-decoder distance check. Its dispatch rules are those
of `cc8d2643`. This is a separate research binary, with a different code layout
from the registration. No frozen source is edited. With the objects available,
the following commands build and test each path on `cg_wd-16` using a mock
counter handshake. The corpus directory must contain the pinned calibration file.

```sh
export CFAR_CHILD_DIR="$PWD/target/cfar-children"
python3 i9_calibration/build_child.py "$CFAR_CHILD_DIR"
python3 -m unittest discover -s i9_calibration -v
```

The physical entry point now takes a corpus directory, an output parent and
a child directory. It still requires explicit prior authorization. There is no
15-minute runtime guarantee for this expanded grid. The child times one API call
after two warm stream calls, or the first fresh allocation plus decode. It checks
a SHA-256 outside the timed regions, times release separately, and gates the PMU
on the call through the `perf stat` control FIFO. Startup, scratch warm-up, hashing
and output release are excluded from call counters. A single sample only exercises
the instrument. It cannot establish a ranking on noisy hardware. Actual PMU
support, multiplexing and control behavior on the i9 are unverified. The original
t=6/7 diagnostic and W5 selected-versus-ablation rows live under `legacy_v2/`.

## CFAR v5 offline replay

From the interface root, use the same offline checks with the new forecasts.

```sh
bash i9_calibration/run_i9_cal.sh --dry-run --v5 evidence/v5/frozen/i9/cp11.json
```

The added forecast must map to exactly the CP11 process grid and both layouts.
The check also requires the original 149 directed pairs with the same IDs,
groups, corpora and boundaries, even if the input declares a smaller count.
The negative synthetic fixture is independent of the predictions. The positive
fixture encodes the central predictions back into nanoseconds to test identity,
boundaries, units and all four gates. Neither supplies measured evidence.
The additional option is offline only. See the [v5 design](../v5/VALIDATION.md)
for the paired sensitivity and abstention rules.
