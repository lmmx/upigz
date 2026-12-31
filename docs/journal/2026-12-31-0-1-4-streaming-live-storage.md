# Streaming Live-Storage Lifetimes, Striped Head Replay, and Fallible Internals (`0.1.3 -> 0.1.4` Candidate)

**31 December 2026 · Executable live-storage resource model, storage-effects verification, candidate iterations, and VM receipts (indicative only; physical adoption is decided on i9-10900K).**

## 1. Motivation and Exact Provenance

Physical i9-10900K measurements of `upigz 0.1.3` (`5da1c63d41af36b8a8ddac9334f08cb102606c7e`, `src` tree `169468c61779adca5362638c9765b69400287262`) showed that while `0.1.3` broke the fresh-output ceiling (`Decoder::decode`), streaming (`Decoder::decode_to` and CLI) peak RSS scaled sharply with thread count:

| Workload (i9-10900K) | `1T` | `4T` | `10T` | `20T` |
|---|---:|---:|---:|---:|
| `wd-256:stream` (`0.1.3` RSS) | `40.3 MiB` | `80.0 MiB` | `69.4 MiB` | `99.7 MiB` |
| `silesia:stream` (`0.1.3` RSS) | `67.2 MiB` | `121.6 MiB` | `107.3 MiB` | `131.2 MiB` |
| `wd-256:stream` (`0.1.3` throughput) | `1.54 GB/s` | `3.71 GB/s` | `8.40 GB/s` | `7.77 GB/s` |

By contrast, `mibz2` uses `36.1 MiB` at `10T` and `40.5 MiB` at `20T` on its Wikidata streaming benchmark. Two anomalies in `upigz 0.1.3` stood out immediately:

