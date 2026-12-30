# Independent Review: 0.1.1 Candidate (`C1+C2+C3`) and i9 Qualification Registration

**30 December 2026. PROCEED to freeze**, reviewed at `2c4e68c19bdce97b7e50b26bbbc3d3ffe70847d5` (candidate source commit `80776bee422799fc0653fb907a51f83344bff56c`). The review was carried out in a separate read-only session that authored none of the code or registration. This clears the candidate source and the qualification method for freeze; it is not the `ready/` signal, and the workstation run starts only when queued and run on the i9.

## Verdict

- **PROCEED** with zero blocking defects in the decoder candidate (`src/`, `tests/`), statistical protocol (`bench/qual_0_1_1/protocol.py`), registration (`docs/journal/2026-12-30-i9-qual-0.1.1/registration.md`), or workstation submission path (`.just/qual.just`, `bench/submit.sh`, `bench/bundle.sh`, `bench/await-submit.sh`, `bench/run-queue.sh`).
- **Pre-tag requirement:** Commit `bench/i9-qual-0.1.1.frozen` hashing all frozen files before setting `ready/bench-i9-qual-0-1-1`, as `bench/qual_0_1_1/run.py` verifies it before timing.

## What Was Verified

1. **Candidate decoder (`origin/master..80776bee`):**
   - `src/decode/direct.rs`: verified RFC 1952 header/trailer delegation (`gzip::parse_header`, `gzip::verify_trailer`), `tables::build_opt` strictness (`Allow::Complete`, `Allow::OneBit`, `Allow::OneBitOrNone`), branchless bit-buffer refill idempotence across `0 <= bc <= 63` (min `bc & 0xff >= 11` in fast loop, `<= 48` bits/iter in `SlowTail`, `<= 56` bits/batch in `dynamic_header_opt`), `PAD = 16` bounds and truncated-padding rejection, all four overlap-copy branches against `COPY_WIN = 288 <= LIN_OUT_MARGIN - 1 = 321`, member-local history (`member_base`) across empty and non-empty stored blocks (`FAULT-1`), exact-`ISIZE` no-reallocation and fallible OOM handling in `decode_direct_vec`, 32-bit `usize` safety, `#![forbid(unsafe_code)]`, zero new dependencies, and Rust 1.80 MSRV std API compatibility.
   - `C1` (`keep-out-len` in `src/decode/stream.rs`): verified write-before-read across all three phases of `src/decode/replay.rs` and error-path non-publication.
   - `C3` (`header.rs`, `mod.rs`, `stream.rs`, `tokens.rs`): verified `codes_complete` sufficiency for removing dead `lit`/`dist` tables, valid-suffix `[WINDOW - hist..WINDOW]` soundness and `<= cap` bound on recycled windows, lazy `Slot` allocation preserving `st.finished(cap)`, and `extra_fast` exactness/portability with `debug_assert!`.
   - `R1` (`ring-short-8u16`): confirmed absent from `src/` and preserved strictly as a negative result under `research/resource_model/evidence/` and `docs/journal/2026-12-30-0-1-0-resource-costs.md`.
   - PR #55 frozen competitor harness: confirmed `bench/i9-compete-0.1.0.frozen` and every file it lists are unmodified.
2. **Qualification harness and registration (`bench/qual_0_1_1/`, `.just/qual.just`, `registration.md`):**
   - Verified every digest, byte count, build flag, schedule parameter, and acceptance gate matches across `registration.md`, `protocol.py`, `run.py`, `build.sh`, `pin.json`, `bench/scaling/series.json`, and `bench/compete/pins.json`.
   - Independently recomputed all five two-sided 95% Student-t critical values in `protocol.py:T975` (`n = 12, 16, 24, 32, 48`; max CDF discrepancy `< 2e-12`).
   - Confirmed `protocol.py` acceptance gates match or strengthen `docs/team/PERFORMANCE-POLICY.md` §2 and `bench/qual_0_1_1/test_qual_0_1_1.py` passes (10/10).
   - Verified `pin.json` git object hashes match `80776bee422799fc0653fb907a51f83344bff56c`.
   - Verified zero attribution violations across all commits and diffs.

## Advisory Notes Applied at Freeze

- Hardened `.just/qual.just` exit trap (`|| outcome=INVALID` when reading `report.json`) so an interrupted write cannot bypass `bench/bundle.sh`.
- Cached the SHA-256-verified `upigz-0.1.0.crate` tarball in `~/.cache/upigz/qual-0.1.1/`, passed `cwd=ROOT, env=env` to toolchain version queries, and moved the redundant `h0` preflight check out of the per-sample loop in `bench/qual_0_1_1/run.py`.
- Updated the header comment in `bench/qual_0_1_1/silesia.sh` to reference `protocol.py`.
- Noted that `base_cpus`/`cand_cpus` in `stream`/`fresh` are diagnostic whole-process CPU ratios (`wait4` `cpu_us / api_ns`) and do not enter any acceptance gate.
