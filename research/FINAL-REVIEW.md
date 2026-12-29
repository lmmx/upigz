# Wave 3 Independent Final Review (`research/FINAL-REVIEW.md`)

**Verdict: `PASS`** (0 blockers; 5 minor non-blocking notes for the future qualification / production PR).

Reviewed independently from clean worktree `research/w3-final-review` (base `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`), building the candidate binary into a separate `CARGO_TARGET_DIR` so neither peer worktree was mutated.

## 1. Audited Wave 3 Branches

| Branch | Verified Remote SHA (`git ls-remote origin`) | Role | Status |
|---|---|---|---|
| `research/w3-integration-candidate` | `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` | Safe-Rust executable integration candidate | **PASS** |
| `research/upigz-programme-synthesis` | `976dc2feedca68b88105bdb05962e5c0467acf5b` | Charter, evidence trail, cost model, qualification plan | **PASS** |
| `master` | `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` | Untouched control baseline | **CLEAN** |

## 2. Remote SHA Verification

Checked `git ls-remote origin 'refs/heads/research/*' 'refs/heads/master' 'refs/tags/ready/*'` (17 remote refs) against every 40-hex SHA cited in the synthesis documents:

- `research/EVIDENCE-TRAIL.md`: **16/16** `branch+SHA` pairs match `origin` byte-for-byte (`0` mismatches, `15` unique 40-hex SHAs, `0` non-tip).
- `research/QUALIFICATION-PLAN.md`: **2/2** `branch+SHA` pairs match `origin` byte-for-byte (`0` mismatches).
- `research/CHARTER.md`: **1/1** `branch+SHA` pair matches `origin` byte-for-byte (`0` mismatches).

## 3. Lean 4 Verification (`research/upigz-programme-synthesis/lean/`)

- `export PATH="$HOME/.elan/bin:$PATH" && lake build Upigz`: **PASS** — `Build completed successfully (9 jobs).`, **0 warnings**.
- Source grep across `lean/Upigz/`: **0** `sorry`, **0** `admit`, **0** `native_decide`, **0** `axiom` declarations (only prose doc comments at `Upigz/StreamIntegrity.lean:7-8` and `Upigz/Composition.lean:37`).
- Axiom record check:
  - `research/CHARTER-AXIONS.txt`: **43** theorems audited, `0` non-standard axioms.
  - `research/PROOF-W2-AXIOMS.txt`: **71** theorems audited, `0` non-standard axioms.
  - Total: **114** audited theorems using only standard axioms (`propext`, `Classical.choice`, `Quot.sound`, or none).
- Cold `lake env lean --stdin` `#print axioms` spot-check across all 6 modules (`Upigz.Speculative.speculative_resolve`, `Upigz.Composition.resolveLZ77_suffix_window_deflate`, `Upigz.Composition.windowMap_minimal`, `Upigz.TokenReplay.replayTokens_eq_resolveLZ77`, `Upigz.RingLinear.ringLinear_192k_byte_sound`, `Upigz.BackwardPhi.traceBack_phi_eq_extractWindow`, `Upigz.StreamIntegrity.crc32_combine_eq_append`, `Upigz.StreamIntegrity.decodeAllMembers_list_exact`): **standard axioms only**.
- Worktree cleanliness: `git -C /home/antigravity/wt/w3-synthesis-qual status --short` empty after build.

## 4. Executable Candidate Verification (`research/integration_candidate/`)

All builds and tests used `CARGO_TARGET_DIR=/home/antigravity/wt/w3-final-review/target-cand` (peer worktree left completely unmodified).

- **Safety attribute:** `#![forbid(unsafe_code)]` enforced on `src/lib.rs:1` and `src/main.rs:1`; `rg` across `src/` found `unsafe` in doc comments only.
- **`cargo test --release`:** **6/6 PASS** (`0.08s`), including `tests::adversarial_suite_all_545_zero_gaps` (`src/lib.rs:178-201`), which asserts `results.len() == 545` and `(fail, panic_cnt, gap) == (0, 0, 0)`.
- **Cold `spectest 500`:** `SPECTEST_SUMMARY streams=500 short_lt32k=300 checks=2500 failures=0` (`3s`).
- **Full raw verification artifacts present on branch:**
  - `data/verify.txt`: `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`, `SPECTEST_SUMMARY streams=2000 short_lt32k=1200 checks=10000 failures=0`, `CORPUS_SUMMARY checks=120 status=PASS`.
  - `data/cachegrind/`: all **18** raw `.stderr` files present (`wd-64/stream`, `wd-64/fresh`, `source/stream` × 5 arms + `none` baseline).
