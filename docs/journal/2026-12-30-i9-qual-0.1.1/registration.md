# Registration: Physical i9 Qualification of upigz 0.1.1 Candidate (C1+C2+C3) vs Released 0.1.0

**30 December 2026 · Prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt, frozen before its data.

## 1. Question and Integration Decision

On the physical i9-10900K (`louis-3xs`), does the independently audited `C1+C2+C3` candidate (safe direct single-worker path, `keep-out-len` recycled output reuse, and shared parallel cleanups) deliver the expected single-worker speedup and memory reduction over exact released `upigz 0.1.0` across Wikidata (`wd-256`) and Silesia without meaningful higher-worker regressions or memory growth?

- **VALID: PASS** — Candidate qualifies under `PERFORMANCE-POLICY.md` §2; proceed to `0.1.1` release preparation (`Cargo.toml`/`Cargo.lock` bump, `CHANGELOG.md`, `bench/releases/0.1.1.toml`) and hand off to the release coordinator for publication and release-history scaling benchmarks.
- **VALID: FAIL** — Candidate is not released as `0.1.1`; record the full receipt and failure disposition without relaxing any gate (RULES C2).
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.1`.

## 2. Fixed Inputs, Arms, and Build Symmetry

- **Baseline (`base` = exact released `upigz 0.1.0`):** Downloaded from `https://static.crates.io/crates/upigz/upigz-0.1.0.crate`, verified against SHA-256 `92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e` and `.cargo_vcs_info.json` commit `51a749245555a530501068bec645f311b0f9a322`.
- **Candidate (`cand` = reviewed `C1+C2+C3` commit):** Exported cleanly via `git archive` outside the repository tree, with `src`, `Cargo.toml`, and `Cargo.lock` git object hashes verified against `bench/qual_0_1_1/pin.json`.
- **A/A control (`dup`):** Identical `base` binary at 10 requested workers, separately positioned in every round's SHA-256 order.
- **Identical build flags:** Both `base` and `cand` are compiled outside the repository tree with `rustc 1.99.1`, `RUSTFLAGS="-C target-cpu=x86-64-v3"`, `--release --locked`, fat LTO, `codegen-units=1`, linking the same `#![forbid(unsafe_code)]` API driver (`bench/qual_0_1_1/driver.rs`). A standalone C launcher (`bench/qual_0_1_1/launch.c`, `posix_spawn` + `wait4`) records wall time, CPU time, and child `ru_maxrss` without inheriting Python's RSS floor.
- **Machine and environment:** Physical `louis-3xs`, Intel Core i9-10900K (1 socket, 10 cores, 20 logical CPUs `0..19`, non-virtual, no CPU quota), running alone under the workstation lock, child environment restricted to `LC_ALL=C PATH=/usr/bin:/bin`, default system allocator, automatic chunking.

### Corpora

Both corpora are verified by compressed byte length and SHA-256 before and after timing (refusal if either is missing or mismatched; no silent substitution):

| Corpus | Policy class | Compressed bytes | Compressed SHA-256 | Decoded bytes | Decoded SHA-256 |
|---|---|---:|---|---:|---|
| `wd-256` | primary | 40,095,641 | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `silesia` | secondary | 68,238,516 | `61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5` | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |

## 3. Contracts and Worker Counts (Causal Relevance)

Three user contracts are measured separately and never mixed (CRC-32 and ISIZE verification always enabled):

1. **`stream` (bounded streaming API):** `Decoder::decode_to(&input, &mut stdout)` to `/dev/null`, timing only the decode call (`Input::open` and teardown outside the clock).
2. **`fresh` (fresh whole-output API):** `Decoder::decode(&input)` returning `Vec<u8>`, timing allocation, first touch, decoding, and validation (`Input::open` and `drop` outside the clock).
3. **`cli` (CLI end-to-end):** `upigz -p T FILE` to `/dev/null`, timed from process launch through exit.

Worker counts: **`1, 4, 10, 20`**.
- `1`: directly executes C2 (`src/decode/direct.rs`) across all three contracts (`decode_direct_to`, `decode_direct_vec`, and CLI `-p 1`).
- `4`: representative mid-parallelism exercising C1 (`keep-out-len`) and C3 (`header.rs`, recycled windows, lazy slots, `extra_fast`) at 1 MiB chunks (`cap = 6`).
- `10`: all 10 physical cores on the i9-10900K, crossing `SMALL_CHUNKS_FROM = 10` (256 KiB chunks, `cap = 12`, high chunk-buffer and window recycling rate).
- `20`: full SMT saturation (default `upigz` on the i9, 256 KiB chunks, `cap = 22`).

