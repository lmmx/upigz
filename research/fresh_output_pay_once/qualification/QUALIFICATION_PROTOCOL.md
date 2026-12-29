# Pre-Registered Minimal Physical Qualification Protocol: `pay_once_fresh` on i9-10900K

**Status:** **FROZEN BEFORE ANY PHYSICAL DATA EXISTS — PREPARED ONLY, NOT QUEUED, NOT TAGGED, NOT DISPATCHED, NO PRODUCTION MERGE**  
**Date:** 2026-12-27  
**Branch:** `research/fresh-output-pay-once`  
**Anchor receipt:** `269128ff8ae104b124a3a3f95a8ef0bd325a778e` (`i9-physical/20261227T055836Z`, tarball SHA-256 `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`)  
**Plan file:** [plan_frozen.json](plan_frozen.json)  
**Budget script:** [pay_once_budget.py](pay_once_budget.py) (imports `bench/physical/{panels,power,score}.py` verbatim from `ready/bench-i9-w6` `15649f7f`)  
**Freeze manifest:** [qualification_frozen.json](qualification_frozen.json)

> **Discipline (RULES C2):** No cell, bound, sample count, or decision rule in this protocol or in `plan_frozen.json` may be edited after any physical data from this qualification exists. Original `FROZEN_FORECAST.md` and `frozen_forecast.json` remain byte-identical to CP3 `7f1ede6`.

---

## 1. Question & Strict Non-Overlap Scope

**Question:** On the bare-metal i9-10900K with unrestricted threads and fresh 4 KiB-backed output (`calloc_4k`, matching safe Rust `Vec<u8>`), does `pay_once_fresh` (`A + C + D`, `#![forbid(unsafe_code)]`) outperform the strongest qualified W3 and repaired W5 controls — evaluated **separately** for `api` (`call_ms`), `drop_inc` (`call_ms + drop_ms`), `minflt`, peak `VmHWM` (`rss_kb`), and `p95/p50` tail latency?

**Three independent decisions** (22 cells total, **all `oneshot`, `calloc_4k`**):
1. **`fresh_ht` (14 cells, `t >= 4`):** dynamic single-member corpora against qualified W3 `w3_m3a_lin_composed` (`8214dcd6`), including explicit quarter-chunk tail controls `w3_m3a_lin_composed:t:256` on `wd-64` at `t = 10, 20`.
2. **`fresh_2t` (3 cells, `t = 2`):** `wd-64` against **both** repaired W5 `w5_split_direct_2t` (`2489e911`) and qualified W3 `w3_m3a_lin_composed` (included because W3 beat W5 `split_direct_2t` on cold `wd-64 t=2`), plus `wd-256` against `w5_split_direct_2t`.
3. **`fresh_mm` (5 cells, multi-member):** `mm-lead2b-wd64` (`t = 4, 10`) and `mm-10x-wd` (`t = 4, 10`) against `w3_m3a_lin_composed`, and `mm-bgzf-64k` (`t = 4`) against repaired `w5_direct_1t` (strongest non-`O(M^2)` control).

### Non-Overlap With Running `bench-i9-w6` and `bench-i9-w5`

| Existing / Running Run | Owned Scope | Overlap With This 22-Cell Plan |
|---|---|---|
| `bench-i9-w6` (`ready/bench-i9-w6`, `15649f7f`) | `stream` (42 cells), `single` (4 cells), `stored` (`stored-6`, `mixed-6`, `inter-96`, 18 cells), `guard` (17 cells: W3 + `swar_finder`) | **ZERO mechanism overlap:** zero streaming cells; zero `stored-6`/`mixed-6`/`inter-96` cells; `bench-i9-w6` excludes `t = 2` and multi-member corpora. *(13 `(oneshot, calloc_4k, corpus, t)` tuples appear as W6 `guard` cells testing `swar_finder` on unmodified W3.)* Queue this run **only after** `bench-i9-w6` finishes and its bundle is read. |
| `bench-i9-w5` (`2489e911`) | `t = 1` single-member fresh/stream, `t = 2` vs older baselines, `high` streaming | **ZERO** `t = 1` single-member cells; **ZERO** streaming cells. *(2 `t = 2` tuples appear as W5 `split` cells.)* |
| `bench-i9-physical` (`269128ff`, completed) | W3 `m3a_lin_composed` vs `m0_branchless_composed` | Reused as variance/anchor receipt only; never re-run. |

