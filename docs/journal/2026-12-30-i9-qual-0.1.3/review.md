# Independent Adversarial Review: upigz 0.1.3 Candidate & Prospective i9 Qualification

**30 December 2026 · Independent read-only review (RULES B1, C1–C6; PERFORMANCE-POLICY.md §2).**

## Verdict: **PROCEED**

Audited branch `research/0-1-3-fresh-output` at pre-freeze head `b34c25a857709024aff3c2070d75caa0f4a2ec16`, candidate commit `03f4342eef42c7a1f9e6ca84912424c724f35c84` (`src` tree `05d6d5ac57773c480ca362d5cbfff0ee41a57718`, `Cargo.toml` `e2c79749e4e6816f496bd86201fcee9411607c29` still at `0.1.2`, `Cargo.lock` `89be36498d4129f0033a4bbc281de3e3f2dd95fa`).

## 1. Candidate Code & Dependency Audit

- **Safety, version, and dependency scope (`Cargo.toml`, `Cargo.lock`, `src/lib.rs`):**
  - `Cargo.toml` stays at `version = "0.1.2"` (no premature `0.1.3` bump) and keeps `[lints.rust] unsafe_code = "forbid"` crate-wide (zero `unsafe` in `src/`).
  - Narrowly scoped `bytemuck = { version = "1.25.2", default-features = false, features = ["extern_crate_alloc"] }` verified from local cargo registry source: edition 2018 (MSRV 1.80 compatible), `build = false`, license `Zlib OR Apache-2.0 OR MIT` (MIT compatible), **zero transitive dependencies**.
  - `bytemuck::allocation::try_zeroed_vec` (`allocation.rs:99-143`) handles `length == 0` with zero allocation, checks `Layout::array::<T>(length)` overflow, calls `alloc_zeroed(layout)` with null check returning `Err(())` (never invokes `handle_alloc_error`), and converts to `Vec<u8>` via `Box::from_raw -> into_vec()` with zero userspace `memset(0)`.
- **Streaming & `decode_to` isolation:** `src/decode/stream.rs` has `pub(super)` visibility changes only (zero runtime edits); `Decoder::decode_to` is byte-for-byte untouched.
- **Direct placement, OOM fallback, and invariants (`src/decode/direct.rs`, `src/decode/fresh.rs`):**
  - `try_alloc_zeroed` delegates cleanly to `bytemuck::allocation::try_zeroed_vec(n).ok()`.
  - Lazy OOM fallback (`fallback_direct` in `decode_fresh`) preserves gzip header validation and `one_member = true` (`SEVERAL_MEMBERS`) detection before invoking `try_alloc_zeroed(hint)`, leaves `scratch.slots`/`scratch.windows` untouched, and falls back to zero-slot `decode_direct_vec` on refusal (verified 26/26 `Err(Io(OutOfMemory))` across `RLIMIT_AS` 50–200 MiB).
  - Typed `enum Fatal { Invalid(Err), Oom }` with `get_or_insert` everywhere (including `Alarm::drop`) eliminates concurrent error overwrite races.
  - Monotonic `spilled` flag, disjoint `split_at_mut` direct carving, `try_alloc_zeroed(len)` in `Dest::Spill`, `BTreeMap<u64, Vec<u8>>` ascending `seq` stitching, overflow-checked `spill_total`, dead `alone_fresh` removal (`debug_assert!(o >= carry.hist)`), and cross-member `FAULT-1` isolation (`member_base = o - carry.hist`) are all verified sound.

## 2. Journal & Evidence Audit

- Cross-checked `docs/journal/2026-12-30-0-1-3-fresh-output-direct-placement.md` against `ab_fresh_cand_f3.json`, `ab_stream_nonreg_f3.json`, `ab_cli_nonreg_f3.json` (ordinary Layout `D`), `ab_cli_nonreg_f3_jcc.json` (diagnostic Layout `J`), and `cachegrind_fresh_{v012,cand_f3}.json`.
- Ordinary Layout `D` CLI results are retained alongside diagnostic Layout `J`, `t = 2` trade-offs are framed honestly against observed `v0.1.2` (`1.53` vs `1.953 GB/s`), and Section 6 accurately records the `bytemuck` vs `zerocopy` evaluation and defect resolutions.

