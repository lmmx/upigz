# The command's input: read it on several threads

**1 January 2027 · A library change, measured on a 4-vCPU cloud machine. It qualifies nothing.**
[The rule and the forecast](https://github.com/lmmx/upigz/pull/2#issuecomment-8281984214) were posted before any code.
[Scripts and every result](../../../research/cli_input/README.md).

## Verdict

**It goes forward, for after 0.1.7.** With the file in the cache, the command on 4 workers takes 0.883
[0.851, 0.916] of 0.1.6's time on Wikidata and 0.906 [0.888, 0.924] on Silesia, at the same peak memory. The rule
asked for 0.95. The i9 hasn't run it.

## What it does

[The diagnosis](https://github.com/lmmx/upigz/blob/05b811bd/research/cli_delivery/README.md) stands: most of what the
command adds to the library's time is one thread reading the whole file before decoding starts. That time goes on
the buffer more than on the file, because the system zeroes each new page and then copies over it.

So the decoder's threads each read their own 1 MiB pieces into their own parts of the same buffer. The decoder is then given exactly the
bytes it has always been given, and isn't changed.

| Fault of the bounded input (`05b811bd`) | Here |
|---|---|
| Output written twice when a block outgrows the buffer | There is no buffer to outgrow: the whole file is there |
| Zeros read as data past the buffer's end | The padding follows the file's last byte, as before |
| 64 KiB members take 2.2 times as long, from reading the same bytes again | Each byte is read once. No loss was found: 0.959 [0.955, 0.964] here, 1.028 [0.968, 1.091] in the review, so no gain is claimed |
| PR 98's aborts return | The threads start through `room.rs`: 80 of 80 launches decode, as in 0.1.6 |

A piece that is short or fails, or a file that has grown, sends it back to the old read from the start, so an error is the old read's error.
Files under 4 MiB, standard input, pipes, one worker and systems other than Unix keep the old read.

It adds one method, `Decoder::open`. `Input::open` still reads on one thread.

A file that is opened part of the way in, as `/dev/stdin` can be on macOS and the BSDs, keeps the old read too.

## The review, and what it changed

[An independent review](cli-input-review.md) of `87182263` reproduced the gain at 4 workers, 0.889 on Wikidata and 0.899 on Silesia, and found one
fault. On macOS and the BSDs, opening `/dev/stdin` shares the position of what is already open. The old read goes on from
there, and that head started again from the file's first byte. Now only a file that is at its start is read in pieces. It is also left at its end, as
the old read leaves it, so that whatever reads next from the same place finds nothing twice. A test covers both, by moving a file on and
by sharing its position. It hasn't been run on a Mac.

## Forecast and result

Ratios of the command's wall time.

| | Forecast | Measured |
|---|---|---|
| Wikidata, 4 workers | 0.92 | 0.883 [0.851, 0.916] |
| Silesia, 4 | 0.90 | 0.906 [0.888, 0.924] |
| Wikidata, 2 | 0.97 | 0.968 [0.949, 0.988] |
| Silesia, 2 | 0.96 | 0.943 [0.912, 0.976] |
| Silesia, 10 (sharing 4 processors) | 0.93 | 0.948 [0.924, 0.972] |

For the i9 on 10 workers the forecast is 0.78 on Silesia and 0.77 on Wikidata, if memory limits the read there to 3 to
5 ms. That, and the limit of 8 reading threads, are guesses until it runs.

## What it costs

**A file that isn't in the cache can be read more slowly.** Threads at different places in a file spoil the system's reading ahead. The first
version took 1.035 [1.024, 1.047] of the time on Silesia. Now, once most pieces come slowly, one is read at a time, in
order: 1.026 [1.011, 1.040] on Silesia and 1.011 [0.997, 1.026] on Wikidata. This machine's disk gives about 2.6 GB/s. A
slower one, and a spinning one above all, hasn't been tried.

**It saves no memory.** The whole compressed file is still held.

## Rejected first: decoding in windows

Decoding one window while the next is read would hide the read and bound the memory. But each window ends with workers
waiting for its last chunk. With the whole file already in memory, 4 workers on 1 MiB chunks lost 7 to 19 ms to those waits, and the read
they would hide is 11 to 19 ms. It was stopped there.

**The constraint that leaves:** input can be bounded only inside one run of the pipeline, with chunk starts found as the data arrives.
Finding overlapped with decoding is the scaling branch's mechanism. Once it is on 0.1.6's source, each chunk could carry its own
piece of input. That would also remove the page faults that this change only shares out.

## Limits

One shared virtual machine. Nothing was run on ARM, Windows or macOS, where it was only compiled. The base is 0.1.6's
merged source, `8e0b991e`. The crate since published (SHA-256 `df442cc0bda43ff5fde38fe1604db75a95425232caf95863a9c192aae2febacb`) has the same source, tests,
lock file and manifest.
