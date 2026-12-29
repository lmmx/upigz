# Independent Read-Only Adversarial Audit: `research/pay-once-qualification-ready` (`1aea582`)

## Overall Verdict: **`PASS WITH WARNINGS`**
(`0` Blockers, `5` Warnings, `5` Nits)

All core invariants hold: zero hardcoded local paths remain in portable/adapter files, frozen forecasts and `pay_once` kernel/dispatcher source files are untouched, all 6 `src/*.rs` files enforce `#![forbid(unsafe_code)]`, `bench/physical_pay_once/plan.json` matches `plan_frozen.json` on all 22 panels / 167 batches / 4,008 rounds / 24,048 processes / 88 A/A intervals / 8 corpus SHA-256 digests, `bench/i9-pay-once.frozen` is `status draft` with matching git tree SHAs and machinery digest, `ready/bench-i9-pay-once` does not exist, `research/fresh-output-pay-once` remains at `0c109680`, and `test_pay_once.py` passes `14/14`.

---

## Findings

### Blockers
None.

### Warnings

1. **`bench/workstation-queue.txt` differs vs `15649f7f` (inherited from `0c109680`, not edited on this branch)**
   - **Location:** `bench/workstation-queue.txt:17`
   - **Evidence:** `git diff 15649f7f -- bench/physical bench/physical_w5 bench/physical_w6 research/integration_candidate research/w5_candidate research/w6_retained .cargo rust-toolchain.toml` is empty, while adding `bench/workstation-queue.txt` shows `+bench-i9-physical ...` (commit `0fda0ae`, inherited from `0c109680` prior to merging `15649f7f`). `git diff 0c109680..HEAD -- bench/workstation-queue.txt` is empty.
   - **Remediation:** Clarify in audit/handoff notes that `bench/workstation-queue.txt` is unchanged relative to `0c109680` (not `15649f7f`) because `0fda0ae` sits on the `0c109680` side of the merge. No code change needed.

2. **`build/J` branch-crossing count (`10`) vs `QUALIFICATION_PROTOCOL.md:47` ("zero")**
   - **Location:** `research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md:47`; `research/fresh_output_pay_once/HANDOFF_QUALIFICATION.md:57-58`; `docs/journal/2026-12-27-pay-once-qualification-handoff.md:27`
   - **Evidence:** `QUALIFICATION_PROTOCOL.md:47` states *"Pre-run `objdump -d -C` verification checks zero 32-byte branch-boundary crossings in layout `J`..."*, whereas `HANDOFF_QUALIFICATION.md:58` and journal line `27` report `build/J` had `15,496` total branches and **`10`** crossing 32 bytes (`build/D`: `15,496` total / `2,031` crossing). `bench/physical/run.py:322` gates on `j <= d / 20` (`10 <= 101.55`), not `j == 0`. Additionally, `target/i9-pay-once/` was removed after the dry run (`No such file or directory`), so exact `build/D` and `build/J` binaries cannot be re-inspected on disk without rebuilding.
   - **Remediation:** Record in `HANDOFF_QUALIFICATION.md` that `run.py:322` enforces `<= D / 20` (`10 / 2,031 = 0.49%`), not literal zero, so post-run reviewers do not flag `10` crossings as a protocol violation (keep frozen `QUALIFICATION_PROTOCOL.md` unchanged unless issuing a pre-freeze addendum).

3. **`fresh_ht` dual `:256` loss with zero gains yields `STOP` (not `LOSS`), which can mask a regression under `_combine`**
   - **Location:** `bench/physical_pay_once/pay_once.py:151-180`; `bench/physical/score.py:257`; `bench/physical_w5/w5.py:145`
   - **Evidence:** `pay_once.decide()` evaluates `w3_m3a_lin_composed` (`12` cells) and `w3_m3a_lin_composed in 256 KiB chunks` (`2` cells: `wd-64 10T`, `wd-64 20T`) separately via `w5.versus` / `score.verdict`, which evaluates `"STOP" if not gains else "LOSS" if lost else "PASS"`. If both `:256` cells regress (`slower` true, `faster` false), `:256` returns `STOP` (with `losses: ["wd-64 10T", "wd-64 20T"]`). Even if `:1024` passed with gains, `_combine(["PASS", "STOP"])` returns **`STOP`**, not `LOSS`. This matches `score.py:257`, `w5.py:145`, and `QUALIFICATION_PROTOCOL.md:132-134` verbatim, and `test_pay_once.py:177-199` explicitly tests it.
   - **Remediation:** Keep verbatim parity with `score.py`/`w5.py` if intended, and explicitly note in `HANDOFF_QUALIFICATION.md` that any `fresh_ht: STOP` verdict must be checked against `against["w3_m3a_lin_composed in 256 KiB chunks, ..."]["losses"]`.