---

## 2. Measurement Recipe, Build & Two-Layout Pinning

Reuses `bench/physical/{panels,run,score,clock,mibz2/coop_measure}.py` and `bench/physical_w5/w5.py` unchanged via a thin `bench/physical_pay_once/` adapter and `child/` binary (wired by the main project after `bench-i9-w6` completes). **Adapter integration checklist:**
- Replace local worktree paths in `research/fresh_output_pay_once/Cargo.toml:8-9` (`/home/antigravity/wt/ref-w6-ready/research/{w5_candidate,integration_candidate}`) with repo-relative paths (`../../../research/{w5_candidate,integration_candidate}`), and replace `REF_BENCH_PHYS`, `RECEIPT_RUN`, and `CORPORA_DIR` in `qualification/pay_once_budget.py:21,27-28` if re-running budget planning.
- Override `panels.name(p)` to include `route` and `ctrl` (mirroring `bench/physical_w6/w6.py`, because `wd-64` carries dual controls at `t = 2, 10, 20`) and populate `corpora[k]["hash"]` (the 64-bit `Hash` digest required by `score.py:117,364`). Do **not** call `panels.check()` or `score.py` directly on unmodified `plan_frozen.json`.

- **Arms (6 per round):** `cand`, `same` (independent copy of candidate executable for A/A), `ctrl`, each in layout **`D`** and layout **`J`**.
- **Cycle / batch structure:** 1 process per arm per round; 6 balanced rounds per cycle (every arm visits every round position once); 4 cycles (`24` rounds) per batch with fresh executable copies, 2 s inter-batch pause *(budgeted conservatively at `2.5 s` in `pay_once_budget.py:217-218`)*, and 1 discarded warm-up round per batch; batches interleaved across all 22 cells.
- **Fresh process per sample:** one decode per process into freshly allocated `calloc_4k` output; file read, `pad_input`, SHA-256/hash verification, and startup are outside all timed regions. `api` times the decode (and internal output allocation); `drop_inc` adds caller `drop(out)`.
- **Compiler & layout flags (`rust-toolchain.toml` tree `2531363066597da03db142233145f41d1ce1d143`, `.cargo` tree `1854a3f087a94d3d653b4b6e5c832e899b262079`):**
  - Profile: `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, `#![forbid(unsafe_code)]`.
  - Layout **`D`**: `RUSTFLAGS="-C target-cpu=x86-64-v3"`.
  - Layout **`J`**: `RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"`.
  - Pre-run `objdump -d -C` verification checks zero 32-byte branch-boundary crossings in layout `J` across `upigz_fresh_pay_once`, `upigz_w5_candidate`, and `upigz_integration_candidate`.
  - Note on single-build risk: `cand` and `ctrl` share one binary (matching `bench/physical_w5` and `bench/physical_w6`); the two-layout `D` + `J` design explicitly guards against placement sensitivity.

---

## 3. Precision Budget & Monte Carlo Stress Table (`plan_frozen.json`)

Anchored to valid i9 receipt `269128ff` (`oneshot calloc_4k`, widest M3a log-SD across `D`/`J` and `api`/`drop_inc`):
- Spread prior: `max(floor, 1.5 * nearest_269128ff_sd)` with `floor = 5.0%` (`fresh_ht`, `fresh_2t`) and `6.0%` (`fresh_mm`).
- Familywise A/A error target: **`alpha_family = 0.02`** across **`88` A/A intervals** (`22` cells × `2` layouts × `2` metrics `api`/`drop_inc`; `alpha_per = 0.000227`).
- Minimum batch count: `4` batches (`96` rounds = `16` balanced cycles) per cell.
- **Totals:** **22 cells, 88 A/A intervals, 4,008 rounds, 24,048 timed processes, est. 1.32 hours** (recipe cap `8.0` hours; well inside `< 3.5` hours).

