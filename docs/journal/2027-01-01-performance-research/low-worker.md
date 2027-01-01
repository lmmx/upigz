# Two workers, after 0.1.6

**1 January 2027 · A rewrite of the low-worker hybrid takes 13 to 17% less time than 0.1.6 on 2 workers, on a cloud machine. The 64 KiB member loss is gone.
Reviewed, with one repair made; it qualifies nothing.**
Posted before the data: [the rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8281920050), and [the last arm with its forecast](https://github.com/lmmx/upigz/pull/2#issuecomment-8282058303).
[Scripts and every result](low-worker/README.md).

**Base.** 0.1.6, `8e0b991e`, whose `src` is the published crate's. `precode_complete` is left as it was there: the faster one is 0.1.7's.

## What changed from the hybrid

The idea of `3a70a24c` is kept: with two workers, the calling thread decodes directly at the front, which costs about half of what two passes do, while one helper runs first passes further on.
Moved as it was, it is 2,113 added lines: a second copy of each pipeline. Its waves of 3 and 2 chunks make the threads wait for each other.

`src/decode/lead.rs` has no waves. When the helper is free it takes the first chunk that it can have ready before the front gets there, and the front
replays that chunk or decodes the next one. Streaming and whole output share it, and the change adds about 870 lines, tests included.

- **Streaming** holds no chunk's output, so it needs less memory than 0.1.6.
- **Whole output:** at a chunk that the helper has decoded, the front takes its last 32 KiB and goes on, and the helper writes the rest in place.
- **If the helper can't start, finds no memory or fails on a chunk,** the calling thread decodes it.

## Result

Ratio of time to 0.1.6's on 2 workers, 95% interval. Below 1 is faster. Streaming has 100 pairs and whole output 80, counts fixed before the run.

| | Forecast | The crate's own build | On top of 0.1.7, as a dependency | Peak memory, MiB |
|---|---|---|---|---|
| wd-256, streaming | 0.86 to 0.91 | 0.867 [0.843, 0.892] | 0.820 [0.766, 0.878] | 54 to 46 |
| Silesia, streaming | 0.74 to 0.80 | **0.840 [0.821, 0.860], missed** | 0.781 [0.742, 0.823] | 86 to 75 |
| wd-256, whole output | 0.80 to 0.88 | 0.841 [0.825, 0.856] | 0.832 [0.785, 0.880] | 302 to 302 |
| Silesia, whole output | 0.84 to 0.90 | 0.830 [0.811, 0.849] | 0.753 [0.706, 0.804] | 278 to 277 |

The third column is 0.1.7's source (`5aa765fd`) with and without this, 20 pairs, so 0.1.7's own gain isn't counted in it.

Against the hybrid moved as it was, streaming takes 0.894 [0.859, 0.930] of the time on wd-256 and 0.958 [0.926, 0.990] on Silesia. That was this design's first form, which streams the same way.

**Against the rule**

| | Verdict |
|---|---|
| 1. No new wrong output, error or abort | Pass |
| 2. Streaming wholly below 0.95 on wd-256 and 0.90 on Silesia; whole output below 0.95 on wd-256 | Pass. An earlier run of 24 pairs missed on Silesia, [0.833, 0.920] |
| 3. 64 KiB members wholly below 1.03 | 1 worker passes, 0.999 [0.976, 1.024]. **2 workers miss by 0.002,** 1.003 [0.975, 1.032] |
| 3. 1 and 8 MiB members wholly below 1.05 | Pass for streaming: 1.004 [0.982, 1.027] and 0.929 [0.885, 0.976]. Whole output of 1 MiB members passes at 100 pairs, 1.012 [0.992, 1.032], after 1.079 [1.037, 1.122] at 40 |
| 4. Peak memory at most 1.02 | Pass |
| 5. 1, 3 and 4 workers on 0.1.6's route | Pass, with the exception below |

**The 64 KiB loss** was 1.365 at the hybrid's own head. It came from the old base's slow start to each member, which 0.1.6 repaired, and not from the hybrid. Such a member is one
chunk and never reaches the new code: on 2 workers both versions run 172.8 million instructions, 0.007% apart. The miss by 0.002 is read as noise, and the i9 run should have this cell.

**The exception:** streaming on 3 or more workers where a limit on address space leaves room for only one more thread. It used to decode on one thread, and now uses both.

## Exactness

- The crate's tests pass, and the parity tests again with overflow checks on.
- 12,155 random files, half of them damaged, give 0.1.6's output and errors, through both calls. So do the released transcript's 22,896 refused calls.
- **One fault found and repaired on the way.** Decoding directly can meet "distance too far back" before an error that 0.1.6 would report first. 6 of 4,179 files differed.
  After an error, the chunk's first pass is now run again to find which comes first.
- In damaged files a writer may get more or fewer bytes before the error than from 0.1.6, as between 0.1.5 and 0.1.6.
- 144 launches under memory limits: 126 decode and 18 are refused cleanly, the same as 0.1.6.

## After the review

[The review](low-worker-review.md) of `469b1d43` asked for one change. After several false starts in a row the helper could take a start that the front had already passed, and
then took no more chunks in that stretch. A `.gz` inside a tar is enough to cause it, and one such file took 1.085 of 0.1.6's time.

Passing a start now moves the front with it (`State::pass`), and a test that doesn't depend on timing fails without that line. The output was never wrong.

- Text with 8 MiB of a `.gz` inside it, streaming, 20 pairs: 0.789 [0.745, 0.836] of 0.1.6's time, from 0.874 [0.815, 0.937] before the repair.
- wd-256 and Silesia streaming, 20 pairs: 0.854 [0.805, 0.906] and 0.859 [0.839, 0.879].
- The crate's tests pass, and 2,339 more random files, some with pieces of `.gz` in them, give 0.1.6's output and errors.

## Constraints for what comes next

- **A wave barrier costs 4 to 11% at two workers.** Choosing each chunk as the helper comes free removes it.
- **Whoever first writes a page of output pays for it.** With every replay on the calling thread, whole output on wd-256 gained nothing (0.998). Handing the replays over gave 16%.
- **Files of members under 1 MiB still gain nothing from a second worker.** Each is one chunk, decoded alone. That is a different mechanism, decoding members side by side, and isn't priced here.
- 3 workers aren't covered. The hybrid's gain there was 5% in one whole-output cell and nothing in streaming.

## Next

1. Review of the repair alone.
2. After 0.1.7 is published: move onto its source, which merges without a conflict, and share one i9 run with #106 and #107, with the 64 KiB members in it.
3. It also merges without a conflict with the change to high worker counts (#106). The command's own file reader (#107) conflicts in one line of `mod.rs`: keep both modules.
