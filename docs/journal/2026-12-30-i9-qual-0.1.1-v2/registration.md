# Registration: Physical i9 Qualification v2 of upigz 0.1.1 Candidate (C1+C2+C3 + Targeted Condvar Wakeup) vs Released 0.1.0

**30 December 2026 · Prospective adoption registration — one sharpening round under PROTOCOL.md §11 (RULES C1, C2, C3, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt, frozen before its data.

## 1. Lineage from v1 and Integration Decision

The first qualification attempt (`bench-i9-qual-0-1-1`, head `2087b747227a3e0d14c70a3f26546806dc5cecf4`, `evidence` commit `fd0cd0f2632a16aeed6a28d04948a88bcfcd5324`) returned **`VALID: FAIL (primary_no_loss)`** (recorded permanently in `docs/journal/2026-12-30-i9-qual-0.1.1/result.md`, PR #2 comment `8227879834`). That verdict stands without reinterpretation.

In `v1`, 21 of 24 cells were faster beyond noise (including `wd-256:stream` `1.492x / 1.024x / 1.069x / 1.076x`, `wd-256:cli` `1.505x / 1.021x / 1.031x / 1.040x`, `silesia:stream` `1.630x / 1.024x / 1.034x / 1.041x`, and `-17.1%` to `-19.9%` 1T RSS), and all 24 cells reduced CPU time beyond noise. The sole failing cell was `wd-256:fresh:20t` (`ratio=1.0061 [1.0007, 1.0115]`, `+0.56 ms` median wall despite `-0.97%` CPU time). `strace -c -f` on the archived `v1` binaries traced this to the single shared `Condvar` broadcast (`cv.notify_all()`) in `src/decode/stream.rs`, which emitted ~6,400–6,700 `futex` syscalls per 153-chunk decode under `fresh` writer backpressure at 20 threads.

Candidate `v2` (`e8d96ab4d57cd372c26aa8ead2d778843d00837d`, `src` tree `d0cf30bda67855fa0d2e28aa1fb26739bd8f39a7`) splits `cv` in `src/decode/stream.rs` into separate worker and writer condvars (`work_cv` and `write_cv`) with O(1) targeted post-unlock `notify_one()` wakeups (`notify_all()` only on shutdown/fatal). A matched local `strace -c -f` run against the exact `0.1.0` and `v1` binaries on `wd-256` at 20T shows `futex` calls drop by **87.5%** on `fresh` (`6,404` `0.1.0` / `5,830` `v1` -> `802` `v2`; `EAGAIN` `1,171` -> `58`) and **72.1%** on `stream` (`3,500` `0.1.0` / `4,667` `v1` -> `976` `v2`; `EAGAIN` `528` -> `120`).

- **VALID: PASS** — Candidate `e8d96ab4` qualifies under `PERFORMANCE-POLICY.md` §2; proceed to `0.1.1` release preparation (`Cargo.toml`/`Cargo.lock` bump, `CHANGELOG.md`, `bench/releases/0.1.1.toml`) and hand off to the release coordinator for publication and release-history scaling benchmarks.
- **VALID: FAIL** — Do not adopt or release `0.1.1`; preserve the receipt and close this sharpening round under `PROTOCOL.md` §11 ("one sharpening round per arm").
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.1`.

## 2. Unchanged Inputs, Schedule, Controls, and Acceptance Gates (RULES C2)

Every corpus, baseline pin, build flag, contract, worker count, sample schedule, A/A validity gate, and adoption threshold is **identical** to `docs/journal/2026-12-30-i9-qual-0.1.1/registration.md` — no gate is relaxed:

- **Baseline (`base`):** Exact published `upigz-0.1.0.crate` (`92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`, VCS commit `51a749245555a530501068bec645f311b0f9a322`).
- **Candidate (`cand`):** `e8d96ab4d57cd372c26aa8ead2d778843d00837d` (`src` `d0cf30bda67855fa0d2e28aa1fb26739bd8f39a7`, `Cargo.toml` `4893605e41c7b32fbb66a6a05fa33577fbd8c383`, `Cargo.lock` `350ab3a29bd8d9ee180e06b69114adc698cabde9`), pinned in `bench/qual_0_1_1/pin.json`.
- **Corpora:** Primary `wd-256` (`40,095,641` -> `268,385,295` B), secondary `silesia` (`68,238,516` -> `211,957,760` B), verified by byte count and SHA-256.
- **Contracts and worker counts:** `stream` (`Decoder::decode_to`), `fresh` (`Decoder::decode`), `cli` (`upigz -p T FILE`) across `T in {1, 4, 10, 20}` (48 exactness checks before warmup; 48/24/32 mirrored pairs with batch sizes 4/2/2; 6 A/A controls inside `[0.95, 1.05]`).
- **Gates (all 4 required for `VALID: PASS`):**
  1. `primary_1t_gain`: `wd-256` 1T `stream` & `cli` `ratio_hi < 0.80`; `fresh` `ratio_hi < 1.0`.
  2. `primary_no_loss`: all 12 `wd-256` `(contract, threads)` cells satisfy `ratio_lo <= 1.0` and `ratio <= 1.03`.
  3. `secondary_bounded`: `silesia` 1T faster beyond noise across all 3 contracts; 4/10/20T `ratio <= 1.05`.
  4. `memory_bound`: all 24 cells `rss_ratio <= 1.10`; 1T `stream` & `cli` strictly lower median peak RSS on both corpora.
- **Estimated workstation time:** ~9.5 minutes (measured `v1` wall time: 9m 42s; well under the 30-minute §4a threshold; 35-minute hard timeout).
- **Untimed dry run:** `just bench-i9-qual-0-1-1-v2 1`.
- **Competitor harness untouched:** `bench/i9-compete-0.1.0.frozen` and all 28 of its files remain byte-for-byte unchanged.
