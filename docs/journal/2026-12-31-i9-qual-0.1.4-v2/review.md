# Review: Independent Audit of upigz 0.1.4-v2 Candidate and Prospective i9 Qualification Handoff

**31 December 2026 · Independent pre-admission audit (RULES C1, C5, C6).**

## Verdict: **PROCEED**

Zero blocking defects were found across `src/` (`937a6dc23c1f0e81ddde131971c9c668a4b8b5fc`), `bench/qual_0_1_4_v2/`, `.just/qual_0_1_4_v2.just`, `Justfile`, `.github/workflows/test.yml`, and `docs/journal/2026-12-31-i9-qual-0.1.4-v2/registration.md`.

## Verified Hashes and Immutability

- **Candidate (`937a6dc23c1f0e81ddde131971c9c668a4b8b5fc`):**
  - `src`: `b30a7ee370b4290164d0c2a1cbefcb8a0d1f7dcd` (`#![forbid(unsafe_code)]`, zero `unsafe` in `src/`).
  - `Cargo.toml`: `644fb3f04f599c08c60154bfcd40db5c0c607414` (unchanged at `0.1.3`, MSRV `1.80`).
  - `Cargo.lock`: `26e5ecdca2ca2263a951251365c71fde29bd5175` (unchanged from `0.1.3`).
- **Baseline (`upigz-0.1.3.crate`):** SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6`, `.cargo_vcs_info.json` `5da1c63d41af36b8a8ddac9334f08cb102606c7e`, verified identically across `pin.json`, `protocol.py`, and `registration.md`.
- **Attempt 1 preservation:** `bench/qual_0_1_4/`, `bench/i9-qual-0.1.4.frozen`, `.just/qual_0_1_4.just`, and `docs/journal/2026-12-31-i9-qual-0.1.4/` are byte-for-byte untouched.

## 1. Code Correctness, Concurrency, and Memory Invariants (`d5e9c804..937a6dc2`)

- **Lock-free `spawn_scoped` startup (`src/decode/fresh.rs`, `src/decode/stream.rs`):** `Alarm(&shared, &cv)` is armed before spawning helpers/workers; mid-spawn panics set `st.fatal` and wake all peers before scope join; `started == 0` in `stream.rs` sets `NO_THREAD` cleanly and disarms `Alarm`, while `fresh.rs` completes on the calling thread with zero helpers.
- **`local_p1` checkout/return in `take()`:** Checked out under `shared.lock()` on `Work::GoOn`/`Work::Start` when `local_p1.is_none()` and returned on both `Work::Done` exit paths (`st.fatal.is_some()` and `st.finished()`), keeping total `Pass1Scratch` allocations strictly `<= threads` without reallocating `st.p1s`.
- **`H2` work-stealing `HeadReplay` (`src/decode/stream.rs`):**
  - *No duplicate replay:* both workers and caller pop from `st.replays` via `pop_front()` under `shared.lock()`.
  - *No ready-ring collision:* workers only pop `r.seq` in `[st.written, st.written + out_cap]` and `st.written` cannot advance past any live worker replay `r1`, so any two concurrently live worker replays differ by at most `out_cap = ring_cap - 1`, guaranteeing distinct slots modulo `ring_cap = out_cap + 1`.
  - *No deadlock:* whenever `st.seq > st.written`, `seq == st.written` is either at `st.replays.front()` (poppable by caller's `HeadReplay` even when `outs_in_flight == out_cap`, or by a worker when `outs_in_flight < out_cap`), in a worker `Work::Replay`, in `st.ready[slot]`, or in caller `HeadReplay`; `take()` notifies on `st.seq > seq_before` and every completion notifies all waiters.
- **Fallible OOM and retained-pool trimming:** `commits`/`replays` are pre-reserved to `tok_cap + 1`, `ready` to `ring_cap`, and `p1s`/`phis`/`toks`/`outs`/`windows` to their exact bounds before spawning; `used_out = st.kept.min(out_cap)` reflects `H2` while `alone()` / 1T `clear_mt()` and `max_*_keep` preserve `large -> small` trimming.

## 2. Prospective Qualification Handoff (`bench/qual_0_1_4_v2/`)

- `pin.json`, `protocol.py`, `run.py`, `.just/qual_0_1_4_v2.just`, `Justfile`, and `.github/workflows/test.yml` are consistently wired to `bench-i9-qual-0-1-4-v2`, `bench/i9-qual-0.1.4-v2.frozen`, and `ready/bench-i9-qual-0-1-4-v2`.
- All four `PERFORMANCE-POLICY.md` §2 acceptance gates (`primary_stream_memory_gain` `< 0.82 / < 0.88 / < 0.78`, `primary_no_loss`, `secondary_bounded`, `memory_bound`) remain strictly unchanged from Attempt 1 with zero relaxation (RULES C2).
- `python3 bench/qual_0_1_4_v2/test_qual_0_1_4_v2.py` passed `10/10`.
- All numbers cited in `registration.md` cross-check verbatim against `docs/journal/2026-12-31-i9-qual-0.1.4/result.md`, `research/resource_model/evidence/ablation_10t_v2.json`, `stream_reuse_ab_v2.json`, and `stream_i9_forecast_cells_v2.json`.
