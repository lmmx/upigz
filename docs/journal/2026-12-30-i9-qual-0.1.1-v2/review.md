# Independent Review: Physical i9 Qualification v2 (`bench-i9-qual-0-1-1-v2`)

**30 December 2026 · Independent read-only review (RULES B1, B4, C1–C6; PROTOCOL.md §11).**

- **Reviewed candidate commit:** `e8d96ab4d57cd372c26aa8ead2d778843d00837d` (`src` tree `d0cf30bda67855fa0d2e28aa1fb26739bd8f39a7`, `Cargo.toml` `4893605e41c7b32fbb66a6a05fa33577fbd8c383`, `Cargo.lock` `350ab3a29bd8d9ee180e06b69114adc698cabde9`)
- **Verdict:** **PROCEED** (zero blocking bugs or rule violations).

## 1. Concurrency and Liveness Audit (`src/decode/stream.rs`)

- **Zero `unsafe` code; MSRV 1.80 compatible** (`saturating_add`/`sub`, `is_some_and`, `io::Error::other`).
- **`started == 0`:** Sets `st.fatal = Some(NO_THREAD)` before the writer loop; writer observes `fatal` on first lock, disarms `Alarm`, broadcasts `work_cv`, and returns `Err(NO_THREAD)`.
- **Panic / poison recovery (`Alarm`):** Declared outside worker and writer loops so any held `MutexGuard` drops before `Alarm::drop`. On unwind, recovers poisoned locks, sets `fatal`, drops the guard, and calls `work_cv.notify_all()` and `write_cv.notify_one()` unconditionally.
- **`st.sleeping` and `st.writer_waiting` invariants:** Mutated strictly under `shared` around `Condvar::wait`. `st.sleeping` is an upper bound on actually blocked workers, so waking `min(runnable, sleeping)` can never under-wake; `st.writer_waiting` is always `true` whenever the single writer thread is blocked.
- **No-lost-wakeup / deadlock freedom:** Every worker transition (`Work::Start`, `Work::GoOn`, `Work::Replay`) loops immediately back into `take()` on the same awake thread, where `drain(s)` runs, `fatal`/`finished(cap)` broadcast to all workers and waiting writer, and `GoOn`/`Replay`/`Start` wake `runnable_workers(n, cap).min(st.sleeping)` for remaining work. By conservation of `cap` slots and `cap` output buffers, all workers cannot sleep while `!fatal && !finished(cap)` unless chunk `st.written` is already in `ready` or in the writer, which either finishes (`work_cv.notify_all()`) or returns `job.out` and wakes `runnable_workers >= 1`.
- **`runnable_workers(n, cap)` arithmetic:** `replays` is strictly FIFO with consecutive `seq`, so `limit.saturating_sub(r.seq) <= cap` fits in `usize` even on 32-bit, and `replays + starts <= 2 * cap` cannot overflow.
- **New unit test (`targeted_condvar_wakeups_under_backpressure_and_errors`):** Uses a 60s watchdog covering slow-writer backpressure across `(2, 4)`, `(4, 6)`, `(10, 4)`, `(20, 6)`, `(20, 22)`, mid-backpressure writer `Err`, mid-stream corruption at 20T, and `Scratch` reuse afterwards.

## 2. Protocol and Registration Audit

- **v1 verdict preserved (RULES B4):** `docs/journal/2026-12-30-i9-qual-0.1.1/result.md` and `bench/i9-qual-0.1.1.frozen` are untouched; `VALID: FAIL (primary_no_loss)` stands permanently.
- **Zero relaxed gates (RULES C2):** Only `RECIPE`, the permutation seed (`qual-0.1.1-v2`), the frozen manifest path (`bench/i9-qual-0.1.1-v2.frozen`), and `pin.json` changed from v1; all corpora, contracts, thread counts, schedules, A/A bounds, and all 4 adoption gates are unchanged.
- **Competitor freeze untouched:** `sha256sum -c bench/i9-compete-0.1.0.frozen` passed 28/28 `OK`.

## 3. Non-Blocking Advisories Resolved

- Clarified in `docs/journal/2026-12-30-i9-qual-0.1.1-v2/registration.md` that the `6,404 -> 802` `futex` comparison is from a matched local `strace -c -f` run alongside `v1`'s `6,738 / 6,615` diagnostic.
- Removed a trailing blank line in `.just/qual.just`.
- Generated and verified `bench/i9-qual-0.1.1-v2.frozen` and completed the untimed 48-cell byte-exact dry run (`just bench-i9-qual-0-1-1-v2 1`) before tagging `ready/bench-i9-qual-0-1-1-v2`.
