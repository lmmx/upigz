# Bare-Metal i9-10900K Qualification Plan (`research/QUALIFICATION-PLAN.md`)

> **STATUS: DRAFT / NOT QUEUED, NOT TAGGED, NOT DISPATCHED.**
> - `bench/workstation-queue.txt` is **NOT** modified.
> - Zero `ready/*` tags are set.
> - Zero jobs are dispatched to the i9-10900K workstation.
> - Do **NOT** execute until `lmmx/mibz2` frees workstation capacity and Louis explicitly authorizes the run.

Governed by [`docs/team/OWNERSHIP.md`](../docs/team/OWNERSHIP.md), [`docs/team/RULES.md`](../docs/team/RULES.md) (`B1`, `B5`, `C1`, `C2`, `C5`, `C6`), and [`docs/team/PERFORMANCE-POLICY.md`](../docs/team/PERFORMANCE-POLICY.md) (`§2` & `§4a`).

---

## 1. Mandatory Pre-Registration Prerequisite: Fix `i9-race/20261122T160855Z`

The previous i9 attempt (`i9-race/20261122T160855Z`) failed as `INVALID` before timing any arm because root `build.rs:1-8` unconditionally compiles `csrc/isal_shim.c` and emits `cargo:rustc-link-lib=isal` even when `libisal-dev` is absent.

**Required fix on the qualification branch (outside `research/` — NOT applied here):**
Apply `research/integration_candidate/build-rs-optional-isal.patch` (from `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`), which:
1. Adds optional feature `isal = []` to root `Cargo.toml` (**off by default**).
2. Gates `build.rs` compilation/linking of `csrc/isal_shim.c` and `-lisal` (and `Arm::Isal` in `src/main.rs`) behind `#[cfg(feature = "isal")]`.
3. Keeps the standalone `igzip` CLI binary as the ISA-L benchmark arm.
4. Passes `python3 research/qualification/preflight.py --corpora-dir <DIR> --repo-root .` with `build_rs_isal_gate.status == "OK"`.

---

## 2. Two Strictly Separated Tracks (Never Mixed)

