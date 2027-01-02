# Independent review of the 0.1.10 registration

**2 January 2027 · independent adversarial review prior to freeze.** Read at candidate commit `7f5e83e3a790f03531cc36d82513d2f560a4b524`. **PROCEED.**

## Checked

- **Source & pins (`bench/qual_0_1_10/pin.json`):** `cand.commit` (`7f5e83e3`) and its `src` (`c35b953c`), `Cargo.toml` (`7cb44fde`), and `Cargo.lock` (`9b960125`) hashes match `git rev-parse`. `cand018.overlay` SHA-256 digests match `src/decode/tokens.rs` and `src/decode/tables.rs` at `7f5e83e3`, and `0.1.8` (`771b9492`) does not reference any symbol removed from `tables.rs` outside `tokens.rs`. `base` (`05d03b44`) matches published `0.1.9`'s pinned crate SHA-256 (`7c2d120f…`); `base018`, `wd-race`, and `long-runs` match `bench/qual_0_1_9/pin.json` verbatim. Diff vs `master` and vs `0.1.9` source touches only `src/decode/tokens.rs` and `src/decode/tables.rs` (zero `unsafe`; `replay.rs`, `direct.rs`, `lead.rs`, `stream.rs`, `fresh.rs` untouched).
- **Schedule, math, and gates (`bench/qual_0_1_10/rule.py`):** Verified `13,435` total rows across 15 steps, `69` scored cells, `25` A/A controls, `12` in-block replay composability cells (`wd-256`, `stream`/`fresh`, `d`/`g`, 4/10/20T), and `162` distinct outputs checked in `exact()`. All sample sizes queried by `interval()` (`16, 24, 32, 48`) are present in `T975`. Round 0 warmup is unscored and every pair `p` runs forward (`2*p - 1`) then reversed (`2*p`) with `base018`/`cand018` inside the exact same mirrored blocks as `base`/`cand`. All five gates match `registration.md` and `PERFORMANCE-POLICY.md` §2 (with the same documented single-worker direct-route and 64 KiB member exceptions accepted in `0.1.9`, plus a stricter 20T `primary_gain` requirement in both builds). The 12.0 GB/s target is reported cleanly outside the verdict gates. All 7 offline tests in `test_qual_0_1_10.py` pass; `ruff check` and `ruff format --check` pass.
- **Harness & tooling (`bench/qual_0_1_10/i9.py`, `.just/qual_0_1_10.just`, `Justfile`, `.github/workflows/test.yml`):** Verified 4-arm compatibility with shared `bench/qual_0_1_7/build.sh`, `q6.command()`, `summary()` on both PASS and INVALID reports, and `commits.txt` with `bench/submit.sh`.
- **Registration & forecasts (`docs/journal/2027-01-02-i9-qual-0.1.10/registration.md`):** Every projected GB/s figure checks out against `0.1.9`'s measured i9 baselines. Forecasts are prospective, grounded in the i9 timing model's Pass-1 shares and branch-bound regime, and appropriately conservative relative to 4-vCPU VM screens. Policy §4a's three cost questions are answered; weighting by `0.1.9` i9 per-cell speeds places realistic total wall time around 26–28 minutes, comfortably below the 30-minute threshold and 60-minute limit.
- **Research evidence (`research/pass1_tokens/`):** Recomputed wall/CPU geometric means, 95% CIs, breakdowns, negative results (`p1a`–`p1h`, `p1i2`, `p1j`, `u8` ring, wider `DB`), and composability interactions directly from the five `.jsonl.gz` datasets (4,344 rows total); all reported figures match to 4 decimal places.
- **Attribution:** `check_ai_attribution.py range master..HEAD` and a scan of all new/modified files found zero violations.

## Post-review cleanups applied before freeze

All four optional non-blocking items raised in review were applied prior to generating `bench/i9-qual-0.1.10.frozen`:

1. Cached `rule._expected()` inside `bench/qual_0_1_10/test_qual_0_1_10.py:rows()` to avoid recomputing SHA-256 shuffles in unit tests.
2. Removed unused `T975.setdefault(64, ...)` in `bench/qual_0_1_10/rule.py`.
3. Updated the expected runtime in `registration.md` from ~24 min (linear row scaling) to ~27 min (throughput-weighted i9 estimate, ~26–28 min).
4. Fixed the `LIT_CHUNK`/`CMD_CHUNK` constant-name typo to `LITS_CHUNK`/`CMDS_CHUNK` in `research/pass1_tokens/results.md`.

## Conditions before tagging `ready/bench-i9-qual-0-1-10`

- `bench/i9-qual-0.1.10.frozen` matches every recipe input (including `registration.md` and this `review.md`).
- Untimed dry check (`just bench-i9-qual-0-1-10 1`) verifies all 162 exact outputs by SHA-256.
- All CI checks and commit statuses are green on the frozen PR head.