| # | Decision | Corpus | `t` | `cand_cb` | Control | Near `269128ff` SD | Plan SD | Batches | Rounds | Cycles | Pooled `MDE_80%` | Est. min |
|---:|---|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | `fresh_ht` | `wd-256` | 4 | `1024K` | `w3_m3a_lin_composed:4:1024K` | `2.8%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `3.0` |
| 2 | `fresh_ht` | `wd-256` | 10 | `1024K` | `w3_m3a_lin_composed:10:1024K` | `5.6%` | `8.4%` | 9 | 216 | 36 | `1.8%` | `5.6` |
| 3 | `fresh_ht` | `wd-256` | 20 | `1024K` | `w3_m3a_lin_composed:20:1024K` | `4.4%` | `6.6%` | 6 | 144 | 24 | `1.8%` | `3.6` |
| 4 | `fresh_ht` | `wd-64` | 4 | `1024K` | `w3_m3a_lin_composed:4:1024K` | `2.2%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `1.9` |
| 5 | `fresh_ht` | `wd-64` | 10 | `1024K` | `w3_m3a_lin_composed:10:1024K` | `6.3%` | `9.4%` | 11 | 264 | 44 | `1.8%` | `4.9` |
| 6 | `fresh_ht` | `wd-64` | 20 | `1024K` | `w3_m3a_lin_composed:20:1024K` | `6.7%` | `10.0%` | 12 | 288 | 48 | `1.8%` | `5.4` |
| 7 | `fresh_ht` | `wd-64` | 10 | `1024K` | `w3_m3a_lin_composed:10:256K` | `6.3%` | `9.4%` | 11 | 264 | 44 | `1.8%` | `4.9` |
| 8 | `fresh_ht` | `wd-64` | 20 | `1024K` | `w3_m3a_lin_composed:20:256K` | `6.7%` | `10.0%` | 12 | 288 | 48 | `1.8%` | `5.4` |
| 9 | `fresh_ht` | `binary` | 4 | `256K` | `w3_m3a_lin_composed:4:256K` | `2.1%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `1.6` |
| 10 | `fresh_ht` | `binary` | 10 | `256K` | `w3_m3a_lin_composed:10:256K` | `4.5%` | `6.8%` | 6 | 144 | 24 | `1.8%` | `2.4` |
| 11 | `fresh_ht` | `binary` | 20 | `256K` | `w3_m3a_lin_composed:20:256K` | `9.4%` | `14.0%` | 23 | 552 | 92 | `1.8%` | `9.1` |
| 12 | `fresh_ht` | `heldout-docs` | 4 | `1024K` | `w3_m3a_lin_composed:4:1024K` | `2.1%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `1.9` |
| 13 | `fresh_ht` | `heldout-docs` | 10 | `1024K` | `w3_m3a_lin_composed:10:1024K` | `4.5%` | `6.8%` | 6 | 144 | 24 | `1.8%` | `2.7` |
| 14 | `fresh_ht` | `source` | 4 | `64K` | `w3_m3a_lin_composed:4:64K` | `4.4%` | `6.6%` | 6 | 144 | 24 | `1.8%` | `2.3` |
| 15 | `fresh_2t` | `wd-64` | 2 | `1024K` | `w5_split_direct_2t:2:1024K` | `2.2%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `1.9` |
| 16 | `fresh_2t` | `wd-64` | 2 | `1024K` | `w3_m3a_lin_composed:2:1024K` | `2.2%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `1.9` |
| 17 | `fresh_2t` | `wd-256` | 2 | `1024K` | `w5_split_direct_2t:2:1024K` | `2.8%` | `5.0%` | 4 | 96 | 16 | `1.7%` | `3.0` |
| 18 | `fresh_mm` | `mm-lead2b-wd64` | 4 | `1024K` | `w3_m3a_lin_composed:4:1024K` | `2.2%` | `6.0%` | 5 | 120 | 20 | `1.8%` | `2.6` |
| 19 | `fresh_mm` | `mm-lead2b-wd64` | 10 | `1024K` | `w3_m3a_lin_composed:10:1024K` | `6.3%` | `9.4%` | 11 | 264 | 44 | `1.8%` | `5.1` |
| 20 | `fresh_mm` | `mm-10x-wd` | 4 | `1024K` | `w3_m3a_lin_composed:4:1024K` | `2.2%` | `6.0%` | 5 | 120 | 20 | `1.8%` | `2.7` |
| 21 | `fresh_mm` | `mm-10x-wd` | 10 | `1024K` | `w3_m3a_lin_composed:10:1024K` | `6.3%` | `9.4%` | 11 | 264 | 44 | `1.8%` | `5.2` |
| 22 | `fresh_mm` | `mm-bgzf-64k` | 4 | `1024K` | `w5_direct_1t:1:1024K` | `2.1%` | `6.0%` | 5 | 120 | 20 | `1.8%` | `2.0` |