- **Cold data cross-check (`REPORT.md` vs `data/`):** `bench_summary.json` (`11` measured post-warmup rounds, `24` cells), `cli_baselines.csv`, and `cachegrind.json` match `REPORT.md` identically: `m3a_lin_composed` wins **24/24** cells vs all arms and **24/24** vs `m3a_lin_base` (**22/24** 95% t-CIs strictly `< 1.00`).
- **Reproducible smoke script (`python3 bench_repro.py --smoke`):** **PASS** (executed on a temporary copy under `target-cand/smoke_copy` to avoid mutating the peer worktree, then removed): `fresh wd-256 t=4` `2.036 vs 1.803 GB/s` (`0.8854`), `stream wd-256 t=4` `2.723 vs 2.103 GB/s` (`0.7725`), `fresh source t=4` `0.253 vs 0.235 GB/s` (`0.9286`), `stream source t=4` `0.272 vs 0.278 GB/s` (`1.0216`). *(Cloud VM timings indicative only.)*
- **Optional ISA-L patch:** `git apply --check build-rs-optional-isal.patch` returned **`PATCH_CHECK=OK`**.
- **Correctness guards spot-checked:** Kraft completeness checks (`codes_complete`, `dynamic_header_strict`) at `src/fast_bce.rs:154,656-731`; `limit <= OUT_MARGIN (322)` guards at `src/fast_bce.rs:896`, `src/m1/m1_lin.rs:424`, and `src/m3a/fast.rs:853`.

## 5. Cost-Model & Qualification Helper Verification

- `python3 research/cost_model/test_model.py`: **17/17 PASS** (`0.604s`).
- `python3 research/qualification/test_qual.py`: **7/7 PASS** (`0.003s`).
- **Failed/stopped mechanisms preserved honestly** in `research/cost_model/baseline_predictions.json` and `model.py`:
  1. `M2a` (`3.477x u8_direct`, `1.638x M0` total)
  2. `M2b` (`0.00%` fires, `+13.9%` overhead)
  3. `M2c` (`mean run 2.995 < 4.0`, `1.839-2.258 B/B`, `+6.21M` indirect br)
  4. `M3a-Ring64k` (`35-50%` slower than `RingLinear`)
  5. `M3c` (`rev4k/rev8k`, `1.100-3.098x` slower than `m3a_lin_ctor_192k`)
  6. `M4` parallel tree `WindowMap` scans @ 1 MiB (`0.45-0.83x` vs `serial_dense`)
  7. `2-lit` multi-literal Huffman entries (`1.1545x` regression, `2.46x` build, `+2.71M Bcm`)
  8. `unsafe MaybeUninit` fresh-output buffer (`1.072x` vs safe `calloc`)
- **Uncertainty intervals preserved:** `i9_4k_fault_lock_uncertainty` encodes `pf_4k_lock_ns_opt/mid/pess = 100.0 / 300.0 / 600.0 ns` (ceilings `40.96 / 13.65 / 6.83 GB/s`) plus the explicit cloud-VM `MADV_HUGEPAGE` bimodal spike caveat.
- **Read-only `preflight.py` check:** Verified all 4 present shared corpora SHA-256 digests (`wd-256`, `wd-64`, `source`, `binary`) and flagged `build_rs_isal_gate.status == "FAIL_UNCONDITIONAL_ISAL"` on the unpatched root repository.

## 6. Hygiene & Governance Audit

