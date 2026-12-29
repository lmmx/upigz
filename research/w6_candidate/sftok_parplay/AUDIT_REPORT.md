# Independent Post-Evaluation Frozen Audit — `research/w6-sftok-parplay`

- **Branch / Freeze Commit:** `research/w6-sftok-parplay` @ `cdc03ed89c4c410bb876575fc892d9c5971d90a9` (`CP2-Freeze`, base `bbe924e`)
- **Mode:** Strictly read-only (zero files edited or created)
- **Overall Audit Verdict:** **`PASS WITH NOTES`**

---

## 1. Freeze Integrity — PASS

- `git diff cdc03ed89c4c410bb876575fc892d9c5971d90a9..HEAD -- research/w6_candidate/src/` is **empty** (`HEAD` is `cdc03ed`).
- `sha256sum research/w6_candidate/target/release/upigz_w6_candidate` = `8ab65010d10f96dc28fa3f7fa1cc743d2f2c09e31c45e76b69b6ff68956e2c2e` (**exact match** with `FROZEN_FORECAST_V3.md` and `disjoint_v3_eval.json`).
- Working tree contains only the 4 expected untracked post-freeze evaluation files: `build_disjoint_v3.py`, `disjoint_v3_eval.json`, `disjoint_v3_overlap_audit.json`, `eval_disjoint_v3.py`.

---

## 2. Overlap Audit Integrity — PASS

Verified from `research/w6_candidate/sftok_parplay/disjoint_v3_overlap_audit.json`:

- `prior_corpora_indexed`: **`45`** across `['cal', 'dev', 'v2', 'val1', 'disjoint1', 'disjoint2']`.
- **`11/12` `CLEAN`** corpora independently asserted `prior_exact_match == None`, `prior_tar_overlap_pct == 0.0`, `prior_cdc_overlap_pct == 0.0`, `pairwise_max_tar_overlap_pct == 0.0`, and `pairwise_max_cdc_overlap_pct == 0.0`.
- **`1/12` `EXCLUDED`**: `dv3-pydist-12.tar.gz` — `prior_tar_overlap_pct = 24.9645%` (top hit `v2/val2-fast-l1-10.tar.gz` at `24.9443%`; secondary `disjoint1/disjoint-py312-10.tar.gz` at `0.044%`), `prior_cdc_overlap_pct = 12.1805%` (top hit `v2/val2-fast-l1-10.tar.gz` at `12.1608%`; secondary `disjoint1/disjoint-py312-10.tar.gz` at `0.0197%`). *(Note: `24.9645%` rounds half-to-even to `24.964%`, `12.1805%` to `12.181%`.)*

---

## 3. Evaluation Integrity & Independent Rule Recomputation — PASS

Verified from `FROZEN_FORECAST_V3.md`, `eval_disjoint_v3.py`, `disjoint_v3_eval.json`, and spot-checked against raw `.cg` summary files:

- **Parity:** **`660/660`** (`failures=0`), matching `11 corpora × 2 boundaries × 6 arms × 5 threads`.
- **Invariants:** **`162/162`** (`failures=0`, `log=[]`), matching `t4(11×6) + t10(11×6) + t16(5×6)`.
- **`fresh` NI (`t=4, LL20M`):** All within `±0.2%` of `w6_stream_ht`:
  - `dv3-i18n-10.tar.gz`: max abs `0.000064%` (`+0.00000%` to `+0.00006%`)
  - `dv3-gradle-bin-14.tar.gz`: max abs `0.042078%` (`+0.04205%` to `+0.04208%`)
  - `dv3-stored-8.gz`: max abs `0.002304%` (`-0.00030%` to `+0.00230%`)
- **Raw Cachegrind Spot-Check:** 6 raw `.cg` pairs (`t4` `dv3-big-dyn-multiwave` LL20M & LL256K, `dv3-gradle-bin-14` LL20M, `dv3-late-extinct-12` LL20M, `dv3-stored-8` LL20M for `ehalf_late` & `sel`) matched `disjoint_v3_eval.json` `abs.Ir` and `abs.DLmw` **with zero instruction or miss discrepancy**.
- **Rules 1–5 & Verdicts Independently Recomputed** (0 mismatches against stored `scores`):

| Arm | Verdict | R1 | R2 | R3 | R4 | R5 | `dyn_t4_med` | `dyn_t10_multi` | `wall_med` | `wall_mw` | `stop_reasons` |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `ehalf_late` | **`STOP`** | False | False | True | True | True | `-0.0369%` | `-4.4704%` | `+3.67%` | `-3.79%` | `['dyn_t4_med>-1.0%:-0.037%']` |
| `sel_late` | **`STOP`** | False | True | True | True | True | `-0.0192%` | `-0.1139%` | `+1.39%` | `-3.76%` | `['dyn_t4_med>-1.0%:-0.019%']` |
| `ehalf` | **`STOP`** | False | False | True | True | True | `-0.0187%` | `-4.4903%` | `+0.31%` | `+0.31%` | `['dyn_t4_med>-1.0%:-0.019%']` |
| `if1_late` | **`STOP`** | False | True | True | True | True | `-0.0003%` | `-0.6391%` | `-1.38%` | `-1.38%` | `['dyn_t4_med>-1.0%:-0.000%']` |
| `sel` | **`STOP`** | False | False | True | True | True | `-0.0004%` | `-0.1428%` | `+1.92%` | `-6.85%` | `['dyn_t4_med>-1.0%:-0.000%']` |