### Monte Carlo Stress Test (`400` Simulated Runs, `bench/physical/power.py:simulate`)

| Spread vs Planned | Shared Batch Variance | Lasting Copy Drift | Runs Passing All 88 A/A Intervals |
|---:|---:|---:|---:|
| `0.8x` | `0%` | `0%` | **`100.0%`** |
| `1.0x` | `0%` | `0%` | **`99.5%`** |
| `1.0x` | `2%` | `0%` | `89.5%` |
| `1.0x` | `5%` | `0%` | `46.0%` |
| `1.0x` | `0%` | `1%` | `97.8%` |
| `1.0x` | `0%` | `2%` | `45.8%` |
| `1.15x` | `0%` | `0%` | `90.0%` |
| `1.25x` | `0%` | `0%` | `63.0%` |
| `1.5x` | `0%` | `0%` | `1.0%` |

*(If `pay_once_fresh` spreads `<= 1.15x` planned across every cell, `>= 90%` of runs pass all 88 A/A intervals; `269128ff` observed median batch-variance ratio `0.98`.)*

---

## 4. Pre-Flight & Runtime Guards

1. **Freeze & source guard:** Runner refuses to execute unless SHA-256 of `src/{pay_once,pay_once_kernels,lib}.rs`, `tests/parity_and_adversarial.rs`, `plan_frozen.json`, `pay_once_budget.py`, `QUALIFICATION_PROTOCOL.md`, and all 8 corpora (`gz_sha256` and `raw_sha256`) match `qualification_frozen.json`.
2. **Exactness, `FAULT-1/2/3`, and routing guard (before timing):**
   - `cargo test --release` passes all 16 tests including `baseline_545_upstream_adversarial_suite_zero_gaps`, `pay_once_direct_12_category_adversarial_suite_ge_600_cases`, `fault_1_match_before_member_start_refused`, `fault_2_bgzf_bfinal_single_block_members_parity_and_fast`, and `fault_3_incomplete_dynamic_huffman_limits_py_parity`.
   - Every `(cell, arm)` passes exact SHA-256 + length verification prior to timing.
   - Routing check asserts `pay_once_fresh` takes expected `po_path` (`single_scope_pay_once` on `fresh_ht`/`fresh_2t`; `shape1_peel_pay_once` on `mm-lead2b-wd64`; `shape2_parallel_calloc` on `mm-10x-wd`/`mm-bgzf-64k`), `po_chunks_kept >= 2` on `fresh_ht`/`fresh_2t` (except `source` if single-chunk floor applies), and `po_spills == 0` across all 22 cells.