4. **Test coverage gaps in `bench/physical_pay_once/test_pay_once.py`**
   - **Location:** `bench/physical_pay_once/test_pay_once.py:88-91, 220-226, 238-251`
   - **Evidence:**
     - `test_corpus_pins_match_builders_and_w5` (`:88-91`) checks `pay_once_corpus.CORPORA` metadata only — `gzip_unix6()`, `build_all()`, `make`, and `check` are not exercised.
     - `test_aa_failure_isolates_decision_and_env_voids_all` (`:220-226`) tests `PRECISION` isolation and `ENVIRONMENT` void-all, but does not test `BIAS` voiding all 3 decisions or `hold()` remaining a no-op when `fresh_2t`/`fresh_mm` fail.
     - `test_timing_and_hashing_match_bench_physical_child_verbatim` (`:238-251`) verifies `Hash` and helper functions (`ms`, `used`, `list`, `peak_kb`), but not `main()`'s `rusage_self`/`Instant::now`/`drop(out)` region or `PHYSICAL_SHA256=1` telemetry formatting.
   - **Remediation:** Add targeted tests for `pay_once_corpus.{gzip_unix6,problem,check}`, `BIAS` global invalidation, and `child` JSON telemetry parsing.

5. **Minor `docs/JOURNAL.md` style compliance & `freeze_manifest.py` wording discrepancy**
   - **Location:** `docs/journal/2026-12-27-pay-once-qualification-handoff.md:6, 20, 27, 32-33`; `research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md:105`; `research/fresh_output_pay_once/qualification/freeze_manifest.py:94-102`
   - **Evidence:**
     - Bare constative verbs violate `docs/JOURNAL.md:30`: journal line `32` (`"no ready/bench-i9-pay-once tag exists"`) and line `33` (`"do not exist yet"`). No unquoted pronouns or evaluation words (`should`/`better`/`cleaner`) were detected.
     - Journal line `20` says `bench/workstation-queue.txt` is unchanged (true vs `0c109680`, differs vs `15649f7f` per Warning 1).
     - Journal line `6` records `16` release tests in `3.02 seconds` (earlier CP9 context) while line `27` records `16/16` in `4.92 s` (`-- --test-threads=1`).
     - `QUALIFICATION_PROTOCOL.md:105` says the runner refuses unless `qualification_frozen.json` matches the 9 files **and all 8 corpora**; `freeze_manifest.py --verify` checks only the 9 `files_sha256` entries (corpora are checked separately by `qual_corpus.py`, `w5_corpus.py`, `pay_once_corpus.py`, and `run.py:213,254`).
   - **Remediation:** Replace `exists`/`do not exist` on journal lines `32-33` with action/state verbs (e.g., `"carries no ready/bench-i9-pay-once tag"`, `"await bench-i9-w6 readback"`), and clarify `freeze_manifest.py`'s scope in `HANDOFF_QUALIFICATION.md`.

### Nits

1. **Stale docstring in `research/fresh_output_pay_once/qualification/pay_once_budget.py:9`:** Shows `[--write plan_frozen.json] [--runs 2000]`, omitting required `--run` (`:181`) and old `--runs` default (now `400`, `:188`). (Note: file is hashed in `qualification_frozen.json`, so editing requires re-recording the manifest and updating `bench/i9-pay-once.frozen`.)
2. **Inaccurate function line citation for flaky test:** `HANDOFF_QUALIFICATION.md:53` and journal line `26` cite `tests/parity_and_adversarial.rs:946` — line `946` is the `assert!(st.chunks_kept >= 2, ...)` line; `fn fake_embedded_gzip_and_back_to_back_headers_exact()` starts at line `874`.
3. **`bench/physical_pay_once/pay_once.py:206-207` (`markdown`):** `w5_markdown(r).replace("W5", "pay_once_fresh")` touches only intended header/prose labels in `w5.py:245,250,260` (control names are lowercase `w5_split_direct_2t`, `w5_direct_1t`), though any uppercase `"W5"` appearing inside an `INVALID (MACHINERY)` error string would also be replaced.
4. **`bench/physical_pay_once/pay_once.py:127-130` vs `QUALIFICATION_PROTOCOL.md:109`:** Protocol notes `"(except source if single-chunk floor applies)"`, while `misrouted()` requires `chunks_kept >= 2` unconditionally. (Passed on `DRY=1` `source t=4`.)
5. **`bench/physical_pay_once/test_pay_once.py:203` & `HANDOFF_QUALIFICATION.md:13`:** Redundant `want_loss` tuple value (`"LOSS"` for both controls) in `test_pay_once.py:203`; `HANDOFF_QUALIFICATION.md:13` lists commits up to `d760cf3` (preceding `6389b31` and `1aea582`).

---

## Verification Checklist