## 3. Prospective Physical i9 Qualification Harness Audit

- Baseline `upigz-0.1.2.crate` (`6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a`, SHA-256 `bbb89093f2d754b8bfb4c93c6edb026eb547b109fd279595808b1b0db0e8c724`), candidate `pin.json` (`03f4342`), symmetric Layout `D` + Layout `J` builds (`build.sh`), `launch.c` (`ru_minflt`, `ru_maxrss`, `-Wall -Wextra -Wpedantic`), `driver.rs` (`#![forbid(unsafe_code)]`, `call_ns` + `drop_ns`), `protocol.py` (all 5 `T975` values verified to `< 2e-12`, 8 A/A controls, strict `primary_no_loss` including `t = 2` and ordinary Layout `D` CLI with zero waivers, plus side-by-side `cli_layout_d_vs_j` and `t2_tradeoff` diagnostics), `run.py` (68 byte-exact checks, all 16 `MANIFEST` files), and 10/10 passing unit tests (`test_qual_0_1_3.py`, wired into CI) comply with `RULES B1, B4, C1–C6` and `PERFORMANCE-POLICY.md` §2 & §4a.
- Existing protected manifests (`bench/i9-compete-0.1.0.frozen`, `docs/team/PERFORMANCE-POLICY.md`, all prior `.frozen` manifests, `bench/workstation-queue.txt`) are untouched.

## 4. Blocking Issues & Advisory Resolutions

- **Blocking issues:** None.
- **Advisories addressed prior to freezing `bench/i9-qual-0.1.3.frozen`:**
  1. Updated Section 1.1 of `docs/journal/2026-12-30-0-1-3-fresh-output-direct-placement.md` so candidate provenance cites both pre-audit `36c8e20` (VM receipt baseline) and reviewed qualification candidate `03f4342` (`bytemuck 1.25.2`).
  2. Committed this `review.md` and generated `bench/i9-qual-0.1.3.frozen` before running the untimed dry run and setting `ready/bench-i9-qual-0-1-3`.

## 5. Post-CI Delta Verification (`4179dda`)

- Initial PR `#72` CI at `fc5de14` passed `rust`, `msrv` (Rust 1.80.0 with `bytemuck 1.25.2`), `package`, `harness`, `python` (`test_qual_0_1_3.py`), `bench`, `portability (ARM64, Windows)`, wheels, and `no-ai-attribution`, and caught two non-runtime issues:
  1. `portability (i686-unknown-linux-gnu)`: unit test `try_alloc_zeroed_bogus_isize_does_not_abort` (`src/decode/fresh.rs:666`) asserted `try_alloc_zeroed(usize::MAX / 2).is_none()`, which equals `isize::MAX` (`2 GiB`) on 32-bit `i686` and can succeed under Linux virtual-memory overcommit. Changed to `(isize::MAX as usize) + 1`, which exceeds `Layout::array`'s `isize::MAX` bound on both 32-bit and 64-bit targets.
  2. `pre-commit.ci`: `Cargo.toml` inline dependency line exceeded `taplo`'s 80-column limit; reformatted as a sorted `[dependencies.bytemuck]` table verified with `taplo lint`, `taplo format --check`, and `whitespace-format --check-only`.
- Commit `4179dda5452c6bc5d61488114ae72bac9827289d` (`src` `169468c61779adca5362638c9765b69400287262`, `Cargo.toml` `b4e84caf8fff5f287bfd451b1254adafe5950604`, `Cargo.lock` `89be36498d4129f0033a4bbc281de3e3f2dd95fa`) has zero runtime code changes relative to `03f4342`. `pin.json`, `registration.md`, and `bench/i9-qual-0.1.3.frozen` are updated to match `4179dda`.
