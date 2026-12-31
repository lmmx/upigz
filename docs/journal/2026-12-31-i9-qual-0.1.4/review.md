# Independent Adversarial Review: upigz 0.1.4 Streaming Live-Storage Candidate & Prospective i9 Qualification

**31 December 2026 · Independent read-only review (RULES B1, C1–C6; PERFORMANCE-POLICY.md §2).**

## Verdict: **PROCEED**

Audited branch `research/0-1-4-stream-memory`, candidate commit `af1447fb8052a9224d08301e65ca40ab007e7ae7` (`src` tree `26456ba6fe08eb96128966945f3753ec943d0d05`) against exact `0.1.3` baseline `5da1c63d41af36b8a8ddac9334f08cb102606c7e` (`src` tree `169468c61779adca5362638c9765b69400287262`).

## 1. Candidate Code & Dependency Audit

- **Safety, version, MSRV, and dependency scope (`Cargo.toml`, `Cargo.lock`, `src/`):**
  - `Cargo.toml` (`644fb3f04f599c08c60154bfcd40db5c0c607414`) and `Cargo.lock` (`26e5ecdca2ca2263a951251365c71fde29bd5175`) are **byte-for-byte identical** to `0.1.3` (`5da1c63`): version unchanged at `0.1.3`, zero new dependencies, `[lints.rust] unsafe_code = "forbid"` preserved crate-wide (zero `unsafe` in `src/`), default system allocator unchanged.
  - All APIs used in modified `src/` files are MSRV `1.80` compatible (`io::ErrorKind::OutOfMemory` 1.54, `try_reserve`/`try_reserve_exact` 1.57, `spawn_scoped` 1.63, `Option::is_some_and` 1.70, `div_ceil` 1.73, `io::Error::other` 1.74, `AtomicU64` 1.34 on all CI portability targets including `i686`).
- **Striped head replay (`src/decode/replay.rs:replay_to_sink`):**
  - Phase 1 (`o - base < WINDOW`) maintains `emitted == 0` until the first `128 KiB` flush (`base = 0`), enforcing exact `BOT` (`dist > o - base`) strictly before any bytes of a `BOT`-corrupt chunk can be flushed to `sink`.
  - Phase 2 fast loop bounds wide-store overshoot (`fast_end + 8 + 288 < REPLAY_BUF_LEN = WINDOW + 128 KiB + 1024`) and prevents `out_len - emitted` underflow; exact tail loop and empty-chunk handling preserve byte-exact parity with `replay()`.
- **Split-lifetime pools, ring, and scheduler (`src/decode/stream.rs`):**
  - Worker-local `Pass1Scratch` with `RingLinear::reload_from_phi` on `GoOn`, commit-time `phi` release inside `State::commit()`, and decoupled `out_cap = ceil(threads/4) + 1` match static storage-effects Witnesses 9–13.
  - Deadlock freedom verified down to `cap = 1, threads = 1`: `st.replays` stays ordered with `r.seq >= st.written`, `seq == st.written` stays at index 0 for calling-thread `HeadReplay`, and `take()` wakes the caller via `cv.notify_all()` whenever `drain()` commits (`st.seq > seq_before`).
  - Fixed `ready` ring (`ring_cap = out_cap + 1`) is collision-free: workers only take `r.seq` in `(written, written + out_cap]` and `written` cannot overtake any live worker replay, so simultaneously live worker `seq`s span at most `ring_cap - 1`.
  - `toks_in_flight` and `outs_in_flight` balance across every commit, discard, error, and OOM path; `Alarm` unwind safety, `shared.lock()` spawn gating (`NO_THREAD` on `started == 0`), best-fit `take_out`, and relative outlier trimming are sound.