3. **Per-process clock & environment guard (closes `832366c2`'s `source t=4` blind spot):**
   - 100 ms pre-spin before each process; `scaling_cur_freq` (`mhz`) recorded **before and after every timed process** (never only once per batch or start).
   - Governor, EPP, turbo flag, THP setting (`always [madvise] never`), kernel version, package temperature, and core throttle count recorded per batch.
   - Quiet-machine gate: outside load averages `<= 1.0 CPU`, `<= 10%` of batches exceed `2.0 CPU`, total wait `<= 3600 s`.
4. **A/A failure classification (descriptive only; never rescues a failed run):**
   - **`BIAS`**: `1.0` excluded at Bonferroni-corrected `99.94%` (`1 - 0.05/88 = 0.999432`, matching `score.py:172`). Voids the **entire run**.
   - **`CLOCK`**: `>= 2%` of candidate and `>= 2%` of control processes exceed `1.5x` their arm's median CPU time.
   - **`DECODER`**: candidate sample spread `>= 2x` control spread in the same rounds.
   - **`PRECISION`**: residual spread on both arms; reports rounds that would have sufficed.
5. **Hard abort rules:** Any exactness/SHA-256 mismatch, missing/negative timing, `po_spills != 0` during pre-flight, mid-run binary/corpus/machine change, `BIAS` A/A failure, or `8.0 h` budget exhaustion aborts and marks the run `INVALID`.

---

## 5. Decision Rules (Evaluated Separately per Decision & per Metric)

Intervals are Student's *t* on the means of whole balanced cycles (6 rounds) of paired log ratios (`cand / ctrl`). All metrics — **`api`**, **`drop_inc`**, **`minflt`**, **`VmHWM` (`rss_kb`)**, and **`p95/p50 - 1` tail** — are reported and preserved strictly separately (never averaged).

### Validity
All machinery, exactness, routing, environment, and per-decision A/A intervals (`[0.95, 1.05]` in **both** `D` and `J` layouts for both `api` and `drop_inc`) must pass. An A/A miss in one decision (unless `BIAS`) invalidates only that decision and leaves the other two standing.

### Per-Decision Verdicts (separately for `api` and `drop_inc`)
- **`fresh_ht` (14 cells):**
  - **Gain:** At least one Wikidata cell (`wd-256` or `wd-64`, `t >= 4`; note `wd-64 t = 10, 20` carry dual controls `:1024` and `:256`, matching `score.py:245`) has `ratio < 1.0` in **both** layouts and pooled 95% CI strictly `< 1.0`. No gain -> **`STOP`**.
  - **Loss:** Any Wikidata cell has pooled or ordinary-`D` 95% CI strictly `> 1.0`; OR on secondary corpora (`binary`, `heldout-docs`, `source`), `max(pooled, D) > 1.05` (or `> 1.10` when every Wikidata cell at the same `t` gains `>= 2x` as much).
  - Gain with any loss -> **`LOSS`**; gain with no loss -> **`PASS`**.
- **`fresh_2t` (3 cells):**
  - **`PASS`:** Pooled 95% CI strictly `< 1.0` and both layouts `< 1.0` against **both** `w5_split_direct_2t` (`wd-64`, `wd-256`) and `w3_m3a_lin_composed` (`wd-64`).
  - **`LOSS`:** Any cell has pooled or ordinary-`D` 95% CI strictly `> 1.0`.
  - Else **`STOP`**.
- **`fresh_mm` (5 cells):**
  - **`PASS`:** Pooled 95% CI strictly `< 1.0` and both layouts `< 1.0` in all 5 cells (`mm-lead2b-wd64 t=4/10`, `mm-10x-wd t=4/10`, `mm-bgzf-64k t=4`).
  - **`LOSS`:** Any cell has pooled or ordinary-`D` 95% CI strictly `> 1.0`.
  - Else **`STOP`**.

### Reported Alongside (Required for Adoption Review, Not Blended Into Time Ratio)
- **`minflt` ratio** (`cand / ctrl`) and **`VmHWM` ratio** (`cand / ctrl`) per cell (expected `<= 0.90x` on `wd-256`/`wd-64`/`mm-10x-wd`; flag any cell `> 1.05x`).
- **High-thread tail cure (`wd-64 t=10, 20`):** compare `pay_once_fresh` `p95/p50 - 1` directly against **both** `w3_m3a_lin_composed:t:1024` (baseline `18.6% / 19.2%` in `269128ff`) and `w3_m3a_lin_composed:t:256` (tail-cured W3 control `6.0% / 3.3%` in `832366c2`). Cell is flagged `VARIABLE` if `p95/p50 - 1 >= 10%` and `>= 2x` control's excess.
- **`drop_ms` (`ns/B`)**, layout shift `J/D`, time by round position, clock/temperature/throttle distributions.

### Attempts & Authority
One attempt, spent when batch 0 starts. A valid `LOSS` or `STOP` is final. An `INVALID` run is never repeated unchanged; a corrected experiment requires a new registration and independent review.