### Track A — Fresh-Output Whole-Member
- Allocates the full output member upfront (single contiguous allocation; no `2×` doubling bug).
- Reports **call-only** (`dec_ms`) and **drop/`munmap`-included** (`dec_ms + drop_ms`) as **separate metrics**.
- Records `minflt`, `AnonHugePages`, `thp_fault_alloc`, `compact_stall`, and isolated subprocess peak RSS (`maxrss`).
- **Page-backing diagnostic sub-matrix** (settles the 8–10 GB/s fresh-output `mmap_lock` & THP bimodal cliff uncertainty on bare-metal i9-10900K):
  1. `calloc_4k`: safe `vec![0u8; exact_len]` (`4 KiB` anonymous demand-zero baseline).
  2. `madv_hugepage`: `2 MiB`-aligned `mmap` + `madvise(MADV_HUGEPAGE)` (tests whether bare-metal Linux avoids the cloud VM's bimodal `sys` spike).
  3. `map_hugetlb`: pre-reserved `MAP_HUGETLB` (`2 MiB`, run only when `HugePages_Free` covers the allocation; never alters system sysctl automatically).

### Track B — Streaming Bounded-Memory
- Caller-owned reusable scratch & buffer pool with **`cap = threads + 2`** recycled chunk buffers and bounded compressed `read()` (zero `std::fs::read` upfront copy for CLI arms).
- Measures steady-state throughput to `CountingSink` / `/dev/null`, peak RSS, and `minflt` (expect `0` steady-state chunk faults).
- Also runs a separate **CLI-only table** (`igzip`, `libdeflate-gunzip`, `rapidgzip --verify`, `upigz` CLI) strictly separated from in-process library arms.

---

## 3. Pinned Corpora & SHA-256 Digests

| Key | Class | File | Compressed B | Compressed SHA-256 | Raw B | Raw SHA-256 |
|---|---|---|---:|---|---:|---|
| `wikidata` | **primary** | `wd-race.json` → `gzip -6 -n` | *(generated)* | *(verified after `gzip -6 -n`)* | `1,342,125,409` | `9b4322c6ae2a3614edb66fb94a1a99dcaa4344ac2cf5723199fb650fba8abb8a` |
| `zbmath` | **secondary-large** | `zbmath-kg-ttl-2026.tar.gz` | `1,621,106,686` | `c88225a0e9f742d3725bfe84a0755decf3ef37eb3c6d7e9824ab18875b962079` | `10,765,271,040` | `6f0781f6675cccd3edf74276ad2998a453df1d2e41fcc8d69308774fc08f07be` |
| `wd-256` | screen | `wd-256.json.gz` | `40,095,641` | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | `268,385,295` | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `wd-64` | screen | `wd-64.json.gz` | `10,152,896` | `6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b` | `67,098,931` | `f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3` |
| `source` | **secondary** | `source.tar.gz` | `387,871` | `c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446` | `1,423,360` | `273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d` |
| `binary` | **secondary** | `binary.tar.gz` | `4,914,340` | `5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96` | `17,428,480` | `bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6` |

*(Note: `wd-race.json` is built via `python3 bench/wikidata_corpus.py build <OUT>`; `zbmath-kg-ttl-2026.tar.gz` via `python3 bench/zbmath_corpus.py fetch <OUT>`. If a larger 64 MiB `source`/`binary` pair is added later, it must be pinned in a new registration — never substituted into this one per `RULES C2`.)*

**Mandatory pre-timing correctness gate (`RULES B1`):**
- `545/545` adversarial edge/multi-member checks (`0 fail, 0 panic, 0 known_gap`).
- Byte-exact SHA-256 output on every corpus × arm × thread count.
- Strict truncation/corrupt-input parity (never `rc=0` on truncated or corrupt `FHCRC`/CRC-32/`ISIZE`).

---

## 4. Pre-Registered Arms & Thread Grid

**In-process library arms** (safe Rust default; `#![forbid(unsafe_code)]`; optional `unchecked` arm only under separate `RULES B5` review & Miri/mutation gate):
1. `M3a-lin-composed` — primary candidate (Wave 3 integration: `R192K` default; `R160K` optional secondary L2 check on i9's `256 KiB` L2)
2. `M1-lin-composed` — hardened `R192K` re-decode arm (tests `1.73` vs `2.12 B/B` DRAM crossover at `10–20T`)
3. `M0-branchless-composed` — fair repaired control (`resolve_m0_fastskip_8x`, no `main.rs:531` bug)
4. `upigz-master-control` — unmodified `7e092a6ea42377f0f127aa970f9f35c1b10dabfc` baseline (with `build.rs` `isal` gated off)
5. `M3a-lin-composed_aa1` / `_aa2` — duplicate A/A noise control arms

**Separate CLI baseline arms** (strictly separate table, `stdout → /dev/null`, tiny parent for clean `maxrss`):
- `rapidgzip 0.16.2 --verify` (`-P t`)
- `igzip 1t` (`igzip -dc`, `2.31.0`)
- `libdeflate-gunzip 1t` (`libdeflate-gunzip -dc`, `1.19`)
- `upigz` CLI streaming (`-P t`)

**Thread grid:**
- **Initial screen (`<= 30 min`):** `t ∈ {1, 4, 10, 20}` (all 4 screen/secondary corpora + `wd-race` if time permits).
- **Full adoption run (only if initial screen passes):** `t ∈ {1, 2, 4, 8, 10, 16, 20}` across `wikidata`, `zbmath`, `source`, `binary`, `11` post-warmup shuffled rounds (`round 0` dropped).

**Hardware PMU counters (`perf stat`):** `cycles`, `instructions`, `cache-misses`, `dTLB-load-misses`, `page-faults`, plus DRAM BW (via `uncore_imc/data_reads,data_writes/` if exposed without root, recorded best-effort).

---

## 5. Statistical Method, Decision Rules & Stop Rules (`RULES C1/C2/C6`, `PERFORMANCE-POLICY.md §2`)

1. **Pairing & estimator:** Same binary, Fisher-Yates shuffled arm order per round, `12` rounds (`round 0` warmup dropped → `11` timed rounds), log-scale geometric mean ratio (`candidate / control`) and two-sided 95% Student's t-CI (`df = 10`, `t = 2.228139`). Implemented verbatim in `research/qualification/analyze_qual.py`.
2. **A/A noise gate (mandatory validity check):** Run outcome is `INVALID` unless every A/A pair's 95% CI lies wholly inside **`[0.95, 1.05]`**.
3. **Primary rule (`wikidata`):**
   - **Primary gain:** at least one thread count has 95% CI upper bound `< 1.00`.
   - **No primary loss:** no thread count has 95% CI lower bound `> 1.00`.
4. **Secondary rule (`source`, `binary`, `zbmath`):**
   - `<= +5%` point estimate: accepted and listed.
   - `+5% < loss <= +10%`: accepted only if primary gain at that thread count is `>= 2×` secondary loss.
   - `> +10%`: requires Louis's sign-off (`HOLD_SECONDARY_OVER_10PCT`).
5. **Memory rule:** Peak RSS growth `<= +10%` (or satisfies `PERFORMANCE-POLICY.md §2` trade rule: `>= 5%` primary gain, growth `% <= 2×` gain `%`, absolute growth `<= 64 MiB`). Streaming Track B is expected to **cut** peak RSS sharply.
6. **Stop rules (pre-registered, never relaxed after data — `RULES C2`):**
   - Any byte-exactness failure, panic, or silent truncation acceptance → **immediate STOP (`INVALID`)**.
   - A/A CI outside `[0.95, 1.05]` → **STOP (`INVALID`)**; investigate thermal throttling/background load before any fresh run.
   - `M3a-lin-composed` fails to beat `M0-branchless-composed` beyond noise on `wikidata` at **all** `t ∈ {4, 10, 20}` in Track B → **STOP adoption**, diagnose via PMU `DRAM BW` / `L2` misses (`R160K` vs `R192K`).
   - `MADV_HUGEPAGE` shows bimodal spikes (`max/min > 1.5×`) → mark `MADV_HUGEPAGE` unsuitable as default; evaluate `MAP_HUGETLB` or keep `calloc_4k`.
   - Initial screen hits `timeout 1800` (30 min) → halt cleanly and report partial results without extending silently.

---

## 6. `PERFORMANCE-POLICY.md §4a` Time-Budget Justification

**Phase 1 — Initial Screen (`<= 30 minutes`, hard-capped via `timeout 1800`):**
- Under §4a, runs `<= 30 min` are proportionate screening evidence. Estimated duration on i9-10900K: ~`8–14 min` (`wd-256` 268 MB × 4 thread counts × 12 rounds + `source`/`binary` + Track A page-backing diagnostic + `verify` gate).

**Phase 2 — Full Adoption Run (`~35–60 min`, gated — run ONLY if Phase 1 passes):**
1. **Decision it changes:**
   - *Pass:* Authorizes merging safe-Rust `M3a-lin-composed` into `src/` (replacing `par.rs` u16 marker-resolve) and choosing the default fresh-output page backing (`calloc_4k` vs `MAP_HUGETLB`) and `RingLinear` size (`R192K` vs `R160K`).
   - *Fail:* Keeps `M0-branchless-composed` / `M1-lin-composed` or scopes `M3a-lin` to streaming-only CLI (`zcat`) without altering whole-member defaults.
   - *Inconclusive:* Stops short of merging defaults; uses PMU counters (`dTLB-load-misses`, `cache-misses`, DRAM BW) to pick the single follow-up experiment (e.g., B5-reviewed `unchecked` feature vs `R160K`).
2. **Causal relevance of each condition:**
   - `t ∈ {1, 2, 4, 8, 10, 16, 20}` spans 1T compute, DDR4 saturation (`~4–10T`), physical-core ceiling (`10T`), and HT scaling (`16–20T`) — unreachable on CI's small vCPU count or cloud VMs.
   - `wikidata` (`1.34 GB`) and `zbmath` (`10.77 GB`) exceed the i9's `20 MiB` L3 by `67×–538×`, exercising real DRAM write traffic (`2.12` vs `5.66 B/B`) and `mmap_lock` fault contention.
   - Track A `4K` / `MADV_HUGEPAGE` / `MAP_HUGETLB` directly tests whether `8–10 GB/s` fresh-output whole-member is physically achievable on DDR4.
   - `source` / `binary` guard against secondary regressions on higher-`sym/B` (`0.20–0.24`), shorter-match workloads where `M3a` token overhead (`0.41 B/B`) is nearly `2×` Wikidata's (`0.23 B/B`).
3. **Why cheaper evidence won't do:**
   - Cloud VM timings are non-representative (`2 MiB` L2, `260 MiB` simulated LL, no PMU, KVM THP cliff).
   - Static Cachegrind counts cannot measure real DDR4 RFO bandwidth saturation, HT contention, `mmap_lock` serialization, or `munmap` TLB shootdowns across `10C/20T`.

---

## 7. Exact Next Action for Claude When i9 Capacity Opens

> **STATUS: NOT queued in `bench/workstation-queue.txt`, NOT tagged `ready/*`, NOT dispatched to i9.**
> Execute these commands **only after** `lmmx/mibz2` frees bare-metal i9-10900K capacity and Louis explicitly authorizes the run.

```bash
# 0. Check out the ready qualification branch on the i9 workstation
git fetch origin research/i9-qualification-ready
git checkout -B i9-qual origin/research/i9-qualification-ready

# 1. Build root control (zero libisal) and frozen qualification harness binary (0 warnings)
cargo build --release --locked
ldd target/release/upigz | grep -q libisal && { echo "ERROR: libisal linked!"; exit 1; } || echo "OK: zero libisal"
CARGO_TARGET_DIR=target-cand cargo build --release --manifest-path research/integration_candidate/Cargo.toml

# 2. Prepare pinned corpora (wd-race.json compressed with gzip -6 -n; zbmath fetched from Zenodo)
export CORPORA_DIR=/path/to/upigz-qual-corpora
mkdir -p "${CORPORA_DIR}"
python3 bench/wikidata_corpus.py build "${CORPORA_DIR}"
gzip -6 -n -k "${CORPORA_DIR}/wd-race.json"
python3 bench/zbmath_corpus.py fetch "${CORPORA_DIR}"

# 3. Run helper refusal tests & strict preflight (verify ok: true, isal gate OK, tools present)
python3 research/qualification/test_qual.py
python3 research/cost_model/test_model.py
python3 research/qualification/preflight.py \
  --corpora-dir "${CORPORA_DIR}" \
  --repo-root . \
  --require-keys "wd-256-gz,wd-64-gz,source-gz,binary-gz,wikidata-raw,zbmath-gz" \
  --corpus-chunks "wd-256:1024,wd-64:1024,binary:256,source:64" \
  --alloc-modes "calloc_4k,madv_hugepage,map_hugetlb" \
  --allow-skip-hugetlb

# 4. Run Phase 1 Initial Screen (ONE combined 1800s wall-clock cap, pins corpus_manifest.json BEFORE timing,
#    verifies 545/545 adversarial + manifest SHA-256, runs Track B then Track A separately with perf stat,
#    seals SHA256SUMS only on structurally complete output):
OUT_DIR="/path/to/results/i9-screen-$(date -u +%Y%m%dT%H%M%SZ)" \
CORPORA_DIR="${CORPORA_DIR}" \
BIN="$(pwd)/target-cand/release/upigz_qual" \
CORPUS_CHUNKS="wd-256:1024,wd-64:1024,binary:256,source:64" \
THREADS="1,4,10,20" \
ROUNDS="12" \
ALLOC_MODES="calloc_4k,madv_hugepage,map_hugetlb" \
ALLOW_SKIP_HUGETLB="1" \
USE_PERF="1" \
MAX_SECONDS="1800" \
  bash research/qualification/run_screen.sh

# 5. Verify immutable result bundle digests before reporting
(cd "${OUT_DIR}" && sha256sum -c SHA256SUMS)

# 6. (Only AFTER Phase 1 screen passes & Coordinator registers Phase 2 recipe
#    in bench/workstation-queue.txt with a ready/<recipe> tag):
#    Full adoption grid: THREADS="1,2,4,8,10,16,20", CORPUS_CHUNKS="wd-race:1024,zbmath:1024,binary:256,source:64"
#    just workstation-queue
#    just submit <recipe>
```

---

## 8. Integration Candidate & Qualification Branch Readiness

- **Qualification branch:** `research/i9-qualification-ready` (built from `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683`, importing candidate from `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`).
- **All 5 `FINAL-REVIEW.md` §7 follow-ups implemented:**
  1. Optional `isal = []` feature applied to root `Cargo.toml`, `build.rs`, `src/main.rs` (default build has zero `libisal` linkage; `--features isal` builds cleanly).
  2. Zero compiler warnings across `research/integration_candidate/` (`cargo build --release` and `cargo test --release`), keeping `#![forbid(unsafe_code)]` on `src/lib.rs` (100% safe decoder library).
  3. Bounded compressed-input streaming reader (`src/stream_io.rs::decode_stream_reader`) wired into `cmd_zcat` (replaces `std::fs::read`), verified with tiny 256 KiB window tests and isolated `wait4` peak RSS on `wd-256.json.gz`.
  4. `bench_repro.py --out-dir <DIR>` added; `--smoke` defaults to a `tempfile.TemporaryDirectory()` leaving `git status` clean.
  5. Strict `preflight.py` (fails on unpatched `isal`, missing tools/corpora, invalid `alloc_modes`, unprovisioned `map_hugetlb` without `--allow-skip-hugetlb`, and post-pin manifest drift), pre-timing `corpus_manifest.json` digest pinning, functional `upigz_qual` binary (`verify` / `bench-stream` / `bench-fresh` with zero-copy `decode_fresh_into_padded_*` writing directly into `calloc_4k` / `madv_hugepage` / `map_hugetlb` and B5-documented `sys.rs`), single combined `MAX_SECONDS=1800` budget + corpus-specific `CORPUS_CHUNKS` in `run_screen.sh`, strict `analyze_qual.py`, and 15/15 unit/refusal tests in `test_qual.py`.
- **Cloud VM dry-run receipt:** [`research/qualification/DRY-RUN-RECEIPT.md`](qualification/DRY-RUN-RECEIPT.md) *(cloud VM functional dry run — NOT acceptance evidence)*.
- **Rewind default:** `R192K` (`196,608 B` exact; `R160K` exposed as secondary L2 check for i9's `256 KiB` L2).
- **Queue / Tag / Dispatch status:** **NOT queued in `bench/workstation-queue.txt`, NOT tagged `ready/*`, NOT dispatched to i9.**