| Invariant | Command / Check | Observed Result |
|---|---|---|
| Branch & HEAD | `git rev-parse --abbrev-ref HEAD && git rev-parse HEAD` | `research/pay-once-qualification-ready`, `1aea582be29004f2182d4a54bf830c0829087457` |
| Clean working tree | `git status -s` | Empty (clean) |
| Hardcoded paths | `grep -rnE '/home/\|/Users/\|/root/\|/tmp/\|/var/' ...` (plus `/opt/`) | Zero matches in source files (only `/proc/self/status` at `child/src/main.rs:138`; binary `__pycache__/*.pyc` ignored by git) |
| Frozen forecasts unchanged | `git diff 7f1ede6 -- research/fresh_output_pay_once/FROZEN_FORECAST.md research/fresh_output_pay_once/frozen_forecast.json` | Empty |
| `pay_once` kernel/dispatch unchanged | `git diff 0c109680 -- research/fresh_output_pay_once/src/pay_once.rs research/fresh_output_pay_once/src/pay_once_kernels.rs` | Empty |
| `#![forbid(unsafe_code)]` on all 6 `src/*.rs` | `grep -rn 'forbid(unsafe_code)' research/fresh_output_pay_once/src/` | All 6 files (`census.rs`, `lib.rs`, `main.rs`, `pay_once.rs`, `pay_once_kernels.rs`, `proc_metrics.rs`) have it on line `1` |
| Plan parity (`plan.json` vs `plan_frozen.json`) | Python comparison across all 22 panels & 8 corpora | `panels_equal: True`, `22` panels, `167` batches, `24` rounds/batch, `4,008` rounds, `24,048` timed procs, `88` A/A intervals, all 8 corpus `gz_sha256`/`raw_bytes`/`raw_sha256`/`primary` exact match; all 5 shared `hash` values match `bench/physical_w5/plan.json` |
| Handoff corpus table parity | Python cross-check vs `plan.json` & `plan_frozen.json` | All 8 rows match (`gz_bytes`, `gz_sha256`, `raw_bytes`, `raw_sha256`, `hash`) |
| Pinned trees vs `15649f7f` | `git diff 15649f7f -- bench/physical bench/physical_w5 bench/physical_w6 research/integration_candidate research/w5_candidate research/w6_retained .cargo rust-toolchain.toml` | Empty (only `bench/workstation-queue.txt` differs vs `15649f7f`, due to `0fda0ae` inherited from `0c109680`; empty vs `0c109680`) |
| Draft freeze manifest | `cat bench/i9-pay-once.frozen` + `git rev-parse HEAD:<path>` | `status draft`; `pay_once=bd0976f6...`, `w5=2489e911...`, `w3=8214dcd6...`, `cargo=1854a3f0...`, `toolchain=25313630...`, `machinery=a9e072cd...` — all exact matches |
| Digest script | `bash bench/i9-pay-once-digest.sh` | `a9e072cd19233f573095517a0bea26fa80111b7ae5c8491ad8e08b7f51440bde` (covers `bench/{physical,physical_w5,physical_pay_once}`, `.just/i9-pay-once.just`, `bench/i9-pay-once-digest.sh`, `bench/bundle.sh`, `bench/{qual,ci,pay_once}_corpus.py`, `QUALIFICATION_PROTOCOL.md`, `plan_frozen.json`; `w5_corpus.py`, `pay_once_budget.py`, `freeze_manifest.py` covered by tree pins; `Justfile` excluded as in W5/W6) |
| No ready tag & untouched research branch | `git tag -l '*pay-once*'` & `git rev-parse research/fresh-output-pay-once` | No tag; `0c109680f78d932f5a458a1b295ea1541dcdbedc` |
| Child lockfile & deps | `bench/physical_pay_once/child/Cargo.{toml,lock}` | Repo-relative path deps (`../../../research/...`), `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, tracked `Cargo.lock` matching `research/fresh_output_pay_once/Cargo.lock` crate versions (`adler2 2.0.1`, `cfg-if 1.0.5`, `crc32fast 1.5.6`, `miniz_oxide 0.9.1`) |
| `freeze_manifest.py --verify` | `python3 -I research/fresh_output_pay_once/qualification/freeze_manifest.py --verify` | `ALL SHA-256 MATCH (9 frozen files)` |
| Adapter unit tests | `python3 -B -I bench/physical_pay_once/test_pay_once.py -v` | `Ran 14 tests in 0.849s — OK` |
| `child` parity & telemetry | Code review of `bench/physical_pay_once/child/src/main.rs` | Enforces `oneshot` + `calloc_4k`, parses both `cand` & `ctrl` symmetrically on every arm (`cand`/`same`/`ctrl` all 4 bytes), times `api`/`drop`/`rusage`/`VmHWM` with verbatim `Hash`/helpers from `bench/physical/child/src/main.rs`, emits `path`, `members`, `chunks_kept`, `fp_recoveries`, `spills`, `eff_cb` when `PHYSICAL_SHA256=1` |
| `pay_once_corpus.py` determinism | Code review of `bench/pay_once_corpus.py` | Uses `gzip.compress(..., compresslevel=6, mtime=0)` with `b[9] = 3` (Unix OS byte), pins `WD64_GZ_SHA256`, verifies exact compressed & decoded bytes/SHA-256 atomically via `.tmp` + `os.replace` |
| `.just/i9-pay-once.just` safety | Code review of `.just/i9-pay-once.just` | `DRY=1` only when `status draft` (`:45`), checks tree pins/cleanliness/digest/env overrides/toolchain, uses `--locked` and `-- --test-threads=1` (`:74`), matches `.just/i9-w6.just` error/budget/bundling handling |