| Check | Result | Evidence |
|---|---|---|
| Author & committer across all W1–W3 `research/*` branches | **PASS** | 15 branches, 22 commits: 100% `Louis Maddox <louismmx@gmail.com>`, `0` bad authors |
| Zero AI attribution in commit messages | **PASS** | 0 matches across all 22 commits |
| Zero AI attribution in W3 docs/code | **PASS** | `rg` matched only VM username path `/home/antigravity/...` |
| `master` untouched | **PASS** | `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` |
| `src/`, `Cargo.toml`, `build.rs` untouched on W3 branches | **PASS** | Empty `git diff --name-only` vs base |
| `bench/workstation-queue.txt` untouched | **PASS** | SHA-256 `464fb176481bc2c47ce44ae26f4184696ea1e14aafbbd25cf524c37d64445bb7` identical on `master`, `research/upigz-programme-synthesis`, `research/w3-integration-candidate` |
| Zero new `ready/*` tags | **PASS** | Only pre-existing `ready/bench-i9-race` (`9b840c08de0b11a959e533c5fa09e1dfc7d12af2`) |
| Zero new PRs opened / zero i9 dispatch | **PASS** | Latest PR is pre-existing `#23` (`pre-commit-ci-update-config`) |

### `QUALIFICATION-PLAN.md` Policy Audit (`OWNERSHIP.md`, `RULES.md`, `PERFORMANCE-POLICY.md`)

- **RULES B1 (correctness):** Pre-timing `545/545` adversarial, byte-exact SHA-256, and strict truncation parity required (`QUALIFICATION-PLAN.md:57-60`).
- **RULES B5 (memory safety):** Safe Rust default (`#![forbid(unsafe_code)]`); optional `unchecked` deferred to separate B5 review (`QUALIFICATION-PLAN.md:66`).
- **RULES C1/C2/C5/C6 (registration, immutability, i9 evidence, acceptance):** Pre-registered arms, stop rules never relaxed post-data, A/A `[0.95, 1.05]` noise gate (`QUALIFICATION-PLAN.md:87-104`, `research/qualification/analyze_qual.py:81`), explicitly **NOT queued, NOT tagged, NOT dispatched** (`QUALIFICATION-PLAN.md:3-7,169`).
- **PERFORMANCE-POLICY §2 & §4a:** Track A (fresh-output whole-member) and Track B (streaming bounded-memory `cap = threads + 2`) strictly separated (`:26-40`); call-only vs drop/`munmap`-included separated plus `calloc_4k` / `madv_hugepage` / `map_hugetlb` diagnostic (`:30-35`); `build.rs` `isal` fix documented (`:13-22`); exact SHA-256 corpora pinned (`:46-53`, with `wikidata` compressed digest honestly marked generated after `gzip -6 -n`); initial screen `<= 30 min` first (`:80,110-111`) with explicit §4a justification for the gated `~35–60 min` Phase 2 run (`:113-125`).

## 7. Minor Non-Blocking Notes (Exact `file:line`)

1. `research/integration_candidate/src/m1/tokens.rs:1575` (`w3-integration-candidate`): 1 `dead_code` warning (`method maybe_rewind is never used`). Safe to remove during production port.
2. `research/integration_candidate/src/main.rs:483` (`w3-integration-candidate`): `cmd_zcat` calls `std::fs::read(path)` upfront (honestly disclosed in `REPORT.md:109`). Replace with bounded streaming `read()` before running on multi-GB `wikidata`/`zbmath` inputs.
3. `research/integration_candidate/bench_repro.py:311` (`w3-integration-candidate`): `--smoke` writes `data/smoke_ab.csv` relative to `HERE`, requiring a copy when running against a read-only tree. Consider an optional `--out-dir` flag.
4. `research/qualification/run_screen.sh:26,42,45,53,56` (`w3-synthesis-qual`):
   - Lines `:42` and `:53` apply `timeout "${MAX_SECONDS}"` (`1800s`) independently to Track B and Track A (worst-case `60 min` combined rather than a single `30 min` cap).
   - Line `:26` uses uniform `CHUNK_KIB=1024` across all corpora instead of corpus-matched `256 KiB` (`binary`) / `64 KiB` (`source`).
   - Lines `:45,56` invoke `bench-stream`/`bench-fresh` CLI subcommands not yet wired directly on `upigz_integration_candidate` (matches `QUALIFICATION-PLAN.md:148`, which expects a frozen qualification harness binary `BIN`).
5. `research/qualification/preflight.py:107-116` (`w3-synthesis-qual`): `ok: true` in the JSON output checks required corpora only, even when `build_rs_isal_gate.status == "FAIL_UNCONDITIONAL_ISAL"`. Runbook/automation should assert `build_rs_isal_gate.status == "OK"` explicitly (as `QUALIFICATION-PLAN.md:22` specifies).