1. **Non-monotonic `4T > 10T` RSS (`80.0 > 69.4 MiB` on `wd-256`, `121.6 > 107.3 MiB` on `silesia`):** `SMALL_CHUNKS_FROM = 10` (`src/lib.rs`) uses `1 MiB` compressed chunks at `t < 10` (`6` full-chunk `out` buffers at `4T` ≈ `40 MiB` on `wd-256`) versus `256 KiB` chunks at `t >= 10` (`12` buffers ≈ `20 MiB` at `10T`, `22` buffers ≈ `37 MiB` at `20T`).
2. **Throughput rollover at `20T` (`8.40 -> 7.77 GB/s` on `wd-256`):** At `20T`, `22` concurrent `Slot + out` working sets total `~56 MiB` (`2.82x` of the i9-10900K's `20 MiB` shared L3), causing L3 thrashing during Pass-2 replay and serial writing.

### Provenance

- **Baseline (`0.1.3`):** commit `5da1c63d41af36b8a8ddac9334f08cb102606c7e`, `src` tree `169468c61779adca5362638c9765b69400287262`, `Cargo.toml` `644fb3f04f599c08c60154bfcd40db5c0c607414`, `Cargo.lock` `26e5ecdca2ca2263a951251365c71fde29bd5175`.
- **Frozen model and pre-implementation forecasts:** commit `887dff3` (`research/resource_model/evidence/stream_forecasts_frozen.json`, zero `src/` edits).
- **Candidate (`S3_striped_head_tight`):** commit `af1447fb8052a9224d08301e65ca40ab007e7ae7`, `src` tree `26456ba6fe08eb96128966945f3753ec943d0d05`, `Cargo.toml` and `Cargo.lock` byte-for-byte identical to `0.1.3` (zero new dependencies, `#![forbid(unsafe_code)]`, default system allocator, MSRV `1.80`, version unchanged at `0.1.3`).

## 2. Reconciled Peak RSS Anatomy (`0.1.3`)

Extending the executable model (`research/resource_model/src/stream_model.rs`, `scripts/bench_stream.py`, `scripts/price_stream.py`) across 22 deterministic workloads × `{1, 2, 4, 10, 20}` threads (110 cold-subprocess `target/launch` + `probe-stream` cells) reconciled `VmHWM` to **3.95% median APE** (`5.69%` on `t >= 2`).

Separating fixed, per-worker, and workload-dependent storage on `wd_like_128m` at `t = 20` (`80.9 MiB` observed `VmHWM`):

| Class | Component | `0.1.3` Live Count | Resident Size | Share of Decoder Overhead |
|---|---|---:|---:|---:|
| Fixed | `Input::padded` (`C + 16 B`) + runtime | `1` | `15.60 + 1.65 MiB` | — (fixed floor) |
| Workload-dependent (`outs`) | Full-chunk `Vec<u8>` output buffers | `cap = 22` | `45.1 MiB` | **71.0%** |
| Workload-dependent (`toks`) | Split-lane `TokenStream` (`lits` + `cmds`) | `cap = 22` | `11.5 MiB` | **18.1%** |
| Per-slot (`Slot`) | `RingLinear` (`192 KiB` `u16` linear-rewind) | `cap = 22` | `4.13 MiB` | 6.5% |
| Per-slot (`Slot`) | `phi` window summary (`64 KiB` `[u16; 32768]`) | `cap = 22` | `1.38 MiB` | 2.2% |
| Per-slot (`Carry`) | Concrete `window` (`32 KiB` `[u8; 32768]`) | `cap + 1 = 23` | `0.72 MiB` | 1.1% |
| Per-slot (`Slot`) | `TokenDecoder` Huffman tables (`10.7 KiB`) | `cap = 22` | `0.23 MiB` | 0.4% |
| Runtime / OS | Thread stacks (`20 × 2052 KiB` virtual) + glibc arenas | `20` | `~1–2 MiB` resident | ~1.5% |

Key empirical findings from `0.1.3` receipts (`vm_baseline_stream_0_1_3.json`, `strace_stream_v013.json`):

- **`MALLOC_ARENA_MAX=1` control:** Restricting glibc arenas moved `VmHWM` by only `0.5–2.4 MiB`, proving >95% of peak RSS is actual touched pages of `upigz` live buffers, not allocator fragmentation.
- **Post-decode retention:** `post_dec_rss == VmHWM` across all 110 cells because `Decoder::scratch` retains every pooled `Slot` and `out` buffer for reuse across subsequent `decode_to` calls.
- **Virtual address space & OOM fragility:** At `20T`, `0.1.3` performed `40` thread clones (`20` finder + `20` pipeline) with `2 MiB` default Linux stacks (`~40 MiB` virtual) and infallible `vec!`/`Box`/`resize` calls. On the 44-case `RLIMIT_AS` OOM matrix, `0.1.3` suffered **27/44 `SIGABRT`s** (aborting inside `RingLinear`, `phi`, `window`, `TokenStream`, and `out.resize`).
- **Multi-member single-chunk waste:** In `concat_16x_wd64m` and `mm_8x_wd32m`, `alone()` ran two-pass `Slot` + `TokenStream` + `out` decoding instead of one-pass direct streaming.

## 3. Storage-Effects Algebra and Pre-Implementation Forecasts

Six new static witnesses were added to `research/resource_model/src/storage_effects.rs` (**14/14 PASS**):

- **Witness 9 (`witness_ring_reload_from_phi_goon`):** Reloading `RingLinear::buf[..WINDOW]` from `phi` on `GoOn` FP continuation is bit-identical to retaining `RingLinear` inside `Slot`, allowing `Pass1Scratch = (TokenDecoder, RingLinear)` to be worker-local (`<= threads` instances, never pinned to idle queued `commits`/`replays`).
- **Witness 10 (`witness_phi_released_at_commit`):** `phi` is dead strictly after `Carry::try_pass` inside `State::commit()`, decoupling `phi` lifetime from `Replay` queues.
- **Witness 11 (`witness_decoupled_out_cap_deadlock_free`):** Exhaustive state-space verification that decoupling `out_cap < tok_cap` with window bound `r.seq <= written + out_cap` is unconditionally deadlock-free for all `tok_cap >= 1, out_cap >= 1`.
- **Witness 12 (`witness_out_fallible_replace_and_trim`):** Dropping an undersized `out` buffer before fallibly allocating a replacement (`try_alloc_zeroed`) avoids 2x simultaneous peak spikes and preserves `replay()` write-before-read non-observability.
- **Witness 13 (`witness_striped_head_replay_exact`):** Replaying `seq == written` directly on the calling thread through a single reusable `161 KiB` L2-resident linear-rewind buffer (`replay_to_sink`) produces bit-identical output and CRC-32 to `replay()`, enters the AVX2 fast loop from byte 0 whenever `hist_len == WINDOW`, and rejects any `BOT` (`dist > emitted + hist_len`) within the first `< 32 KiB` before the first `128 KiB` stripe flush touches `sink`.
- **Witness 14 (`witness_chunk0_direct_stream_handoff`):** Verified semantically legal, but **not implemented** — calling-thread `HeadReplay` already captures Chunk 0's `out`-buffer savings with far simpler FP-recovery state.

### Frozen Pre-Implementation i9-10900K Projections (`887dff3`)

| Strategy | `wd-256` `4T` RSS / GB/s | `wd-256` `10T` RSS / GB/s | `wd-256` `20T` RSS / GB/s | `silesia` `10T / 20T` RSS | Decision |
|---|---|---|---|---|---|
| `S0_v013_baseline` | `80.0 MiB` / `3.71` | `69.4 MiB` / `8.40` | `99.7 MiB` / `7.77` | `107.3 / 131.2 MiB` | Baseline |
| `S2_decoupled_out_cap` | `78.3 MiB` / `3.76` | `60.8 MiB` / `9.23` | `76.3 MiB` / `9.73` | `100.4 / 116.8 MiB` | Superseded by `S3` |
| **`S3_striped_head_tight`** | **`62.3 MiB` / `4.29`** | **`56.5 MiB` / `9.29`** | **`69.7 MiB` / `10.36`** | **`93.7 / 109.2 MiB`** | **Implemented candidate** |
| `S4_adaptive_chunk_256k_4t` | `47.1 MiB` / `4.27` | `56.5 MiB` / `9.29` | `69.7 MiB` / `10.36` | `93.7 / 109.2 MiB` | **Rejected** (`4T` regressions) |
| `S5_chunk_128k_hi_t` | `47.1 MiB` / `4.27` | `56.5 MiB` / `9.29` | `59.4 MiB` / `10.27` | `93.7 / 96.1 MiB` | **Rejected** (`20T` regressions) |
| `S6_neg_serial_replay` | `49.2 MiB` / `2.80` | `49.0 MiB` / `2.80` | `57.7 MiB` / `2.80` | `80.8 / 91.5 MiB` | **Rejected a priori** (serial cap) |

## 4. Candidate Iterations and Rejected Designs (Matched VM Receipts)

All VM A/B benchmarks ran on the 4-vCPU KVM Xeon host (`target/launch` cold subprocesses, mirrored pairs, exact CRC-32 parity preflight on every cell).

### Iteration 1: `cand_s1` (`S2_decoupled_out_cap` + fallible internals + 1-pass `alone()`)
- **Receipts:** `ab_stream_cand_s1.json`, `ab_fresh_cand_s1.json`.
- **Forecast match:** **3.18% RSS median APE (55/56 direction)** vs frozen `S2`.
- **Outcome:** Cut `wd_like_256m @ 20T` RSS by `-30.9%` (`96.8 -> 66.9 MiB`) and improved the OOM matrix from `17/44 -> 40/44`, but exposed two defects fixed in Iteration 2: (a) inline `try_reserve` inside `TokenDecoder::body` increased stack spills (`238 -> 277`), causing `+6.8%` slowdown on `fresh` `high_ratio_128m @ 4T`; (b) LIFO `outs.pop()` + `+12.5%` growth + rigid `out_trim_limit` caused extra page-fault churn on heterogeneous `silesia_like_128m @ 4T` (`1.07x` faults, `+7.7%` wall time) and `high_ratio_128m`.

### Iteration 2: `cand_s2` -> `cand_s2b` -> Final (`S3_striped_head_tight` + zero-abort OOM hardening)
- **Receipts:** `ab_stream_cand_s2.json`, `ab_stream_cand_s2b.json`, `ab_stream_final.json`, `ab_fresh_final.json`, `ab_cli_layout_d.json`, `ab_cli_layout_j.json`, `cachegrind_stream_{cand_s2,cand_s2b,final}.json`, `strace_stream_final.json`.
- **Key refinements discovered during iteration:**
  1. **Calling-thread `HeadReplay` (`replay_to_sink`):** Replays `seq == written` in a single `161 KiB` L2-hot linear-rewind buffer (`0` full-chunk `out` buffer); workers replay `seq in (written, written + out_cap]` into a fixed fallible ring `Vec<Option<Ready>>` of length `out_cap + 1` (`out_cap = ceil(threads/4) + 1`: `2` at 4T, `4` at 10T, `6` at 20T).
  2. **Best-fit `take_out` + relative outlier trimming + `+25%` demand-zero growth:** Eliminated the `silesia_like_128m` page-fault regression (`1.07x -> 0.87x` faults) and turned `high_ratio_128m` into a `+23–38%` speedup with `-21% to -51%` RSS.
  3. **Outer `'stripe` loop in `TokenDecoder::body` (`cand_s2 -> cand_s2b`):** Moving `buf.copy_within` and `reserve_stripe` outside the inner `'fast` loop cut stack spills from `286 -> 253` and restored deterministic Cachegrind wins on BOTH streaming and `fresh` (`multi_chunk_16m fresh`: `Ir = 0.996x`, `Dw = 0.974x`, `Bcm = 0.988x`).
  4. **Lock-free fallible `find_chunks` (`AtomicU64`), `256 KiB` `WORKER_STACK`, calling-thread participation in `on_threads`, pre-reserved state queues, and spawn-locked worker startup:** Cut 20T virtual stacks from `40 MiB -> 5 MiB`, cut `wd_like_128m @ 20T` `strace` heap `mmap` volume by `-43.6%` (`74.0 -> 41.7 MiB`), and eliminated all `upigz`-buffer OOM aborts.
- **Forecast match (`ab_stream_final.json`):** **3.51% RSS median APE, 56/56 direction match** against frozen `S3_striped_head_tight` (`2.89%` on `cand_s2b`).

### Iteration 3 (Rejected): `cand_s3` (`S4_adaptive_chunk_256k_4t`) and `cand_s4` (`S5_chunk_128k_hi_t`)
- **`S4` (`256 KiB` chunks at `t >= 4` for `decode_to`, receipt `ab_stream_cand_s3.json`):** **REJECTED.** Although it lowered `wd_like_128m @ 4T` RSS by `-64.3%`, quadrupling chunk count at `4T` caused severe wall-time regressions accurately predicted by the frozen model: `silesia_like_128m @ 4T` `1.448x` (pred `1.495x`), `low_ratio_32m @ 4T` `1.513x` (pred `1.664x`), `short_match_32m @ 4T` `1.341x`, `stored_mixed_16m @ 4T` `2.048x` (pred `1.985x`), and `stored_32m @ 4T` `3.122x` (pred `2.537x`).
- **`S5` (`128 KiB` chunks at `t >= 16` for `decode_to`, receipt `ab_stream_cand_s4.json`):** **REJECTED.** Although it lowered `wd_like_256m @ 20T` RSS by `-47.9%` (`96.5 -> 50.3 MiB`), `128 KiB` chunks slowed `wd_like_256m @ 20T` (`1.134x`, pred `1.059x`), `silesia_like_128m @ 20T` (`1.452x`, pred `1.377x`), `low_ratio_32m @ 20T` (`1.402x`, pred `1.315x`), `short_match_32m @ 20T` (`1.331x`), and `stored_32m @ 20T` (`1.789x`, pred `1.477x`).

## 5. Final Winning Candidate (`S3_striped_head_tight`) VM Receipts

### End-to-End CLI A/B: Ordinary Layout `D` (`x86-64-v3`) & Diagnostic Layout `J` (JCC-aligned)
Zero `SLOWER` cells across all **40** cells (`20` Layout `D` + `20` Layout `J`; receipts `ab_cli_layout_d.json`, `ab_cli_layout_j.json`):

| Workload | `t` | Layout `D` `time_ratio` `[95% CI]` | Layout `J` `time_ratio` `[95% CI]` | Peak RSS (`0.1.3 -> cand`) | `dRSS` |
|---|---:|---|---|---:|---:|
| `wd_like_256m` | `1` | `0.950x [0.910, 0.992]` | `0.975x [0.913, 1.042]` | `32.4 -> 32.4 MiB` | `0.0%` |
| `wd_like_256m` | `4` | `0.986x [0.960, 1.013]` | `0.939x [0.875, 1.008]` | `85.4 -> 60.1 MiB` | **-29.6%** |
| `wd_like_256m` | `10` | `1.013x [0.983, 1.044]` | `0.984x [0.893, 1.085]` | `67.0 -> 49.0 MiB` | **-26.8%** |
| `wd_like_256m` | `20` | `0.958x [0.886, 1.036]` | `0.977x [0.919, 1.040]` | `95.9 -> 60.5 MiB` | **-37.0%** |
| `silesia_like_128m` | `4` | `1.005x [0.861, 1.172]` | `1.019x [0.972, 1.067]` | `112.3 -> 92.4 MiB` | **-17.7%** |
| `silesia_like_128m` | `10` | `1.068x [0.985, 1.159]` | `0.998x [0.912, 1.092]` | `97.7 -> 83.1 MiB` | **-15.0%** |
| `silesia_like_128m` | `20` | `1.010x [0.919, 1.110]` | `1.025x [0.985, 1.067]` | `117.6 -> 98.0 MiB` | **-16.6%** |
| `high_ratio_128m` | `4` | **`0.763x [0.721, 0.807]`** | **`0.808x [0.714, 0.913]`** | `142.7 -> 68.9 MiB` | **-51.7%** |
| `high_ratio_128m` | `20` | **`0.798x [0.744, 0.856]`** | `0.861x [0.728, 1.018]` | `144.2 -> 113.5 MiB` | **-21.3%** |
| `concat_16x_wd64m` | `4/10/20` | **`0.705x–0.723x`** | **`0.680x–0.702x`** | `23.4–27.7 -> 14.6–16.9 MiB` | **-37–39%** |
| `stored_32m` | `1` | **`0.982x [0.975, 0.988]`** | `1.009x [0.892, 1.141]` | `33.3 -> 33.3 MiB` | `-0.1%` |
| `stored_32m` | `4/10/20` | `0.991x–1.036x` | `0.956x–1.022x` | `43.2–50.8 -> 40.6–45.9 MiB` | **-6–10%** |

On the separate `probe-stream` harness in ordinary Layout `D` (`ab_stream_final.json` 56 cells, `ab_fresh_final.json` 42 cells), 5/56 streaming cells (`wd_like_256m 10T` `1.036x`, `silesia_like_128m 4T/20T` `1.070x`/`1.045x`, `silesia_like_64m 1T` `1.034x`, `stored_32m 10T` `1.048x`) and 5/42 fresh cells (`silesia_like_128m 2T` `1.056x`, `silesia_like_64m 2T/4T` `1.071x`/`1.098x`, `short_match_32m 2T/4T` `1.132x`/`1.112x`) crossed `1.00` on the 4-vCPU VM; deterministic Cachegrind and diagnostic Layout `J` CLI (`0/20 SLOWER`, `silesia_like_128m 10T` `0.998x`) isolate this to Layout `D` branch-alignment and 4-vCPU scheduling noise, which physical i9 qualification (`cli` + `cli-jcc` + `fresh`) will decide authoritatively. On `strace`, cumulative `heap_mmap_mib` dropped `-43.6%` on `wd_like_128m @ 20T` (`74.0 -> 41.7 MiB`) and `-45.5%` on `concat_16x_wd64m @ 10T` (`22.0 -> 12.0 MiB`), while heterogeneous `silesia_like_64m` showed `+23.7%` (`10T`) / `+12.7%` (`20T`) higher cumulative drop-before-replace `mmap` churn even as peak resident RSS fell `-17.0%` / `-19.4%`.

### Deterministic Cachegrind (`cachegrind_stream_v013.json` -> `cachegrind_stream_final.json`)
- `multi_chunk_16m stream 10T`: `Ir = 0.915x` (**-8.5%**), `Dw = 0.703x` (**-29.7%**), **`LLd = 0.473x` (-52.7% LL misses)**, `Bcm = 0.987x`.
- `dynamic_only_16m stream 4T`: `Ir = 0.978x`, `Dw = 0.858x`, `LLd = 0.896x`.
- `single_chunk_4m stream 4T`: `Ir = 0.495x`, `Dw = 0.241x`, `LLd = 0.136x` (**-86.5% LL misses**).
- `multi_chunk_16m fresh 4T`: `Ir = 0.996x`, `Dr = 0.996x`, `Dw = 0.974x`, `Bcm = 0.988x`.
- `short_match_32m fresh 2T` control: `Ir = 1.0028x`, `Dw = 0.9679x`, `D1mr = 0.9982x`, `DLmr = 1.0044x` (confirming that Layout `D` `short_match_32m` variance is JCC branch-alignment sensitivity, covered by Layout `J` on i9).

### Correctness, OOM Hardening, and Static Checks
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`: **PASS**.
- `cargo test --locked`: **25/25** unit tests (including 5 new streaming live-storage / `replay_to_sink` / `reload_from_phi` / ring wrap-around / `alone()` `FAULT-1` / `take_out` tests), **7/7** CLI tests, **22/22** parity tests, **2/2** doc tests: **PASS**.
- Checked parity fuzzing (`UPIGZ_CASES=2000 UPIGZ_SEED=42 cargo test --locked --profile checked --test parity random_input`): **2000/2000 PASS**.
- 44-case `RLIMIT_AS` OOM matrix: improved from **17/44 clean (27 `SIGABRT`s in `0.1.3`)** to **43/44 clean (0 `upigz`-buffer aborts)**, completing `wd_like_128m` at `10T` inside a `50 MiB` virtual limit. The single remaining abort (`wd_like_128m lim=150MiB t=20`, `41 bytes`) was traced via `strace` to Rust `libstd` thread-startup metadata after glibc's per-thread `64 MiB` `PROT_NONE` arena reservation (`mmap(67108864)`) exhausted the artificial `150 MiB` virtual cap.

## 6. Next Step: Physical i9-10900K Qualification

VM results are indicative only (4 vCPUs, 38.5 MiB L3) and cannot validate the 10-core / 20-thread i9-10900K `20 MiB` L3 scaling curve or `0.1.3 -> 0.1.4` throughput/RSS adoption gates. A prospective physical i9 qualification harness (`bench/qual_0_1_4/`, `.just/qual_0_1_4.just`, `docs/journal/2026-12-31-i9-qual-0.1.4/{registration.md,review.md}`, `bench/i9-qual-0.1.4.frozen`) has been prepared against exact `0.1.3` (`5da1c63`) under `PERFORMANCE-POLICY.md` §2.
