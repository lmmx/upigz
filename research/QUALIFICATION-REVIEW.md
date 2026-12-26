# Independent Exact-Head Cold Review (`research/i9-qualification-ready`)

> **Verdict: `PASS` (0 blockers)**
>
> Audited strictly from a fresh detached clone (`/tmp/qual-exact-head-audit`) at the exact remote head SHA verified via `git ls-remote origin`. No peer worktree, `master`, `bench/workstation-queue.txt`, `ready/*` tags, PRs, or CI workflows were mutated or triggered.

## 1. Audited Coordinates

| Field | Value |
|---|---|
| Branch audited | `research/i9-qualification-ready` |
| Exact remote SHA (`origin`) | `ce34024c93dd55e741837eebf7268f596785c3df` |
| `master` SHA (untouched) | `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` |
| Existing tag `ready/bench-i9-race` | `9b840c08de0b11a959e533c5fa09e1dfc7d12af2` (zero new `ready/*` tags) |
| Review branch | `research/i9-qualification-review` |
| Temporary audit dirs | `/tmp/qual-exact-head-audit` and `/tmp/qual-cold-dryrun` (removed after evidence capture) |
| Author / Committer across all 5 branch commits | `Louis Maddox <louismmx@gmail.com>` (5/5 commits) |

## 2. Verification Matrix (Checks a–j)

