# Independent Adversarial Review — Pay-Once Qualification Package (CP7 `7b4b529` & CP8 `066634f`)

- **Reviewer:** Qualification Package Reviewer (independent read-only `research` subagent, `d67b9db254553c8f017228fc4207be44`)
- **Date:** 2026-12-27
- **Branch:** `research/fresh-output-pay-once`
- **VERDICT: `PASS WITH WARNINGS` (`0` blockers, `6` warnings, `3` nits)**

---

## Verbatim Reviewer Report

### Blockers
None. All frozen-forecast immutability, scope/attribution, SHA-256 manifest, `#![forbid(unsafe_code)]`, `FAULT-1/2/3` test coverage, W5/W6 mechanism non-overlap, and core precision-budget math hold.

### Warnings

1. **`269128ff` Table 1.1 labels `cand`-only (`n=576`) stats as "Pooled `D+J`", creating `> 0.02 ms` / `> 0.1%` drift vs `report.json` (`cand+same`, `n=1152`):**
   - `qualification/w3_physical_269128ff_summary.json` (and `RECONCILIATION_AND_MISSES.md:22-43`) aggregates `cand-D + cand-J` **without** `same-D + same-J` (`n_total=576` vs `score.py:199` `n=1152`).
   - Exceedances vs raw `samples.jsonl` / `report.json`:
     - `wd-256 t=4`: `api` `98.67` vs **`98.74 ms`** (`-0.070 ms`, `0.07%`); `drop` `13.31` vs **`13.39 ms`** (`-0.08 ms`); `drop_inc` `111.99` vs **`112.13 ms`** (`-0.14 ms`, `0.12%`).
     - `wd-256 t=20`: `api` `37.76` vs **`37.81 ms`** (`-0.045 ms`, **`0.12%`**).
     - `binary t=20`: `api` `6.76` vs **`6.73 ms`** (`+0.026 ms`, **`0.38%`**); tail `25.2%` vs **`21.3%`** (`p95 8.21` vs `7.93 ms`). Note line 85 discloses `25.2% pooled / 21.3% report`, but Table 1.1 only prints `25.2%`.
     - Minor `stream` diffs: `wd-256 t=10` `6.62` vs `6.61`, `wd-256 t=20` `6.25` vs `6.24`, `wd-64 t=4` `3.19` vs `3.18 GB/s`.

2. **`plan_frozen.json` fails `bench/physical/panels.py:check()` verbatim and omits `corpora[k]["hash"]`:**
   - `panels.check(plan_frozen)` returns `['a panel appears twice']` on 3 duplicate `panels.name(p)` values where `ctrl` differs: `oneshot-calloc_4k-wd-64-10`, `oneshot-calloc_4k-wd-64-20`, `oneshot-calloc_4k-wd-64-2`.
   - All 8 `corpora` entries omit `"hash"` (required by `score.py:117,364`, present in W5/W6 `plan.json`).
   - Like `bench/physical_w6` (which has 40 duplicate `(mode,how,corpus,threads)` tuples), the future `bench/physical_pay_once/` adapter must override `panels.name(p)` to include `ctrl`/`route` and populate `"hash"` rather than calling `panels.load()`/`score.py` directly on `plan_frozen.json`.

3. **`RECONCILIATION_AND_MISSES.md` Section 4.1 (`832366c2` `d*-fresh.csv`) includes warm-up `round == 0` (`n=492` vs `480`) and has a `0.09 ms` tail mismatch:**
   - Excluding `round == 0` (`power.py:59`) gives `n=480`; `n=492` includes `round == 0`.
   - On `wd-64 t=10 one-a-core` (`n=492`), linear-interp `p95 = 11.55 ms` / `tail = 7.2%` vs doc line 122 **`11.64 ms` / `8.0%`** (`+0.09 ms`, `+0.8 pp`). Dropping `round == 0` (`n=480`) lowers it to **`p95 = 11.35 ms` / `5.3%`**. All other 12 rows match within `0.01–0.02 ms` / `0.1 pp`.

4. **Hardcoded local worktree paths are not explicitly flagged for replacement in the handoff plan:**
   - `research/fresh_output_pay_once/Cargo.toml:8-9` points to `/home/antigravity/wt/ref-w6-ready/research/{w5_candidate,integration_candidate}` and `qualification/pay_once_budget.py:21` points to `/home/antigravity/wt/ref-w6-ready/bench/physical`.
   - `QUALIFICATION_PROTOCOL.md:36` mentions wiring `bench/physical_pay_once/`, but no doc explicitly flags replacing those local `/home/antigravity/wt/ref-w6-ready/...` paths (or `RECEIPT_RUN` / `CORPORA_DIR`).

5. **`QUALIFICATION_PROTOCOL.md:113` `BIAS` Bonferroni confidence level typo:**
   - States `` `99.98%` (`1 - 0.05/88`) ``; `1 - 0.05/88 = 0.999432` (**`99.94%`**). `score.py:172` uses `0.05 / tests` (`99.94%`); `99.98%` would be `1 - 0.02/88`.