---

## 4. Forensic Honesty Checks — PASS

1. **Why `dyn_t4_med = -0.0369%` (`-0.037%`) for `ehalf_late`:**
   - `dv3-x11-terminfo-10.tar.gz`: `chunks_kept=1, w6_ext=1, rf=0, rw=0, le=0, bt=0`, `Ir=-0.0008%`, `DLmw=-0.00%`, `t=4` wall `+3.67%`, vs `w5` `-26.3516%`.
   - `dv3-i18n-10.tar.gz`: `chunks_kept=5, w6_ext=4, rf=0, rw=0, le=0, bt=0`, `Ir=-0.0369%`, `DLmw=+0.70%`, `t=4` wall `+4.32%`, vs `w5` `-8.6278%` (`t=10`: `Ir=-0.0138%, DLmw=+1.57%`). Because `4/5` chunks extinguish (leaving only chunk 0), there are zero non-extinct interior chunks for RF.
   - `dv3-big-dyn-multiwave.gz`: `chunks_kept=18, w6_ext=1, rf=9, rw=8, le=0, bt=0`:
     - `t=4`: `Ir=-8.9647%`, `DLmw=-9.42%`, wall `-3.79%`, vs `w5` **`-5.8048%`**.
     - `t=10`: `Ir=-8.9270%`, `DLmw=-9.80%`, wall **`+4.21%`**.
     - `t=16`: `Ir=-8.9125%`, `DLmw=-9.34%`.
   - The median of `{-8.9647%, -0.0369%, -0.0008%}` is `-0.0369%`.
2. **`dv3-gradle-bin-14.tar.gz` (Pre-Freeze Reviewer `MAJOR #1` confirmed):**
   - `ehalf_late`: `t=4` **`-7.3897% / -12.46%`**, `t=10` **`-7.5931% / -12.19%`**, `t=16` **`-7.5347% / -12.32%`**, `bt_calls=48, late_ext=0, bt_extinct=0, bt_aborted=0, rf=5, rw=4`.
   - `ehalf` (`t=4`): `-7.7980% / -12.05%`, `bt_calls=0`, wall `+1.07%` (`20.927 ms` vs `w6` `20.706 ms`).
   - Difference (`ehalf_late` − `ehalf`): **`+0.4083 pp Ir/B`** (`+0.41 pp`) and `t=4` wall **`+11.24%`** (`23.034 ms`) vs `ehalf` `+1.07%` (a `+10.17 pp` wall regression on false-trigger backtracking). Notably, `dv3-barely-comp-12.gz` did not trigger `L2-lit` (`bt_calls=0, rf=0`), so `dv3-gradle-bin-14` is where `MAJOR #1` actually manifested.
3. **`dv3-gcc-12.tar.gz`:**
   - `ehalf_late` (`t=4`): `bt_calls=3, late_ext=0, rf=1, rw=0`, **`Ir=+1.4100%`** (`DLmw=+0.80%`) vs `ehalf` **`+1.0199%`** (`DLmw=+0.52%`).
   - `t=10`: `+1.3962%` (`DLmw=+2.99%`) vs `ehalf` `+1.0291%` (`DLmw=+4.07%`).
4. **`dv3-late-extinct-12.gz` & `R2` Comparator Quirk:**
   - `ehalf`: `t=4` **`+2.7130% / +2.50%`**, wall **`+36.28%`** (`21.351 ms` vs `w6` `15.667 ms`, `none_ms=8.235 ms`); `t=10` **`+2.8224% / +2.74%`**, wall **`+39.26%`** (`21.682 ms` vs `w6` `15.569 ms`).
   - `ehalf_late`: `t=4` **`-1.7217% / -0.78%`**, `le=1, bt=1, rf=1, rw=0`, wall **`-2.04%`** (`15.347 ms`); `t=10` **`-1.6105% / -1.01%`**, wall **`+3.35%`** (`16.091 ms`); `t=16` `-1.7140% / -0.39%`.
   - `R2` `late_check.improves_over_ehalf == False` is caused strictly by `eval_disjoint_v3.py:247` requiring strict inequality `arm_rf_waits < ehalf_rf_waits` when both are `0` (`0 < 0 == False`). Waiving that quirk changes `ehalf_late`'s `R2` to `True` but does **not** alter its `STOP` verdict (`dyn_t4_med = -0.0369% > -1.0%`).
