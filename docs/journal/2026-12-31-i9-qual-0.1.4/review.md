# Independent Adversarial Review: upigz 0.1.4 Streaming Live-Storage Candidate & Prospective i9 Qualification

**31 December 2026 · Independent read-only review (RULES B1, C1–C6; PERFORMANCE-POLICY.md §2).**

## Verdict: **PROCEED**

Audited branch `research/0-1-4-stream-memory`, candidate commit `d5e9c8049f107b3b2ccf9a67a9050b237533fb86` (`src` tree `99cc5e65b838c353e735c50e491710aa8a1cd7d6`) against exact published `upigz-0.1.3.crate` (`171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, `.cargo_vcs_info.json` `5da1c63d41af36b8a8ddac9334f08cb102606c7e`, `src` tree `169468c61779adca5362638c9765b69400287262`).

## 1. Candidate Code & Dependency Audit

- **Safety, version, MSRV, and dependency scope (`Cargo.toml`, `Cargo.lock`, `src/`):**
  - `Cargo.toml` (`644fb3f04f599c08c60154bfcd40db5c0c607414`) and `Cargo.lock` (`26e5ecdca2ca2263a951251365c71fde29bd5175`) are **byte-for-byte identical** to `0.1.3` (`5da1c63`): version unchanged at `0.1.3`, zero new dependencies, `[lints.rust] unsafe_code = "forbid"` preserved crate-wide (zero `unsafe` in `src/`), default system allocator unchanged.
  - All APIs used in modified `src/` files are MSRV `1.80` compatible (`io::ErrorKind::OutOfMemory` 1.54, `try_reserve`/`try_reserve_exact` 1.57, `spawn_scoped` 1.63, `Option::is_some_and` 1.70, `div_ceil` 1.73, `io::Error::other` 1.74, `AtomicU64` 1.34 on all CI portability targets including `i686`).
- **Striped head replay (`src/decode/replay.rs:replay_to_sink`):**
  - Phase 1 (`o - base < WINDOW`) maintains `emitted == 0` until the first `128 KiB` flush (`base = 0`), enforcing exact `BOT` (`dist > o - base`) strictly before any bytes of a `BOT`-corrupt chunk can be flushed to `sink`.
  - Phase 2 fast loop bounds wide-store overshoot (`fast_end + 8 + 288 < REPLAY_BUF_LEN = WINDOW + 128 KiB + 1024`) and prevents `out_len - emitted` underflow; exact tail loop and empty-chunk handling preserve byte-exact parity with `replay()`.
- **Split-lifetime pools, ring, scheduler, and `large -> small` trimming (`src/decode/stream.rs`, `src/decode/fresh.rs`, `src/lib.rs`):**
  - Worker-local `Pass1Scratch` with `RingLinear::reload_from_phi` on `GoOn`, commit-time `phi` release inside `State::commit()`, `tok_cap = (threads + 1).min(cap).max(1)` with explicit `st.commits.len() < tok_cap` guard, and decoupled `out_cap = ceil(threads/4) + 1` match static storage-effects Witnesses 9–13.
  - Deadlock freedom verified down to `cap = 1, threads = 1`: `commits.front()` never depends on later chunks at `st.next`, `st.replays` stays ordered with `r.seq >= st.written`, `seq == st.written` stays at index 0 for calling-thread `HeadReplay`, and `take()` wakes the caller via `cv.notify_all()` whenever `drain()` commits (`st.seq > seq_before`).
  - Fixed `ready` ring (`ring_cap = out_cap + 1`) is collision-free: workers only take `r.seq` in `(written, written + out_cap]` and `written` cannot overtake any live worker replay, so simultaneously live worker `seq`s span at most `ring_cap - 1`.
  - `Scratch::clear_mt()` cleanly releases multi-thread pools on `1T` direct (`src/lib.rs`) and single-chunk (`!used_pipeline && res.is_ok()`) paths without disturbing `SEVERAL_MEMBERS` retries; end-of-call `used_*` and `2x` max-used trimming sheds oversized pools on `large -> small` reuse while preserving warm `large -> large` reuse (`reused_decoder_large_to_small_trims_retained_pools` verified).
  - Pre-reserved pool Vecs in both `stream.rs` and `fresh.rs`, fallible `try_reserve_exact(PAD)` in `Input::open`/`Input::read`, `Alarm` unwind safety, `shared.lock()` spawn gating (`NO_THREAD` on `started == 0`), best-fit `take_out`, and relative outlier trimming are sound.
- **Finder, Pass-1 outer stripe loop, and direct 1-pass `alone()`:**
  - Lock-free fallible `AtomicU64` `find_chunks` (`u64::MAX` sentinel disjoint from any valid bitpos) and calling-thread participation in `on_threads` with `256 KiB` `WORKER_STACK` are sound.
  - `TokenDecoder::body` outer `'stripe` reserves (`STRIPE_LITS_RESERVE = 66,048`, `STRIPE_CMDS_RESERVE = 22,528` via fallible native `2x` `Vec::try_reserve`) strictly exceed worst-case single-stripe literal (`65,217`) and command (`22,252`) emission.
  - `decode_direct_stretch_to` preserves member-local history (`member_base = WINDOW - init_h`) and `FAULT-1` isolation.

## 2. Journal, Performance Model & Evidence Audit

- Cross-checked `docs/journal/2026-12-31-0-1-4-streaming-live-storage.md` against all committed evidence JSONs (`stream_forecasts_frozen.json`, `stream_i9_forecast_cells.json`, `stream_allocation_ledger.json`, `stream_reuse_ab.json`, `ab_stream_{cand_s1,cand_s2,cand_s2b,cand_s3,cand_s4,final}.json`, `ab_fresh_final.json`, `ab_cli_layout_{d,j}.json`, `cachegrind_stream_{v013,final}.json`, `strace_stream_{v013,final}.json`, `storage_effects.json`).
- `research/resource_model/readout.toml` (`streaming-storage` frozen study at `3dc18b30f9765b81c21bc5e35a2eedbc85f291af`, all 14 witness descriptions matching `storage_effects.json`), `docs/scripts/performance_model.py` (`rss_ratio`), `docs/site/assets/javascripts/perf-model.js`, and `docs/scripts/test_performance_model.py` (`18/18` PASS) all validate cleanly.
- Frozen pre-implementation forecasts, allocation/lifetime ledger, reused-`Decoder` receipts (`-52.4%` to `-95.3%` retained overhead), rejected strategies (`S4`, `S5`, `S6`, and `1.25x` `TokenStream`), Cachegrind reductions (`-52.7%` LL misses on `multi_chunk_16m`), and OOM matrix (`0` `upigz`-buffer aborts, `43/44` clean, remaining abort traced to `libstd` `stack_overflow.rs:230`) all match receipts.

## 3. Prospective Physical i9 Qualification Harness Audit

- `bench/qual_0_1_4/pin.json`, `protocol.py`, and `run.py` pin exact published `upigz-0.1.3.crate` (`171ca4d4...`, `.cargo_vcs_info.json` `5da1c63d...`) and candidate `d5e9c804...` (`src` `99cc5e65...`).
- `build.sh` builds symmetric Layout `D` (`x86-64-v3`) and diagnostic Layout `J` (`+ -x86-align-branch-boundary=32 -x86-align-branch=jcc+fused+jmp`) binaries exported cleanly outside the checkout tree.
- `proc_metrics.c` + `driver.rs` measure `CLOCK_PROCESS_CPUTIME_ID` and `getrusage(RUSAGE_SELF)` `ru_minflt` strictly over `[decode_start, decode_end]` for `stream` and `fresh`, correcting the prior lifetime-CPU occupancy defect while separately recording `Input::open` load time/RSS, post-call retained `VmRSS` before `drop(decoder)`, and teardown time/RSS.
- `protocol.py` (8 steps, 34 cells, 68 exact checks, 17-field row schema matching `driver.rs`/`run.py` and `docs/scripts/performance_model.py:paired_cells()`, all 5 `T975` values verified to `< 2e-12`, paired RSS 95% Student-t CI `rss_ratio_ci`, `PRIMARY_RSS_UPPER = {4: 0.82, 10: 0.88, 20: 0.78}`, strict `primary_no_loss` and `secondary_bounded` across ordinary Layout `D` `stream`/`cli`/`fresh`, 8 A/A controls `[0.95, 1.05]`, 16-entry `MANIFEST`), `.just/qual_0_1_4.just`, and 10/10 passing unit tests (`test_qual_0_1_4.py`, wired into CI) comply with `RULES B1, B4, C1–C6` and `PERFORMANCE-POLICY.md` §2 & §4a.
- All prior `.frozen` manifests and `bench/qual_0_1_3/` are untouched; AI attribution scan is clean.

## 4. Blocking Issues & Advisory Resolutions

- **Blocking issues:** None.
- **All advisories from initial and final passes resolved:**
  1. Added explicit `st.commits.len() < tok_cap` guard and fallible pool pre-reserves to `stream.rs` and `fresh.rs`.
  2. Included `bench/qual_0_1_4/proc_metrics.c` in `bench/i9-qual-0.1.4.frozen`.
  3. Aligned 1-decimal rounding in the journal's reused-`Decoder` table (`-52.4%`, `-72.9%`) with unrounded JSON receipts.
  4. Verified untimed dry run (`68/68` byte-exact SHA-256 checks) and `sha256sum -c bench/i9-qual-0.1.4.frozen`.
