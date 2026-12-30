# Independent Adversarial Review: upigz 0.1.2 Candidate & Prospective i9 Qualification

**30 December 2026 · Independent read-only review (RULES B1, C1–C6; PERFORMANCE-POLICY.md §2).**

## Verdict: **PROCEED**

Audited branch `research/0-1-2-direct-write-coalescing` at pre-freeze head `c127e88fd4d4fe960d87c14087e4985d7239e725`, candidate commit `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9` (`src` tree `a3da15389e3e740d55dfa013bc7b61f97b122f81`, `Cargo.toml` `feb82e9c0d9115869685dbef1048f1abfc7fc3f9` still at `0.1.1`, `Cargo.lock` `9002c1117d3820a41e51cfdcf04cf518ae05601b`).

## 1. Candidate Code Audit (`src/decode/direct.rs`, `src/lib.rs`, tests)

- **Scope & safety:** Only `decode_direct_to` (`src/decode/direct.rs`), a 3-line doc clarification in `src/lib.rs`, and adversarial unit/parity tests (`src/decode/tests.rs`, `tests/parity.rs`) changed relative to published `0.1.1`. `decode_direct_vec` (`fresh` 1T) and `src/decode/stream.rs` (parallel / explicit chunk) are untouched. Zero `unsafe`, MSRV 1.80 compatible, 32-bit `usize` (`i686`) safe.
- **Invariants verified:**
  - `WINDOW <= hashed_o <= o <= st.buf.len()` holds throughout; `WINDOW <= hashed_o == o < safe_limit` holds at every member entry.
  - Member-local history invariant `member_out.min(WINDOW) <= o - member_base <= member_out` holds across empty stored blocks, non-empty stored blocks straddling `safe_limit`, Huffman/match runs, selective live-history rewinds (`h = member_out.min(WINDOW)`), and concatenated members (`FAULT-1` preserved: `o - h >= member_base` and `o - h >= DIRECT_STRIPE > WINDOW`).
  - Every byte of every member is hashed into that member's `crc32fast::Hasher` once and delivered to `sink.write_all` once in exact order. `verify_trailer` runs before member-end and final EOF flushes, eliminating small-input tail leakage on damaged streams.
  - All cursors are stack-local; any `sink.write_all` or decode error leaves `DirectScratch` cleanly reusable.

## 2. Resource Model, Forecasts, and VM Evidence Audit

- Cross-checked `docs/journal/2026-12-30-0-1-2-direct-write-coalescing-plan.md` against `research/resource_model/evidence/direct_coalesce_forecasts_frozen.json` and `docs/journal/2026-12-30-0-1-2-direct-write-coalescing.md` against `research/resource_model/evidence/vm_direct_coalescing.json`. All 13 workloads, exact write/syscall counts, Cachegrind counts, and `fresh`/4T figures match.
- Workload-specific tradeoffs (`stored_full_64k_512` `0.89x` pipe, `concat_bgzf_64k_512` `0.78x` pipe, `p3_64k` negative/tradeoff result on `wd-256`, bounded 128 KiB latency tradeoff) and forecast discrepancies are reported transparently.

## 3. Qualification Harness & Policy Audit (`bench/qual_0_1_2/*`, `registration.md`)

- Exact `0.1.1` baseline pin (`365763eb7b484ab7239fb00c65b6e6e394928451`, crate SHA-256 `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e`), candidate source pin (`pin.json`), build symmetry (`x86-64-v3`, `rustc 1.99.1`, fat LTO, 1 CGU), deterministic pure-Python `gen_sync_500k.py` (`8,000,052 B`, `ce27e0ad...`, `500,000` `00 00 ff ff` sync flushes, bit-exact `zlib` parity), `T975` Student-t values (verified to `<= 2e-12`), A/A controls, `CountingSink`, `launch.c` (`-Wall -Wextra -Wpedantic` clean, no pipe deadlock), and acceptance gates all comply with `RULES B1, B4, C1–C6` and unchanged `PERFORMANCE-POLICY.md` §2 & §4a.
- Protected files (`bench/i9-compete-0.1.0.frozen`, `bench/i9-release-0.1.1-v2.frozen`, `bench/i9-qual-0.1.1.frozen`, `docs/team/PERFORMANCE-POLICY.md`, `Cargo.toml`) are untouched vs `origin/master`; active queued manifest `bench/i9-release-0.1.1-v2.frozen` passes `sha256sum -c` 13/13.

## 4. Blocking Issues & Advisory Resolutions

- **Blocking issues:** None.
- **Non-blocking advisories addressed before freezing `bench/i9-qual-0.1.2.frozen`:**
  1. `bench/qual_0_1_2/protocol.py`: made `write_counts` mandatory in `score()` Gate 1 with strict `type(...) is int` checks (rejecting `None` and `bool`), with unit tests added.
  2. `bench/qual_0_1_2/launch.c`: added `posix_spawn_file_actions_destroy(&io)`, guarded `pfd[1] != 1` before closing, and ensured `wait4` reaps the child before returning error on pipe read failure.
  3. `bench/qual_0_1_2/run.py`: wrapped `check-writes` stderr integer parsing in `try`/`except ValueError` so failures still record cleanly in `checks.jsonl`.
  4. `docs/journal/2026-12-30-i9-qual-0.1.2/registration.md`: updated estimated workstation runtime to `~17–21 min` (comfortably below 30-min §4a threshold and 35-min cap).
  5. `docs/journal/2026-12-30-0-1-2-direct-write-coalescing.md`: tightened member-local invariant wording to `member_out.min(WINDOW) <= o - member_base <= member_out`.
  6. Reverted uncommitted `research/resource_model/Cargo.lock` so checkout is strictly clean prior to freeze and dry run.
