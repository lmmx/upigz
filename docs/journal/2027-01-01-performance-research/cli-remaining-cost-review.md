# Independent Adversarial Review: Bounded-Slab Overlapped CLI Pipeline (PR 122)

**1 January 2027 · adversarial audit of `fabd6edb` against published `0.1.9` (`bc6a58ec`), followed by fix verification.**

## Verdict

- Initial audit (`fabd6edb`): **PROCEED WITH CHANGES** — 1 blocking correctness defect found and reproduced; all other invariants across all 5 adversarial axes passed.
- Follow-up verification after fix: **PASS** — blocking defect and non-blocking hardening items resolved; unit tests, 211-check correctness/hard-limit suite, and the full standalone adversarial suite all pass with zero failures.

## Blocking Defect Found and Fixed

### Member 2+ oversized gzip header (`> 128 KiB + 32`) hard-rejected

- **Location:** `src/decode/file_stream.rs` (multi-member probe loop after member 1).
- **Finding:** On member 1, `parse_header` failure on the 32 KiB stack probe falls back (`FileStreamOutcome::Fallback`) so valid headers exceeding the probe (`FEXTRA`, `FNAME`, `FCOMMENT`, `FHCRC`) decode via the full-buffer path. On member 2+ with `rem >= 4 MiB`, `parse_header(&probe[..next_probe_len], 0)?` propagated `?` directly on the truncated `PROBE_LEN` (`128 KiB + 32`) slice. Any valid RFC 1952 member 2+ with `FNAME` (`150 KiB`), `FCOMMENT` (`140 KiB`), `FEXTRA + FNAME + FHCRC`, or `FHCRC` straddling `128 KiB + 32` failed with `Error::Invalid(...)`, whereas `0.1.9` and `gzip -dc` exited `0` and emitted both members.
- **Fix:** When `next_probe_len < rem` and `parse_header` returns a probe-truncation error (`truncated FEXTRA payload`, `unterminated FNAME`, `unterminated FCOMMENT`, or `truncated FHCRC`), seek `file` to `SeekFrom::Start(pos as u64)` and return `Ok(FileStreamOutcome::TailFrom(total_out))`. Definitive header errors (`bad gzip magic`, `unsupported compression method`, `reserved gzip header flags set`, `FHCRC mismatch`) continue to fail immediately without buffering `rem` bytes.
- **Regression test:** Added `decode::file_stream::tests::member_two_with_oversized_header_falls_back_cleanly` covering 150 KiB `FNAME+FHCRC`, 140 KiB `FCOMMENT`, and `FHCRC` straddling `128 KiB + 32`.

## Non-Blocking Hardening Applied

1. **Dekker race on `waiting_for_start` fast-wake (`src/decode/file_stream.rs`):** Upgraded `waiting_for_start` / `starts[k]` fast-wake synchronization to `Ordering::SeqCst` with a post-store re-check of `starts[wk]` in `drain()`, eliminating the rare transient wakeup miss where `GoOn` waited for `Work::Start(k2)` completion instead of waking as soon as `starts[k2]` was published.
2. **Partial output on mid-stream read `EIO` (`src/lib.rs`):** Documented in `# Errors` on `Decoder::decode_file_to` and `Decoder::decode_from_file` (and updated the crate-level doc summary) that because chunks are emitted in order as they complete, a mid-stream read I/O error or late data error may leave a valid prefix already written to `writer` (matching `gzip`/`pigz`, while `-o`/`-fo` removes its temporary file and preserves any existing target).
3. **Dead branch cleanup (`src/decode/file_stream.rs`):** Removed unreachable `probe.len() < next_probe_len` reallocation inside the member 2+ loop.

## Audited Invariants Across All Five Axes

1. **File mutation & `-fo` safety:**
   - Member 1 growth > 4 MiB mid-read, `NO_START` in last initial chunk + > 4 MiB growth via `GoOn(u64::MAX)`, and > 4 MiB 2nd member appended mid-read all produce bit-exact output.
   - Truncations before 32 KiB probe, before 128 KiB probe, mid-slab, mid-giant-block `extend_to`, before trailer, and at exact member 1/2 boundary all exit non-zero cleanly with zero panics.
   - In-place mutation without changing file size (chunk 1 body, overlap tail, trailer) exits `1` with `CRC-32 mismatch`.
   - `-fo` rejects same-file, hardlink, symlink, and stdin-same-file inputs; preserves symlinks on target replacement; removes `.upigz-PID` temporary files on error.
2. **Short reads & syscall faults (`LD_PRELOAD` `pread`/`pread64` fault injection):**
   - Short `pread64` reads of `1 B`, `7 B`, `4093 B`, and `65537 B` across probes, `Slab::load`, `extend_to`, trailer, and EOF probe all produce bit-exact output.
   - `EINTR` on every 2nd `pread64` combined with `4093 B` short reads on 2-member, growing, and giant fixed-block files all succeed bit-exact.
   - `EIO` at probes (transient -> fallback succeeds), mid-stream, mid-`extend_to`, trailer, and EOF probe all return `Input/output error (os error 5)`.
   - Transient 0-byte `pread64` at probe and slab recovers cleanly and emits bit-exact output.
3. **Memory limits & `room.rs` accounting:**
   - Every buffer (`Vec`, `VecDeque`, `Box`) in `file_stream.rs` and `lib.rs` is fallibly reserved (`try_reserve`, `try_reserve_exact`, `try_alloc_zeroed`, `try_alloc_zeroed_box_u16`) with bounded pool caps.
   - `room_for` RAII lifecycle verified across normal exit, early OOM, `room.threads < 2` fallback, 6 concurrent decoders in one process, and panic unwinding (`Alarm`).
   - `RLIMIT_AS` (`8M..900M`) and `RLIMIT_DATA` (`4M..400M`) sweeps including a 305 MiB expansion bomb triggering mid-decode OOM inside `pipeline_member` exit `1` cleanly with `out of memory` and zero aborts/crashes.
4. **Fallback & stream-position semantics:**
   - Verified 1T/2T/3T/4T/10T, `< 4 MiB`, pipes, FIFOs, `/dev/null`, nonzero `stream_position` (API and regular-file stdin), `upigz - -`, dense 48 KiB multi-member `header_close`, extreme `chunk_size` (`1 B..100 MiB`), multi-file CLI (`large+bad+large` exact parity with `0.1.9`), exact EOF `stream_position` on `Done`/`TailFrom`/`Fallback`, `BrokenPipe` + concurrent worker error precedence, `Decoder` reuse, and oversized headers on both member 1 and member 2+.
5. **Output-prefix semantics & state-machine stress:**
   - Verified `drain()`, `starts[k]` monotonicity, `toks_in_flight` conservation, `tok_cap >= 2` deadlock-freedom, and `Work::GoOn` `extend_to` rollback across 460–520 KiB single fixed blocks and FP-heavy stored blocks with embedded dynamic headers across `p={3,4,8,16}` and `ck={32,64,128,256}`.
   - All 11 damaged-file scenarios match `0.1.9` in exit code, output byte length, and stderr diagnostic.
