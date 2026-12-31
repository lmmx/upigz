# Review: d529610 (src/decode/{tokens,replay,tests}.rs) against 0.1.4 (60b9bd0)

**Verdict: PROCEED.** No blocking findings.

## By reading
- **`copy_groups` range** (replay.rs:131). All three call sites have `o >= WINDOW` and 288 elements of room:
  - tokens.rs:567: `o < rewind_at` at the turn's start, at most 2 literals before the match, so `o + 288 <= rewind_at + 289`; the buffer ends at `rewind_at + 322`.
  - replay.rs:309: phase 1 leaves `o >= WINDOW` or no commands left. `o <= out_len - 322`, plus at most 8 literals, needs 296. Longer runs recheck `out_safe`.
  - replay.rs:550: same margin against `fast_end`, and `FLUSH_AT + 296` is inside `REPLAY_BUF_LEN`. `o - base >= WINDOW` before entry, so the whole window is live.
- **Copy order.** Each group is no wider than the distance and groups are contiguous, so sources are always finished. The W=32 and W=16 stores cover every length to 258 and stop at 288.
- **Surplus stores** stay above the new cursor, inside the chunk's own slice or scratch buffer, and are overwritten before use. Hashing and flushing stop at `o`.
- **`retired`** (tokens.rs:434, 576, 597). `total_out >= o - WINDOW` holds after reset, reload, both `push_stored` branches and every body exit, so the subtraction cannot underflow. After an error, `start` resets and continuation reloads.
- **`dst > WINDOW`** is equivalent: `o >= WINDOW`, and the largest encodable distance is 32768. **`.min(258)`** was redundant: codes 286/287 are INVALID and 227 + 31 = 258.
- **`resolve_phi_valid`**: `hist_len == WINDOW` always gave `new_hist == WINDOW`, short chunks included. Symbols are at most 33023, so the mask changes no lookup.
- No `unsafe`, no new allocation, no larger buffer.

## Findings
1. **Not a regression, informational.** On some damaged inputs with several threads, the text inside `Error::Invalid` depends on scheduling. It differed in 8 of 92,040 pairs; the variant never did. 0.1.4 does this alone: old against old also differed. Repeats (150 each; 1,500 for one) of 7 of the 8 gave the same set of messages from both versions. The eighth (seed 7, 3 threads, chunk 40000) was not repeated.
2. **Informational.** After an error, the length `decode_to` had already written sometimes differs between runs (old against old: 75 of 2,152 errors). Common prefixes always matched.

## What I ran

- Crate tests, release: 28 unit, 7 CLI, 22 parity, all pass. `checked`: 28, 7 and 21 pass, plus `random_input` with UPIGZ_CASES=1500, UPIGZ_SEED=9041 (492 valid, 983 refused), pass.
- i686 (musl target, release, Rust 1.99.1): 28 unit tests executed, pass.
- Rust 1.80.0, no `.cargo`: `check`, and a release library build (so the const assertions are evaluated), for x86_64, i686 and powerpc `-unknown-linux-gnu`: pass.
- Differential driver (`/tmp/review-kernel/drv`), about 335 s, with its own encoder: stored, fixed and random dynamic blocks (codes to 15 bits), sync flushes, 1 to 6 members, distances to 32768, boundary lengths, distances before the start with a fitting CRC, plus miniz_oxide streams; truncation, bit flips and junk runs. Threads 1 to 20; automatic chunks and 512 B to 256 KiB; both APIs; fresh and reused Decoders.

| seed | profile | max output per member (approx.) | inputs | pairs |
|---|---|---|---|---|
| 1 | checked | 400 k | 1,741 | 6,964 |
| 7 | checked | 1.5 M | 1,193 | 4,772 |
| 7 (rerun) | checked | 1.5 M | 1,824 | 7,296 |
| 11 | release, x86-64-v3 | 3 M | 961 | 3,844 |
| 21 | checked | 120 k | 13,657 | 54,628 |
| 33 | release, x86-64-v3 | 600 k | 3,634 | 14,536 |

  Totals: 92,040 pairs, 46,792 Ok (16.2 GB compared) and 45,248 Err. No output difference, Ok/Err or variant difference, panic or hang (20 s watchdog). Undamaged inputs also matched the encoder's own output.
- Sensitivity: two seeded bugs (group loop stopping one element early; `retired` off by one) were each caught within 13 inputs.

## Not covered
- Running on powerpc, aarch64 or Windows; i686 parity and CLI tests.
- Miri, coverage-guided fuzzing, allocation-failure injection, measured peak memory.
- Members over about 3 MB, so automatic chunking on large files; failing writers beyond the crate's own tests.