## 4. Exactness, Schedule, and Statistical Controls

- **Exactness gate before warmup:** Every `(file, contract, arm, threads)` cell (48 runs) decodes to a temporary file and must exit 0 with empty stderr, exact `decoded_bytes`, and exact `decoded_sha256`.
- **Schedule:** Six consecutive `(file, contract)` steps. Each step runs round 0 (unscored warmup) followed by mirrored pairs (forward SHA-256 order, then exact reverse order):
  - `stream`: **48 mirrored pairs**, batch size 4 (`12` batch means);
  - `fresh`: **24 mirrored pairs**, batch size 2 (`12` batch means);
  - `cli`: **32 mirrored pairs**, batch size 2 (`16` batch means).
- **Intervals:** For each `(file, contract, threads)` cell, form same-round ratios `cand_ns / base_ns` (`< 1.0` faster, `> 1.0` slower), take natural logs, average each mirrored pair, and compute a two-sided 95% Student-t interval using the **larger** of the pair-level half-width and the consecutive batch-mean half-width. Peak RSS ratio is `median(cand_rss_kib) / median(base_rss_kib)` (median and max MiB both reported).
- **Validity gate (rejects entire attempt if any fails):**
  - Machine, ready tag (`ready/bench-i9-qual-0-1-1` at exact `HEAD`, no `hold/`), clean tree, frozen manifest (`sha256sum -c bench/i9-qual-0.1.1.frozen`), and candidate source pin all pass.
  - All 48 exactness checks pass, and every timed run exits 0 with valid duration and exact decoded byte count.
  - Per-sample thermal/governor/throttle/quota gate holds across all samples (`temp < 90 °C`, unchanged throttle counters, stable governor, no CPU quota, all 20 CPU frequencies > 0).
  - All 6 `(file, contract)` A/A control intervals (`base_10 / dup_10`) lie wholly inside `[0.95, 1.05]` before rounding.

## 5. Pre-Registered Acceptance Gates (`PERFORMANCE-POLICY.md` §2)

All four gates must pass on a `VALID` attempt for `VALID: PASS`:

1. **`primary_1t_gain`:** On primary `wd-256` at `t = 1`, `stream` and `cli` are at least 20% faster beyond noise (`ratio_hi < 0.80`, i.e., `> 1.25x` speedup), and `fresh` is faster beyond noise (`ratio_hi < 1.0`).
2. **`primary_no_loss`:** On primary `wd-256`, no `(contract, threads)` cell across `t in {1, 4, 10, 20}` is slower beyond noise (`ratio_lo <= 1.0`), and no point estimate exceeds `1.03`.
3. **`secondary_bounded`:** On secondary `silesia`, all three contracts at `t = 1` are faster beyond noise (`ratio_hi < 1.0`), and at `t in {4, 10, 20}` no `(contract, threads)` point estimate exceeds `1.05` (the standing 5% secondary threshold).
4. **`memory_bound`:** Across all 24 `(file, contract, threads)` cells, `rss_ratio <= 1.10`, and at `t = 1` on both `wd-256` and `silesia`, `stream` and `cli` strictly reduce median peak RSS (`cand_rss_med < base_rss_med`).

## 6. Cost and Queue Coordination (§4a)

- **Estimated workstation time:** ~14 minutes total (build + 48 exactness checks ~1.5 min; `wd-256` ~4.5 min; `silesia` ~6.0 min; overhead ~2 min), well below the 30-minute §4a threshold (35-minute hard timeout).
- **Why cheaper evidence is insufficient:** VM measurements fail A/A (`aa_pass=false`), have only 4 virtual CPUs (cannot measure 10T/20T physical cores/SMT or `SMALL_CHUNKS_FROM = 10` transitions), and run on AVX-512 rather than the target i9-10900K. Cachegrind simulates instruction/cache counts but cannot measure real i9 memory bandwidth, page-fault overlap, or 20-thread contention.
- **Queue order:** Enters `bench/workstation-queue.txt` behind existing work (`bench-i9-compete-0-1-0`). Does not modify or rerun the 0.1.0 competitor comparison (`bench/i9-compete-0.1.0.frozen` stays byte-for-byte untouched).
- **Untimed dry run:** `just bench-i9-qual-0-1-1 1`.