- **Finder, Pass-1 outer stripe loop, direct 1-pass `alone()`, and `fresh.rs`:**
  - Lock-free fallible `AtomicU64` `find_chunks` (`u64::MAX` sentinel disjoint from any valid bitpos) and calling-thread participation in `on_threads` with `256 KiB` `WORKER_STACK` are sound.
  - `TokenDecoder::body` outer `'stripe` reserves (`STRIPE_LITS_RESERVE = 66,048`, `STRIPE_CMDS_RESERVE = 22,528`) strictly exceed worst-case single-stripe literal (`65,217`) and command (`22,252`) emission.
  - `decode_direct_stretch_to` preserves member-local history (`member_base = WINDOW - init_h`) and `FAULT-1` isolation.

## 2. Journal & Evidence Audit

- Cross-checked `docs/journal/2026-12-31-0-1-4-streaming-live-storage.md` against all 11 committed evidence JSONs (`stream_forecasts_frozen.json`, `ab_stream_{cand_s1,cand_s2,cand_s2b,cand_s3,cand_s4,final}.json`, `ab_fresh_final.json`, `ab_cli_layout_{d,j}.json`, `cachegrind_stream_{v013,final}.json`, `strace_stream_{v013,final}.json`).
- Frozen pre-implementation forecasts (`887dff3`), RSS reconciliation (`3.95%` / `5.69%`), strategy rejection receipts (`S4`, `S5`, `S6`), CLI Layout `D` & `J` receipts (`0/40 SLOWER`), Cachegrind reductions (`-52.7%` LL misses on `multi_chunk_16m`), and OOM matrix (`0` `upigz`-buffer aborts, `43/44` clean) all match receipts.

## 3. Prospective Physical i9 Qualification Harness Audit

- `bench/qual_0_1_4/pin.json` matches exact `0.1.3` baseline (`5da1c63`) and candidate (`af1447f`) tree hashes.
- `build.sh` builds symmetric Layout `D` (`x86-64-v3`) and diagnostic Layout `J` (`+ -x86-align-branch-boundary=32 -x86-align-branch=jcc+fused+jmp`) binaries exported cleanly via `git archive` outside the checkout tree.
- `protocol.py` (8 steps, 34 cells, 68 exact checks, all 5 `T975` critical values verified to `< 2e-12`, paired RSS 95% Student-t CI `rss_ratio_ci`, `PRIMARY_RSS_UPPER = {4: 0.82, 10: 0.88, 20: 0.78}`, strict `primary_no_loss` and `secondary_bounded` across ordinary Layout `D` `stream`/`cli`/`fresh`, 8 A/A controls `[0.95, 1.05]`, 16-entry `MANIFEST`), `run.py`, `.just/qual_0_1_4.just`, and 10/10 passing unit tests (`test_qual_0_1_4.py`, wired into CI) comply with `RULES B1, B4, C1–C6` and `PERFORMANCE-POLICY.md` §2 & §4a.
- All prior `.frozen` manifests, `bench/workstation-queue.txt`, and `bench/qual_0_1_3/` are untouched; AI attribution scan is clean.

## 4. Blocking Issues & Advisory Resolutions

- **Blocking issues:** None.
- **Advisories addressed prior to freezing `bench/i9-qual-0.1.4.frozen`:**
  1. Updated `bench/qual_0_1_4/driver.rs:1` header comment to reference `0.1.3` and the `0.1.4` candidate.
  2. Refined `docs/journal/2026-12-31-0-1-4-streaming-live-storage.md` §5 to separate `stored_32m` `1T` vs `4/10/20T` RSS, match 3-decimal Cachegrind rounding (`0.896x`, `0.136x`), and explicitly document VM `probe-stream` Layout `D` cells and `silesia_like_64m` cumulative `strace` `mmap` churn alongside peak RSS reductions.
  3. Recorded this `review.md` and froze `bench/i9-qual-0.1.4.frozen` with `sha256sum -c` verification.
- **Retained non-blocking notes:** Under normal memory, `commits` in `stream.rs` may exceed `tok_cap + 1` only if many speculative chunks after chunk 0 fail Pass 1 before chunk 0 completes; `fresh.rs` leaves its pool Vecs un-pre-reserved (bounded by `tok_cap`); `AtomicU64` in `finder.rs` targets 64-bit-atomic platforms covered by CI (`x86_64`, `aarch64`, `i686`, Windows).
