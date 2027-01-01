# Source review: `src/decode/direct.rs` at c7cdf3a against 0.1.5 (82faf6d)

**Verdict: PROCEED.** No correctness, panic, error-parity or writer-recovery defect found. One performance loss outside the policy's corpora (finding 1) should be known before release. This review covers the source only; the i9 performance gates remain to be met.

## Checked by reading

Line numbers are for `src/decode/direct.rs` at c7cdf3a. It is the only file in `src/` that differs. The outer functions (1402 onwards) are unchanged except for how they pass the tables to `body`.

- **Bit budgets.** Every refill leaves at least 56 counted bits.
  - `body_fast` (858-972) and `body_warm` (1066-1147): two literal entries take 22, leaving 34 for the next. One literal entry and a direct match also leave 34; a distance without a subtable takes 21 and the next lookup 11. Long lengths, literal subtables and distance subtables refill first.
  - `slow_step` (1158): at most 20 bits before the distance, which needs 28. Its second refill (1237) never fires.
- **Input bounds.** A turn starts with 31 bytes left. `body_warm` can refill four times: 3 x 7 + 8 = 29. `body_fast` refills at most three times. `slow_step` uses `get`.
- **Output bounds.** A match starts at most 3 bytes after the turn's start.
  - `body_warm` writes to at most `safe_limit + 291` of the 322 bytes kept.
  - `body_fast` writes to at most 291 of its 296 bytes past the window (the distance-1 copy, 777).
- **Distances.** `body_warm` (1142) and `slow_step` (1261) check against `member_base`. `body_fast` runs only with 32 KiB of the member behind it (1293-1334), and no table entry exceeds 32,768 or is 0.
- **Tables** (94-497). The same checks in the same order as `build_opt`. An incomplete code is accepted only as one 1-bit code. Joined entries cover only slots whose first symbol is that literal. The short-length array holds exactly the 128 possible lengths, 3 to 130.
- **End of input.** After a refill the position depends only on the bit position, so taking several symbols at a time reaches the same "input overrun" or trailer error as before. Padding is zeros, so past the end the same symbol repeats.
- **Parallel callers.** `decode_direct_stretch` (1687) and `_to` (1809) pass a correct `member_base` when a stretch continues a member, including with under 32 KiB of history.
- **No `unsafe`.** The crate still forbids it. No new buffers; the tables are the same total size.

## Findings

1. **Medium, performance: very small blocks are slower on one thread.** The new table costs more to build, and a tiny block doesn't earn it back. Streaming, median of 24 alternating runs on the research host, new/old time:

   | input (4 MB of source text, `-6`) | new/old |
   |---|---:|
   | members of 200 B | 1.53 |
   | members of 1,000 B | 1.31 |
   | sync flush every 500 B | 1.20 |
   | members of 4,000 B | 1.07 |
   | members of 16,000 B | 0.95 |
   | members of 65,280 B (BGZF's size) | 0.87 |
   | one 12 MB member | 0.77 |

   The policy's corpora don't include the slower shapes, so this doesn't hold the release by itself. List it in the PR and the release notes. Possible follow-ups: keep the fixed table between blocks; skip joining for short blocks.
2. **Low, behaviour within the documented contract.** Stripes end a few bytes earlier or later than in 0.1.5. So on damaged input the writer may have received a slightly different amount, and if the writer also fails right there, the error reported can be the other one. The bytes both versions wrote always agreed.
3. **Nit.** The comment at 1028 says a turn refills at most three times. It is four; 31 bytes is still enough.

## Run

An independent differential test linked both versions. Its own DEFLATE encoder makes random codes (1 to 15 bits, skewed, one-symbol, incomplete, over-subscribed), fixed and stored blocks, sync flushes, 1 to 60 members, sizes around 32, 64 and 128 KiB, and distances just out of reach. It adds truncation (every length for small files), bit flips (also with the trailer recomputed, so wrong bytes show), false ISIZE, and writers that fail and then reuse the decoder. Both APIs; 1, 2 and 4 threads; chunks from 300 bytes up. Valid output was also compared with the encoder's model.

| build | cases | compared calls | differences |
|---|---:|---:|---:|
| overflow checks and debug assertions | 13,814 | 1,335,142 | 0 |
| release | 5,471 | 542,212 | 0 |

- **Set aside by rule:** finding 2's cases, and 53 comparisons on several threads where timing picks between two faults. Repeated runs of 0.1.5 and of the candidate gave the same set of errors each time.
- **A fault in the test:** the release run printed 3 failures, from a check that expected a success where both versions refuse an incomplete code that the reference decoder accepts. With the check fixed, the cases pass.
- **Tables:** 15,712 accepted and 2,288 refused builds agree with `build_opt`; 579 million lookups have the same meaning.
- **The repository's own tests:** 33 unit, 7 command, 22 parity and 2 documentation tests pass.
- **Seeded bugs:** 11 of 13 were caught: distance off by one, wrong member start, wrong copy period, lost second literal, overwritten joins, both input margins, both missing literal refills, and wrong history in each stretch caller. The stretch bugs were missed until a mode for long second members was added.
- **The 2 missed** drop the refill after a long length. The 64-bit buffer holds 8 more valid bits than it counts, which nearly always covers that, so the test doesn't prove those two refills are needed.
- **Peak memory** of the command at 1 and 4 threads on three files: within 3% of 0.1.5.

## Not covered

- The i9, the real corpora, and any statistical performance claim.
- More than 4 threads, 32-bit or big-endian targets, and outputs over 4 GB.
- Refused memory allocation (that code is unchanged), and peak memory of whole-output decoding.

*After the review: finding 3 is corrected, a comment only. Finding 1 goes in the release notes.*