5. **`dv3-stored-8.gz` & `dv3-multimember-10.gz` (Matched Pool):**
   - `dv3-stored-8.gz` (`ehalf_late`): `t=4` **`+0.1465%`**, `t=10` **`+0.1736%`**, `t=16` **`+0.0107%`** `Ir/B`, `rf=0` across all `t`. Raw `.cg` `memset` `Ir` on `t=4 LL20M`: `w6=819060`, `ehalf_late=819124` (`+64 Ir`), `sel=819124` (`+64 Ir`), confirming matched pool eliminated `bbe924e`'s `±2 MiB` memset swing (consistent with `matched_pool_verification.json`'s `71`/`96 Ir` spread on `dev_stored_6m`). Also confirms `MAJOR #2`: `none_ms / w6_net` is **`3.92×`** (`t=4`: `17.418 / 4.441 ms`) and **`3.57×`** (`t=10`: `20.055 / 5.621 ms`).
   - `dv3-multimember-10.gz` (`ehalf_late`): `t=4` **`+0.0203%`**, `t=10` **`+0.0183%`** `Ir/B`, `members=6, notify_all=6, direct_c0=6, rf=0` (same `6/6/6` invariant and `rf=0` across all 5 candidate arms).

---

## 5. Preservation, Safety, and Attribution — PASS

- **Preserved files (`git diff --name-only bbe924e..HEAD`):** Only `research/w6_candidate/sftok_parplay/*` and 6 files in `research/w6_candidate/src/` (`lib.rs`, `main.rs`, `pipeline.rs`, `sftok_ext.rs`, `sftok_parplay.rs`, `tokens.rs`) changed. All preserved paths (`sftok_graft/*`, `sftok_extinct/*`, prior journals, `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, `fast_tables.rs`, root `src/`, root `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`, `research/perf_interface/`, `lean/`) are **untouched**.
- **Safety:** `#![forbid(unsafe_code)]` present at line 1 of both `research/w6_candidate/src/lib.rs` and `main.rs` (and `sftok_parplay.rs`, `pipeline.rs`). **`0`** non-comment `unsafe` blocks/fns/tokens (excluding `#![forbid(unsafe_code)]`) anywhere in `research/w6_candidate/src/`.
- **AI Attribution:** `check_ai_attribution.py range bbe924e..HEAD` → `4 commit(s) in bbe924e..HEAD`, **`clean: no AI attribution`**.
- **Tags:** `git tag --list 'ready/*'` shows only pre-existing `ready/bench-i9-race`; **zero** `ready/*` tags added.

---

## 6. Numbered Findings & Notes (`PASS WITH NOTES`)

1. **Confirmed — All Primary Quantitative Claims & `STOP` Verdicts Reproduce Exactly:** Every overlap, parity (`660/660`), invariant (`162/162`), `fresh_ni`, forensic delta, and verbatim Rule 1–5 / `STOP` verdict matches raw `abs` counters and spot-checked `.cg` files with zero discrepancy.
2. **Note — `R2` `late_check` Comparator Quirk (`eval_disjoint_v3.py:247`):** Strict `rf_waits` comparison (`0 < 0 == False`) caused `ehalf_late` to mark `R2=False` despite improving `dv3-late-extinct-12` by `-4.43 pp Ir/B` and `-38.3 pp` `t=4` wall over `ehalf` with `late_ext=1`. Document clearly as a comparator quirk; does not change `STOP`.
3. **Note — Dead `elif` Branch in `eval_disjoint_v3.py:305-308`:** Both `elif r2_pass and r3_pass and r4_pass:` and `else:` assign `verdict = "CONDITIONAL"`. Benign for this evaluation (all 5 arms hit `stop_reasons` → `STOP`), worth noting for script hygiene.
4. **Note — `dv3-gradle-bin-14` False-Trigger Latency (`MAJOR #1`):** `bt_calls=48, late_ext=0` produced `+0.4083 pp Ir/B` and **`+10.17 pp` `t=4` wall overhead** vs `ehalf` (`+11.24%` vs `+1.07%`). Any future `L2-lit` iteration should guard against repeated non-extinct backtracks on binary archives.
5. **Note — `dv3-stored-8` Low-SNR Wall Ratio (`MAJOR #2`):** `none_ms / w6_net` is `3.92×` (`t=4`) / `3.57×` (`t=10`), and `load1` was `0.58` / `0.57` (just below the `0.60` idle gate). Treat `dv3-stored-8` wall deltas as indicative only; rely on `Ir/B` and `DLmw` (and physical i9-10900K warm-pool runs) there.
6. **Note — Minor Rounding Detail:** `dv3-pydist-12.tar.gz` `prior_tar_overlap_pct` is `24.9645%` in JSON (reported as `24.964%`, IEEE-754 half-to-even).
7. **Note — Working Tree Untracked Files:** `build_disjoint_v3.py`, `disjoint_v3_eval.json`, `disjoint_v3_overlap_audit.json`, and `eval_disjoint_v3.py` are untracked as expected prior to the final `CP3-Final` commit.
