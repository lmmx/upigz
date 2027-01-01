# Review of PR 107: the command's input, read on several threads

**1 January 2027 · Independent review of `871822630b7ba1dff0210e4d391f47cddcef0545`, by a session that didn't write it. PROCEED WITH ONE CHANGE.**
[Scripts](cli-input-review/). `R` in them is 0.1.6's source and `Q` is this head.

## The change needed

**A file that is opened part of the way in is read from its start.** On macOS and the BSDs, opening `/dev/stdin` or `/dev/fd/N` gives a duplicate that
shares the position of the one already open. 0.1.6 reads on from there. This head reads by offset, from 0, so
`(head -c 8 >/dev/null; upigz /dev/stdin) < file` decodes other bytes. With `open` made to behave that way on Linux, 0.1.6 decodes a 17 MB file
that follows 8 other bytes, and this head says "bad gzip magic". If what was skipped is itself a whole member, it would be decoded again, with exit status 0.
It wasn't run on a Mac; we do ship wheels for it. The repair is to read in pieces only if the file's position is 0 (`stream_position`), with a test that passes a file already moved on.

## What held

| Tried | Result |
|---|---|
| 4 files at 2, 4 and 20 workers, with reads by offset that come short, are interrupted, fail once, or end early | 60 runs, all as 0.1.6 |
| Standard input, pipes, `/dev/stdin`, process substitution, the same file twice | 24 runs, all as 0.1.6 |
| The file gains a member in the middle of the read | The whole new file is decoded |
| The file is cut in the middle of the read | 0.1.6's error |
| Address-space limits from 60 to 1,000 MiB, seeming 20 processors, and 64 KiB members, two files in turn and one chunk among the cases | 384 launches of each, none failed or aborted |
| `Decoder::open` then `decode`, 64 KiB members, 200 to 800 MiB | All decode, as after `Input::open` |
| The crate's tests and clippy | Pass |

On damaged files the command may write more or less before the same error, run to run. 0.1.6 does too (17 launches of 200 wrote something, against 1 of 200 here).

**By reading:** each piece belongs to one thread, the buffer is given back before the old read starts, so a fallback doesn't hold two, and threads start only through
`on_threads`, and so `room.rs`. A file that changes without changing its size can be torn, as it could before.

## Timings

24 pairs, command, file in the cache, ratio to 0.1.6's source.

| | Here | The author's |
|---|---|---|
| Wikidata, 4 workers | 0.889 [0.851, 0.929] | 0.883 |
| Silesia, 4 | 0.899 [0.864, 0.934] | 0.906 |
| Wikidata, 2 | 0.966 [0.916, 1.018] | 0.968 |
| Wikidata, 1 | 0.997 [0.994, 1.000] | 0.994 |
| 64 KiB members, 4 | 1.028 [0.968, 1.091] | 0.959 |

The gain at 4 workers reproduces, at the same peak memory. The one for 64 KiB members doesn't, on another file of them, and shouldn't be claimed.

## Still open, and no reason to hold the source

- The limit of 8 readers, and the forecast for the i9, are the i9's to settle.
- A file that isn't in the cache is known to lose 1 to 3% on a fast disk. A slow disk is untested, and the release notes should say so.
- GitHub reports a conflict with master, in the journal's index, and no checks have run on this head.

This covers the exact head above. The repair needs only its own delta reviewed.

## The repair: PROCEED at `77a5b6903f5bee9c8271d5ac79c4f721b071b50a`

Only the change to `src` since `87182263` was reviewed. Pieces are now read only from a file at its start, and the file is then moved to its end, as one
read would leave it. If that move fails, the one read is used.

With `/dev/stdin` made to share its position, this head now does as 0.1.6 does in four cases: a member already read by something else, the rest left to
`cat`, the file named twice, and one worker. The 84 runs and the 768 launches above were repeated with no difference and no failure, and the crate's tests
and clippy pass. Still not run on a Mac.

What remains is the i9's.