| # | Check | Command / Scope | Result |
|---|---|---|---|
| **a** | Root crate default build (no `libisal`), `ldd`, `spectest 50`, opt-in `--features isal` | `cargo build --release --locked`; `ldd target/release/upigz`; `target/release/upigz spectest 50`; `cargo build --release --locked --features isal --target-dir target/isal` | **PASS** — default build succeeded (`25.92s`, 10 pre-existing upstream dead-code warnings, zero added by patch); `ldd` shows **zero `libisal` linkage** (`linux-vdso`, `libgcc_s`, `libc`, `ld-linux`); `spectest 50` passed (`50 streams, 99 block starts checked (both decoders), 56 with history shorter than 32 KiB; no counterexample`); `--features isal` built cleanly (`30.55s`) linking `libisal.so.2`. |
| **b** | Integration candidate safety, warnings, and adversarial suite | `research/integration_candidate/` (`CARGO_TARGET_DIR=.../target-cand`), `cargo build --release`, `cargo test --release` | **PASS** — `#![forbid(unsafe_code)]` on both `src/lib.rs:1` and `src/main.rs:1`; static `grep` confirms **0 `unsafe` blocks** outside isolated `src/bin/upigz_qual/sys.rs` (B5-documented); **0 compiler warnings** on both `cargo build --release` (`21.59s`) and `cargo test --release` (`24.15s`); `10/10` lib tests (incl. `adversarial_suite_all_545_zero_gaps`: `545/545`, `0 fail, 0 panic, 0 known_gap`, plus tiny 256 KiB window tests & `decode_fresh_into_padded_*`) + `1/1` `upigz_qual` FIPS 180-4 SHA-256 vector test. |
| **c** | Bounded compressed-input `zcat` byte-exactness & `wait4` peak RSS | `wd-256.json.gz` (`40,095,641 B` / `38.24 MiB` gz, `268,385,295 B` / `255.95 MiB` raw, SHA-256 `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`) | **PASS** — `std::fs::read` absent from default streaming path (`src/main.rs:549-578`, used only under `--fresh`). All 3 runs exact SHA-256 & length: `4T 64K --window-kib 256` `wall=843.5 ms`, `maxrss=11,520 KiB` (`11.25 MiB`, `0.29×` gz, `0.04×` raw, `minflt=10,745`); `1T 1024K default` `wall=956.7 ms`, `maxrss=37,884 KiB` (`37.00 MiB`, `0.97×` gz, `0.14×` raw, `minflt=24,698`); `4T 1024K default` `wall=647.1 ms`, `maxrss=72,840 KiB` (`71.13 MiB`, `1.86×` gz, `0.28×` raw, `minflt=27,810`). |
| **d** | Clean smoke run (`bench_repro.py --smoke`) | `python3 research/integration_candidate/bench_repro.py --smoke` | **PASS** — builds, runs 10+1 unit tests, runs 2-round matched A/B into a `TemporaryDirectory()`; zero tracked or `data/` files modified (`git status --short -- ':!target-cand/'` empty; see note §5.1 on `CARGO_TARGET_DIR`). |
| **e** | Strict `preflight.py` | `python3 research/qualification/preflight.py --corpora-dir /home/antigravity/upigz-corpora --repo-root . --require-keys wd-256-gz,wd-64-gz,source-gz,binary-gz --corpus-chunks wd-256:1024,wd-64:1024,binary:256,source:64 --alloc-modes calloc_4k,madv_hugepage --no-require-perf` | **PASS** — without `/home/antigravity/upigz-corpora/venv/bin` on `PATH`, strictly refused missing `rapidgzip` (`rc=1`, `ok: false`); with `venv/bin` on `PATH`, returned `rc=0`, `ok: true`, `build_rs_isal_gate.status == "OK"`, `alloc_modes: {calloc_4k: OK, madv_hugepage: OK}`, all 4 required corpora `OK` (`wd-256`, `wd-64`, `source`, `binary`). |
| **f** | Qualification refusal & unit test suite | `python3 research/qualification/test_qual.py` | **PASS** — `15/15 OK` (`1.203s`), covering missing cells/rounds/arms/A/A, mixed tracks, failed/non-exact rows, invalid `alloc_mode`, `madvise_rc != 0`, strict `build.rs` `isal` gate refusal, unprovisioned `map_hugetlb` refusal vs explicit `SKIPPED_UNPROVISIONED`, generated corpus digest pinning + post-pin tamper refusal, tampered `.gz` refusal, failing `BIN` inside `run_screen.sh`, combined `MAX_SECONDS=1` timeout enforcement, and existing `OUT_DIR` refusal. |
| **g** | Live CLI refusal probes (`upigz_qual`, `analyze_qual.py`, `zcat`) | Direct binary invocations (exact outputs in §3) | **PASS** — all 6 live refusal probes exited non-zero with clear error messages; zero silent fallbacks or panics. |
| **h** | Fresh cold local dry run (`run_screen.sh`) | `/tmp/qual-cold-dryrun` (`USE_PERF=0`, `THREADS=1,2,4`, `ROUNDS=4`, `CORPUS_CHUNKS=wd-64:1024,binary:256,source:64`, `ALLOC_MODES=calloc_4k,madv_hugepage`, `MAX_SECONDS=1800`) | **PASS** — completed steps `[1/5]`..`[5/5]` inside single combined `1800s` budget; `corpus_manifest.json` pinned before timing; Track B & Track A strictly separated (`call_ms` & `drop_inc_ms` separate); `SHA256SUMS` **10/10 `OK`**; returned `DRY_RC=2` (`INVALID_AA_NOISE_GATE`) on noisy `n=3` VM data with zero structural errors (exact receipt in §4). |
| **i** | Lean proofs, cost model, & Wave 1–3 evidence | `lake build Upigz`; `python3 research/cost_model/test_model.py`; artifact presence & `sorry`/`axiom` grep | **PASS** — `lake build Upigz`: `Build completed successfully (9 jobs)`, **0 warnings, 0 `sorry`, 0 `admit`, 0 custom `axiom`** (all 6 modules present: `BackwardPhi`, `Composition`, `RingLinear`, `Speculative`, `StreamIntegrity`, `TokenReplay`); `cost_model/test_model.py`: `17/17 OK` (`0.564s`); `CHARTER.md`, `EVIDENCE-TRAIL.md`, `FINAL-REVIEW.md`, `QUALIFICATION-PLAN.md`, and Wave 3 `research/integration_candidate/data/` all preserved intact. |
| **j** | Governance & hygiene | `git log`, `git diff`, `git ls-remote`, `gh pr list`, `gh run list` | **PASS** — all 5 commits authored & committed as `Louis Maddox <louismmx@gmail.com>`; zero AI attribution in commits/code/docs (only operational section heading `Exact Next Action for Claude When i9 Capacity Opens` as requested); `master` untouched at `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`; `bench/workstation-queue.txt` diff is 0 lines; zero new `ready/*` tags; zero new PRs (latest PR #23 `2026-11-23`); zero new CI dispatches (latest run `2026-12-21`). |

## 3. Live CLI Refusal Probe Outputs

Host HugeTLB state during probes: `HugePages_Free: 0`, `Hugepagesize: 2048 kB`.

| Probe | Exit Code | Output |
|---|---:|---|
| 1a. Tampered manifest (`gz_sha256="0"*64`) on `upigz_qual verify` | `2` | `ERROR: corpus 'source' gz_sha256 mismatch: expected 0000000000000000000000000000000000000000000000000000000000000000, got c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446` |
| 1b. Tampered manifest (`gz_sha256="0"*64`) on `upigz_qual bench-stream` | `2` | `ERROR: corpus 'source' gz_sha256 mismatch: expected 0000000000000000000000000000000000000000000000000000000000000000, got c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446` |
| 2. Invalid `--alloc-modes bogus` on `upigz_qual bench-fresh` | `2` | `ERROR: invalid alloc_mode 'bogus'; allowed: calloc_4k, madv_hugepage, map_hugetlb` |
| 3. Unprovisioned `map_hugetlb` without `--allow-skip-hugetlb` on `upigz_qual bench-fresh` | `2` | `ERROR: REFUSED: map_hugetlb requested without --allow-skip-hugetlb, but HugePages_Free=0 < needed=1 (Hugepagesize=2097152 B). Never silently downgrading to 4K.` |
| 4. Missing/unrecognized expected cell (`source,nonexistent_corpus`) in `analyze_qual.py` | `2` | `overall=INVALID_MISSING_CELLS`, `errors=["missing expected corpora: ['nonexistent_corpus']", "missing expected cell: ('stream', 'nonexistent_corpus', 1, 'stream_bounded', 'call_ms')"]` |
| 5. Truncated gzip (first 50,000 B of `wd-64.json.gz`) in `upigz_integration_candidate zcat 2 64` | `1` | `zcat stream failed: input overrun` (zero panic) |

## 4. Cold Local Dry-Run Receipt (**Cloud VM Functional Dry Run — NOT Acceptance Evidence**)

Command executed from `/tmp/qual-exact-head-audit` into `/tmp/qual-cold-dryrun`:

```bash
OUT_DIR=/tmp/qual-cold-dryrun \
CORPORA_DIR=/home/antigravity/upigz-corpora \
BIN=/tmp/qual-exact-head-audit/target-cand/release/upigz_qual \
USE_PERF=0 THREADS="1,2,4" ROUNDS="4" \
CORPUS_CHUNKS="wd-64:1024,binary:256,source:64" \
ALLOC_MODES="calloc_4k,madv_hugepage" MAX_SECONDS="1800" \
PATH="/home/antigravity/upigz-corpora/venv/bin:$PATH" \
  bash research/qualification/run_screen.sh
```

- **Pre-timing digest pinning confirmed (mtime order):**
  - `corpus_manifest.json`: `2026-12-26 20:10:24.958Z` (`schema=upigz-qual-corpus-manifest-v1`, 3 corpora pinned with `gz_bytes`, `gz_sha256`, `raw_bytes`, `raw_sha256`, `chunk_kib`, `generated`)
  - `verify.txt`: `2026-12-26 20:10:29.172Z` (`ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`; `MANIFEST_VERIFY_SUMMARY corpora=3 status=PASS`)
  - `track_b_stream.csv`: `2026-12-26 20:10:39.112Z` (`216` rows, `tracks=['stream']`, `metrics=['call_ms']`, `alloc_modes=['stream_bounded']`, all `status=0, exact=true`)
  - `track_a_fresh.csv`: `2026-12-26 20:11:03.608Z` (`864` rows, `tracks=['fresh']`, `metrics=['call_ms', 'drop_inc_ms']`, `alloc_modes=['calloc_4k', 'madv_hugepage']`, all `status=0, exact=true`, all `madv_hugepage` rows `madvise_rc=0`, `wd-64` `madv_hugepage` `anon_huge_kb` `min=65536 max=65536`)
  - `SHA256SUMS`: `2026-12-26 20:11:03.737Z`
- **Track separation & analyzer verdicts:**
  - `summary_track_b.json`: `track=stream`, `errors=[]`, `n_aa=9`, `n_cmp=9`, `metrics=['call_ms']`, `overall=INVALID_AA_NOISE_GATE`
  - `summary_track_a.json`: `track=fresh`, `errors=[]`, `n_aa=36`, `n_cmp=36`, `metrics=['call_ms', 'drop_inc_ms']`, `overall=INVALID_AA_NOISE_GATE`
  - Overall script exit code: `DRY_RC=2` (sealed with `SHA256SUMS` because zero structural errors; non-zero propagated for A/A verdict on noisy `n=3` shared VM data).
- **Digest verification:** `(cd /tmp/qual-cold-dryrun && sha256sum -c SHA256SUMS)` → **10/10 `OK`** (`SHA256SUMS` SHA-256: `c816923b6351470bb31bcf3eb8afb0784f39e57720ad7cbf7b810d4f8b3b7176`).
  - `614d8b2c42af4a80318d01ac6e42b58288f1234d3f00db21c7ff4a4ca7ac0765  ./corpus_manifest.json`
  - `2a0b99d8c4e456e0c09ff081a378b0c4a4e5aae38071d4e2357fcc77ce916803  ./preflight.json`
  - `6f086594cad7cb0be6e2d3d07f9f8452274cda39447636f5690ba1d8cce9a  ./screen_meta.json`
  - `3ece9156f94eff2d4afba4096885561654af15bd1aad6fbec26f71df4ae5897e  ./summary_track_a.json`
  - `856f0e7fdccf07e5d8b4d936d2f6011f067a12c5ca6868d0b3896f1415ffaf58  ./summary_track_b.json`
  - `591e01a51472c897d1e1d05b4dfcf83f34c0f0a14facc6e65f6319cdc42d91f8  ./track_a_fresh.csv`
  - `0647580d9ee28af1cc48f98ebcea04bc7d8050aa9d316554844f8b870eee228d  ./track_b_stream.csv`
  - `c1f6f43f59cc2558365d5c4e25ad2353e8752691ef14b0db789b51145e8c130e  ./perf_track_a.txt`
  - `c1f6f43f59cc2558365d5c4e25ad2353e8752691ef14b0db789b51145e8c130e  ./perf_track_b.txt`
  - `2c28737033b6fd1121142bb32ebb095524eb58af3f3fa4646f5bad0a0540f83e  ./verify.txt`

## 5. Non-Blocking Observations

1. **`.gitignore` and `target-cand/`:** Root `.gitignore` ignores `/target` but not `/target-cand`, so building with `CARGO_TARGET_DIR=<repo>/target-cand` leaves `?? target-cand/` in `git status --short` (whereas zero tracked files or `data/` files were modified by `bench_repro.py --smoke` or `run_screen.sh`).
2. **`rapidgzip` on `PATH`:** On this VM `rapidgzip` resides in `/home/antigravity/upigz-corpora/venv/bin`, which `preflight.py` correctly requires on `PATH` unless `--skip-tools` is passed.
3. **`research/integration_candidate/bench_repro.py:167`:** Full (non-smoke) CLI baseline comparison hardcodes `/home/antigravity/lmmx/upigz/target/release/upigz`; unused by `--smoke` and `run_screen.sh`.
4. **`research/QUALIFICATION-PLAN.md:158`:** Preflight example passes `zbmath-gz` in `--require-keys` alongside screen `--corpus-chunks`, so `HugePages_Free` is sized against `zbmath`'s 10.77 GB raw size during that preflight call (handled cleanly when `--allow-skip-hugetlb` is set).
5. **Track A timing boundary (`src/bin/upigz_qual/main.rs:823-866`):** `call_ms` includes `FreshBacking::alloc(mode, raw_len)` + zero-copy decode + demand-faulting; `drop(backing)` is timed separately as `drop_ms` outside `call_ms`, and `drop_inc_ms = call_ms + drop_ms` is emitted on its own row.
6. **Hardware scope:** All cloud VM runs above are functional verification only and **not** bare-metal i9-10900K acceptance evidence (`RULES C5`).

## 6. Final Verdict

**`PASS`** — `research/i9-qualification-ready` @ `ce34024c93dd55e741837eebf7268f596785c3df` passes every independent exact-head cold review gate with **0 blockers**. Ready to hold untouched until bare-metal i9-10900K capacity opens and Louis authorizes execution.