6. **Wording / metadata imprecision in protocol and report:**
   - `RECONCILIATION_AND_MISSES.md:106` cites `parsed_ok=True` in `data/miss_resolution_diag.json`, but that JSON omits a `parsed_ok` key (only printed to stdout by `scripts/run_miss_and_tail_diag.py:301`). Direct verification confirms all 6 entries satisfy `sum(buckets.bcm) == parsed_sum.Bcm <= program_totals.Bcm` (zero double-counting).
   - `QUALIFICATION_PROTOCOL.md:28` claims "ZERO" overlap with `bench-i9-w6`; true for *mechanism* (`w6_retained` is `guard`-only W3 + `swar_finder`), while 13 `(oneshot, calloc_4k, corpus, t)` tuples overlap W6 `guard` panels (and 2 `t=2` tuples overlap W5 `split` panels).

### Nits
- `QUALIFICATION_PROTOCOL.md:39` specifies a `2 s` inter-batch pause, whereas `pay_once_budget.py:217-218` models wall time with `2.5 s`.
- `QUALIFICATION_PROTOCOL.md:130` `fresh_ht` gain rule says "Wikidata cell (`wd-256` or `wd-64`, `t >= 4`)" — clarify it means *at least one* Wikidata cell (matching `score.py:245`), and note `wd-64 t=10/20` carry dual controls (`:1024` and `:256`).
- `QUALIFICATION_AND_MISSES.md:106` reports `Dw -35.4%` (`-35.45%` exact from `program_totals - none`), `Ir -9.0%` (`-9.01%`), `LLm_20M -25.8%` (`-25.76%`), `Bcm -5.24%` (all consistent).

### Verified Checks
1. **Frozen forecast immutability:** `git diff 7f1ede6 -- research/fresh_output_pay_once/FROZEN_FORECAST.md research/fresh_output_pay_once/frozen_forecast.json` is **empty**. Zero refitting.
2. **Receipt `269128ff` metadata & remaining cells:** `clock_mhz = 4900` (`p1/p5/p50/p95`), `package_c_max = 89.0 C`, `core_throttles = 172`, `outside = 0.18 mean / 1.31 max / 0% > 2`, `0` A/A failures, `9/48` `VARIABLE`, `J/D` `[0.997, 1.021]` cand / `[0.998, 1.029]` ctrl, `madv_hugepage` inversion at `t=10/20`, `ctrl` `minflt` `27,447` (`binary t=4`) and `4,377` (`source t=4`) all verified verbatim.
3. **All 6 frozen forecast misses (`data/scorecard.json`):** Verified exact match across `miss_resolution_diag.json`, `quarter_chunk_tail_diag.json`, and `prototype_cachegrind.json`.
4. **Tail separation & VM caveat:** `api`, `drop_ms`, `drop_inc_ms`, `minflt`, `VmHWM`, and `p95/p50` tail are strictly separated; `stream` never credited as fresh gain; 4-vCPU VM caveat explicitly stated.
5. **`FAULT-1/2/3` & safety:** `parity_and_adversarial.rs` lines `1126-1196`, `1199-1249`, `1357-1381` genuinely exercise `#32` `230aa59`, BGZF `BFINAL=1` `O(M^2)`, and `limits.py` (`inc-good`/`inc-lit`/`inc-dist`). All 6 `src/*.rs` files carry `#![forbid(unsafe_code)]`; `0` unsafe blocks.
6. **Non-overlap vs W5/W6:** Verified against `bench/physical_w6/plan.json` (81 panels) and `bench/physical_w5/plan.json` (55 panels): `0` streaming cells, `0` stored corpora (`stored-6`, `mixed-6`, `inter-96`), `0` `t=1` single-member cells, `0` `mm-` corpora in W5/W6.
7. **Precision budget & freeze manifest:** `freeze_manifest.py --verify` exits `0` (`ALL SHA-256 MATCH (9 frozen files)`). `pay_once_budget.py --runs 400` reproduces `22` cells, `88` A/A intervals (`alpha_per=0.000227`), `167` batches, `4,008` rounds, `668` cycles, `24,048` timed processes, `1.32 h`, and the exact Monte Carlo stress table (`1.0x -> 99.5%`, `1.15x -> 90.0%`).
8. **Scope & attribution:** Scope diff empty outside `research/fresh_output_pay_once` and `docs/journal/2026-12-27-fresh-output-pay-once.md`; `check_ai_attribution.py range def5bdf..HEAD` exits `0` (`9 commit(s)`, `clean: no AI attribution`).

---

## Resolution Status (Applied in CP9)

All 6 warnings and 3 nits are addressed directly in `RECONCILIATION_AND_MISSES.md`, `QUALIFICATION_PROTOCOL.md`, and `HANDOFF_QUALIFICATION.md`, and `qualification_frozen.json` is re-hashed and re-verified (`ALL SHA-256 MATCH`) with zero changes to `plan_frozen.json`, `FROZEN_FORECAST.md`, `frozen_forecast.json`, or Rust source code.
