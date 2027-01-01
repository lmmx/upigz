# Review of #119, faster match replay (1 January 2027)

**PROCEED WITH ONE CHANGE,** at `84152674c9143c5c6ea74820ac158bed78beba8d`, by a session that wrote none of it. The output is exact and the gain repeats. The change asked for is a guard that
removes a loss this review found on files with long literal runs. [The author's entry](https://github.com/lmmx/upigz/blob/84152674c9143c5c6ea74820ac158bed78beba8d/docs/journal/2027-01-01-performance-research/match-replay.md) has the design.
[How the timings would be read](https://github.com/lmmx/upigz/pull/2#issuecomment-8290229375) was posted before them, all but the guard's.

## Exactness

- **By reading:** 32 literals and a match rounded up to 288 take 320 of the 322 spare bytes. Nothing read by a match lies past the cursor. The loop can't start a command that the old one would have split at a flush.
- **Old against new:** 1.6 million made-up token streams, 1.7 billion commands, through both versions of both functions, with overflow and debug checks on. They were aimed at runs of 30 to 34, at the 64 KiB and 128 KiB boundaries, at
  short history, at wrong lengths and at a writer that fails. Every result, byte and single write is the same.
- **`fast_end - 31` is right, and tight.** With 30 in its place, the sizes of the writes change, and the comparison catches it. Of six other deliberate faults it catches five. The sixth only makes the checksum's pieces larger, which changes no result.
- **Whole files:** 96 decodes exact, over `wd-256`, Silesia and two made-up files, on 1, 2, 3, 4, 10 and 20 workers, in both contracts and both builds.

## Damaged files

**The varying partial output isn't a regression.** Each of 300 damaged files was decoded four times by each version. This many gave more than one length of output before the error:

| workers | 0.1.4 | 0.1.5 | 0.1.6 | 0.1.7 | 0.1.8 | #119 |
|---:|---:|---:|---:|---:|---:|---:|
| 2 | 7 | 5 | 4 | 7 | 0 | 0 |
| 4 | 8 | 8 | 6 | 5 | 6 | 6 |

When a worker finds an error, the calling thread stops writing, and how far it had got depends on timing. Releases before 0.1.4 weren't tried. 0.1.8 is steadier on 2 workers.

**The substitute check is good enough.** In 1,500 more files on 0.1.8 and #119, the message and status always agree with 0.1.8's. Every partial output is the start of the longest one, and so is the output of one worker, which doesn't run this code.

## Timings

4 workers on a 4-vCPU cloud machine, time over two copies of 0.1.8. 60 rounds for the first row and 20 for the rest, each round mirrored.

| file | contract | crate's own build | ordinary Cargo program |
|---|---|---|---|
| `wd-256` | `stream` | 0.933 [0.914, 0.951] | 0.956 [0.938, 0.975] |
| `wd-256` | `fresh` | 0.942 [0.916, 0.969] | 0.951 [0.922, 0.980] |
| Silesia | `stream` | 0.934 [0.909, 0.959] | 0.961 [0.926, 0.998] |
| Silesia | `fresh` | 0.917 [0.879, 0.956] | 0.948 [0.909, 0.989] |
| runs of 40 | `stream` | 1.063 [1.040, 1.086] | 1.035 [0.982, 1.091] |
| runs of 40 | `fresh` | 1.066 [1.033, 1.099] | 1.010 [0.970, 1.053] |
| runs of 33 to 36 | `stream` | 1.073 [1.049, 1.098] | 1.043 [0.995, 1.092] |
| runs of 33 to 36 | `fresh` | 1.064 [1.035, 1.094] | 1.030 [0.985, 1.077] |

- **The claim is reproduced in both builds,** and no longer narrowly in the ordinary one. In the crate's own build `wd-256` streaming gains less than the 0.876 reported, and is nearer the forecast of 0.95.
- **The loss on long runs is real.** The author's screen couldn't exclude it. Here all four cells in the crate's own build are wholly above 1, by 6 to 7%. Under the posted reading that is a known cost and not a HOLD, by little: one interval starts at 1.049, and the limit was 1.05.
  The program also executes 5 to 6% more instructions on these files, and 5% fewer on `wd-256`.

## The change asked for

The new loop is called for every command and returns at once if its run is over 32. Asking first, `if cmds[ci] >> 23 <= 32`, at both calls, avoids that. I tried it on a copy, over one copy of 0.1.8, 30 mirrored rounds:

| file, `stream` | build | #119 | with the guard |
|---|---|---|---|
| runs of 33 to 36 | own | 1.054 [1.031, 1.079] | 1.007 [0.986, 1.028] |
| runs of 33 to 36 | ordinary | 1.060 [1.019, 1.103] | 1.000 [0.965, 1.037] |
| runs of 40 | own | 1.042 [1.018, 1.066] | 0.976 [0.956, 0.997] |
| runs of 40 | ordinary | 1.015 [0.991, 1.040] | 0.992 [0.967, 1.018] |
| `wd-256` | own | 0.924 [0.905, 0.943] | 0.929 [0.904, 0.954] |
| `wd-256` | ordinary | 0.963 [0.938, 0.989] | 0.939 [0.908, 0.970] |

The loss goes and the gain stays. With the guard the crate's 46 unit tests pass, and another 800,000 made-up streams agree with 0.1.8.

## For the i9

- Both builds, with `wd-256` streaming as the gain and a long-run file among the cells that may not lose.
- **If only the guard and its comments change,** the new head needs its diff looked at and no second review.

**Not checked:** other processors, a real file with mostly long runs, the address-space limits (the author's 352 decodes were read, not run again), and anything on the i9.
