# The bounded replay loop (R1), on 0.1.8

**1 January 2027 · [Reviewed](match-replay-review.md), and changed as the review asked. [Passed on the i9](../2027-01-01-i9-qual-0.1.9/result.md), and released as 0.1.9.** Nothing below this line is from the i9.
From [`75d97a66`](https://github.com/lmmx/upigz/commit/75d97a66e29b4632374cdddff48757bc9ce7d06f) on
`research/016-compound-tokens` (head `a85c2ca7`), which measured it on 0.1.6.
Both rules were posted on #2 before their data: [the first](https://github.com/lmmx/upigz/pull/2#issuecomment-8289663874),
[the second](https://github.com/lmmx/upigz/pull/2#issuecomment-8289755055).
[Scripts and every cell](../../../research/match_replay/README.md).

## What it does

Replay turns the first pass's literals and matches into bytes. Before each match, 0.1.8 asks whether there are at most 8
literals, and calls `memcpy` if there are more. R1 copies 32 bytes whenever there are at most 32, so the number of literals needs no branch, and one
bound covers the whole command. Anything else goes to the old code, and so do the commands at a checksum or flush boundary.

0.1.7 changed the match copy that R1 calls, and not the loop around it. So the two don't overlap.

## Forecast and result, 4 workers

The price is R1's stage timings on 0.1.6 (0.83 of replay's time for whole output, 0.76 streaming) times what the i9's account of 0.1.6 says
faster replay saves. Time over 0.1.8's, 24 rounds, on a 4-vCPU cloud machine:

| file | contract | forecast | crate's own build | ordinary Cargo program |
|---|---|---|---|---|
| `wd-256` | `stream` | 0.95 (0.93 to 0.98) | 0.876 [0.845, 0.907] | 0.962 [0.925, 1.000] |
| `wd-256` | `fresh` | 0.98 (0.96 to 1.00) | 0.965 [0.926, 1.005] | 0.912 [0.872, 0.954] |
| Silesia | `stream` | 0.95 (0.93 to 0.98) | 0.991 [0.937, 1.049] | 0.983 [0.929, 1.039] |
| Silesia | `fresh` | 0.97 (0.95 to 0.99) | 0.911 [0.869, 0.955] | 0.926 [0.884, 0.970] |

- **The rule is met, narrowly.** It asked for at most 0.97, with the interval below 1, on `wd-256` streaming in both builds. The ordinary build's
  interval ends at 0.99995.
- **The sizes aren't to be quoted.** Two copies of 0.1.8 differ by up to 9% in one cell. Four of the eight points are below their
  forecast range and two are above it. What repeats is the direction: all 12 cells, the jump-aligned build's four included, are below 1.

## The wider screen

1, 2, 10 and 20 workers, 64 KiB members, and a made-up file where most literal runs are 40 bytes, just over R1's limit. 12 rounds, 40 cells. **No
interval lies wholly above 1,** so the rule is met.

- On 10 and 20 workers, which share 4 processors, all 16 cells are below 1, and 8 of their intervals are wholly below.
- One worker doesn't run this code. Its points go from 0.961 to 1.044, which is the size of the noise.
- **The made-up file is the one to watch:** 1.071 [0.982, 1.168] and 1.055 [0.962, 1.156] streaming. The new loop is called and returns at once for most of its
  commands. The screen can't exclude a loss of several per cent there.
- Peak memory is within 0.4% of 0.1.8's in every cell.

## Correctness

- **By reading:** the 32 literals and a match rounded up to 288 fit the 322-byte margin. The surplus bytes lie past the cursor, and no match reads past it. The
  new loop stops 32 bytes before the last place where the old one may start, so flushes happen after the same commands.
- **Outputs:** R1's 36 are all exact, over both files, the two made files, 1 to 20 workers and three builds.
- **The branch's own comparison** of old and new replay, run again on 0.1.8: 254,592 matches and 864 writes agree.
- **A new test** in the crate covers every limit of the wide copies against a plain one, and the size of each write. Four deliberate faults in the loop each fail it.
- **Damaged files:** 2,000 on 2 and 4 workers give the same message and status. The rule also asked for the same partial output, and **that can't be met: on 4 workers 0.1.8
  disagrees with itself** in about 15% of these files about how much it has written when it finds the error. Every shorter output was the
  start of the longer one. On 2 workers the outputs are equal in the 600 files where that was split out.
- **Limits on address space,** 60 to 1,500 MiB, 352 decodes: both decode or refuse at the same limits, with no abort and no wrong byte. The branch saw refusals
  near 840 MiB on a file with an extra member in front. That file wasn't tried here. R1 asks for no memory.

## After the review

[The review](match-replay-review.md) found no defect, and reproduced the gain on `wd-256` streaming: 0.933 [0.914, 0.951] in the crate's own build and 0.956 [0.938, 0.975] in an ordinary program.
It also showed that **the loss on long literal runs is real,** 6 to 7% in the crate's own build, where the screen above couldn't tell.

The new loop is now called only when the next command has at most 32 literals. On the reviewer's copy with that guard, long runs take 0.976 to 1.007 of 0.1.8's time streaming, and `wd-256` keeps its gain.
Every timing above this section is from before the guard. With it, the crate's tests pass, the old and new replay agree on the same 254,592 matches and 864 writes, and 32 whole decodes are exact.

## Decision

- **R1:** an i9 registration against published 0.1.8, with both builds, and a long-run file among the cells that may not lose. (Done: see the top.)
- **C8 isn't ported.** It is R1 with staging in the first pass. On its own branch the staging was slower in the ordinary build,
  by 13.4% on `wd-256` and 7.7% on Silesia, streaming on 20 workers. It would have to earn its own forecast after R1.
- **The branch's other trials** stay closed on its own record.
