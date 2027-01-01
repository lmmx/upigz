# Review of PR 110: two workers, one of them in front

**1 January 2027 · Independent review of `469b1d43b9808ff0cdd46771722a9b8967de2b54`, by a session that didn't write it. PROCEED WITH ONE CHANGE.**
The output and errors are right everywhere tried. On some ordinary files the second worker stops helping for the rest of the decode, and they then take longer than with 0.1.6.
[Scripts](low-worker-review/). Base: 0.1.6's source, `8e0b991e`.

## The change needed

**The helper can take a start that the front has already passed, and then it never takes another.**

1. The front passes two or more starts in a row that were false. `lead` drops the helper's jobs for them, but leaves `State::front` at the last true start.
2. `claim` counts from `front`, so the helper may take one of the passed starts again, if it is free before the front reaches a true start.
3. Nothing removes that job. The front looks only at the first job, whose `k` never matches again, and `claim` returns None while a job it can't place is in the list.

False starts in a row are ordinary: a `.gz`, `.zip` or `.png` inside a tar has real block starts in it, stored or nearly so by the outer compressor.

| | |
|---|---|
| 40 files of text, 1 to 8 MiB of a `.gz`, then text; three decodes each | The helper stopped for good in 34 of 120 |
| One such file, all of wd-256 after it: chunks replayed | 0 of 45 |
| Its time over 0.1.6's, 2 workers, 12 pairs | **1.085 [1.047, 1.124]** |
| The same with the repair below | 0.801 [0.774, 0.829] |
| wd-256 with the repair | 0.875 [0.857, 0.893], against 0.884 [0.865, 0.905] without |

It depends on timing, so a file can be fast on one run and slow on another. [The repair tried](low-worker-review/suggested.patch) sets `front` to `k - 1` and
`replaying` to false where the passed jobs are dropped. It needs a test that doesn't depend on timing: for example, that after passed starts `claim` never returns one below the front.

## What held

| Tried | Result |
|---|---|
| 5,899 random files, half damaged, with pieces of `.gz` inside them, by the author's program with overflow and debug checks on | 0.1.6's output and errors |
| A writer that fails or panics at a random byte, 2 and 4 workers, 4 chunk sizes: 2,583 times | Its own error, the right bytes before it, no hang, and the decoder good afterwards |
| Address-space limits from 4 to 330 MiB in steps of 2 or 4, three files, streaming and whole output, 2 and 4 workers, two decodes each | 956 cells, each with 0.1.6's result |
| 900 MiB of zeros | The same peak memory: 13 MiB streaming, 903 whole |
| A last member far shorter than the output, so that the `FULL` fallback runs | Right, and no slower |

The limits sweep covers the edge where there is room for one more thread, from about 197 MiB plus what is already held.

**By reading:**
- **The lock.** Each wait is under the one lock and in a loop, and whatever it waits for is notified. Either thread's end, a panic included, is seen by the other. A writer that fails can wait for the helper's current chunk, as in 0.1.6.
- **`skip` and `cut_last_window`.** Each place is at least 96 KiB, so the cut match starts inside it. The CRCs are joined in output order.
- **`FULL`.** An error leaves `carry` and `o` at the last whole chunk, so the second attempt starts from a true state. The first thread's room is given back before more is asked for.
- **`first_error`** reads the failed chunk once more, on the error path only.
- **Threads** start only through `room.rs`.

## Timings

20 pairs, the command, ratio to 0.1.6's source.

| | Here |
|---|---|
| Silesia, 2 workers | 0.851 [0.831, 0.871] |
| wd-256, 2 (12 pairs) | 0.884 [0.865, 0.905], and 0.916 [0.876, 0.958] in a second run |
| wd-256, 4 (12 pairs), a route that isn't changed | 1.009 [0.999, 1.019] |
| 64 KiB members, 2 | 0.999 [0.995, 1.002] |
| 64 KiB members, 1 | 0.998 [0.996, 1.001] |
| 1 MiB members, 2 | 0.992 [0.988, 0.996] |

**The missed limit** stays on record as a miss: 1.003 [0.975, 1.032] against 1.03. It is proportionate to go to the i9 with it. The new code isn't reached by those
members, and this separate measurement is eight times as narrow and centred on no change. The i9 run should keep the cell.

## With PR 107

They conflict in one place, the list of modules in `mod.rs`: keep both `mod lead;` and `mod load;`. So combined, at `77a5b690`, the crate's tests pass and the
gains add up. The command on 2 workers takes 0.862 [0.843, 0.881] on wd-256 and 0.835 [0.828, 0.841] on Silesia, against 0.916 and 0.871 for this PR alone in the same run.

## Limits

One shared 4-CPU virtual machine. Nothing was run on ARM, Windows or macOS. Whole output was checked for exactness and memory, and not timed again.
This covers the exact head above. The repair needs only its own delta reviewed.

## The repair, at `71293b49`: PROCEED

The only change to the source since `469b1d43` is `State::pass` and its test, in `lead.rs`.

| | Before | Repaired |
|---|---|---|
| The helper stopped for good, on the file with false starts | 34 of 120 launches | 0 of 120 |
| That file's time on 2 workers, over 0.1.6's | 1.085 | 0.800 [0.758, 0.845] |
| wd-256's time on 2 workers, over 0.1.6's | 0.884 and 0.916 | 0.849 [0.808, 0.892] |

12 pairs for the new times. 3,005 more damaged or random files gave 0.1.6's errors, and all 271 failing or panicking writers ended as they should. The crate's tests and clippy
were run on this head only as part of the combined source for the release after 0.1.7, where they pass.
