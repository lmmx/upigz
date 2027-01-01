# Review of the candidates for after 0.1.6

**1 January 2027 · Independent review of four branches, on a 4-vCPU cloud machine. It qualifies nothing.**
[The rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8281081859) was posted before the timings.
[Scripts and every result](../../../research/candidate_review/README.md).

## Decision

| Order | Change | Verdict |
|---|---|---|
| 1 | A2: fixed-width match copies (`cddba8a6`, `replay.rs`) | **Take for 0.1.7.** Its HOLD is cleared |
| 1 | The block finder's branchless check alone, out of AB2 (`8665c737`, `lut.rs`) | **Take for 0.1.7,** with A2 |
| 2 | The low-worker hybrid (`3a70a24c`) | **Port** to 0.1.6's repaired decoder, then time again |
| 3 | The rest of AB2: one thread fewer, and finding overlapped with decoding | **Rebase** on PR 98; the i9 decides |
| 4 | Bounded file input for the command (`05b811bd`) | **Stop at this head: it writes wrong output.** Repair, then review again |

The first two change one small function each. They merge cleanly with 0.1.6's source (`7163d2e9`), and the
combination passes the crate's tests. Nothing goes on the i9 before 0.1.6 is published.

## What was found

Ratios are of time, so below 1 is faster. Intervals are 95%, from 12 pairs unless said.

**A2 reproduces.** Built as an ordinary dependency on 4 workers, streaming takes 0.795 [0.758, 0.835] of
0.1.5's time on Wikidata and 0.751 [0.744, 0.758] on Silesia. On 0.1.6's source it is 0.781 and 0.736, and one
worker on Silesia loses 1.2%. The cell that held it, the v3 command on Silesia, is noise: the two commands'
machine code is identical, and 40 new pairs give 0.991 [0.967, 1.016]. **The i9 recipe builds with the
crate's own profile, where A2 changes nothing,** so its run needs an arm built as a dependency.

**Most of AB2's gain on Silesia is one function.** `precode_complete` alone gives 0.933 on 4 workers and 0.849 on
10. All of AB2 gives 0.934 and 0.822. What the rest adds is Wikidata on 10 workers, 0.941 [0.919, 0.964]
against 0.977 [0.951, 1.004] for the function alone, and whatever the i9 shows at 20, which this machine
can't. The new check accepts the same headers: both compute whether the code lengths' Kraft sum is exactly 1.

**The low-worker hybrid reproduces at 2 workers,** and against 0.1.6's source: 0.932 on Wikidata, 0.797 on
Silesia, and 0.861 for Wikidata's whole output, which was the noisy cell. At this head 64 KiB members take
1.365 of 0.1.5's time, on 1 worker as on 2. That is the fault of `8010a06f` that PR 100 repaired, so the
port should remove it. That is not yet measured.

**The bounded file input has three faults that its checks missed.** On 4 workers it is faster, 0.90 on both files, with
34 and 60 MiB less memory.

1. **Silent wrong output.** When a later member has a block longer than the buffer, the decoder writes part of
   it, fails, reads more and starts again from the top, writing that part twice. A valid zopfli file came out
   as 6.3 MB in place of 3.0, with exit status 0.
2. **Valid files refused.** A stored block may be read up to 16 bytes past the buffer's end, where there are zeros and
   not the file's next bytes. A 28.6 MB libdeflate file fails its CRC on 10 and 20 workers at the default options.
3. **BGZF-size members take 2.2 times as long.** Each one reads over 1 MiB again: 3.9 GB read for a 33 MB file.

A 53-line patch repairs the first two, and 1,380 random files then agree with 0.1.5. It needs its own review.
The third is open.

**Where they collide**
- **PR 98 and the file input merge without a conflict, and the merge undoes PR 98 for the command.** The new
  file starts its own threads and never asks for room. Under address-space limits, 96 launches of 0.1.6's
  source all decoded; with the file input merged, 17 gave an error and 2 aborted.
- AB2 conflicts with 0.1.6 in `stream.rs` and `fresh.rs`, and the low-worker branch in `stream.rs`. Both must start threads
  through `room.rs`.
- AB2 and the low-worker branch rewrite `precode_complete` the same way. Taking it first removes that conflict.
- The file input is a second copy of the streaming pipeline, so it comes after the pipeline settles.

## Readbacks of the complementary studies

- **Silesia command delivery** · `research/0-1-5-cli-delivery` at `05b811bd`, from 0.1.5. Its forecast and its
  passing verdict stand as its record. This review ends that head under rule 1.
- **High-thread scaling** · `research/0-1-5-scaling-account` at `8665c737`, from 0.1.5. By its own verdict it
  misses 10% at Wikidata's peak (forecast 3.6 to 5.1% over 19 workers). It clears 10% on Silesia here on 10 workers.
  8 MiB members on 10 workers take 0.625 of the time for 1.48 times the CPU.
- **Low-worker follow-up** · `research/low-worker-decoder` at `3a70a24c`, from `8010a06f`. Its forecast for
  streaming at 2 workers was missed (0.80 to 0.88 and 0.68 to 0.78, against 0.93 and 0.82 here).
- **Parallel first pass** · `research/015-parallel-front` at `7f82fe84`, from 0.1.5. **Closed as negative** by its
  own rule at 60 minutes: the best of its two frozen sources gained 6.6% on Wikidata streaming with 16 workers, and the
  rule asked for 10. On one damaged input both also differ in keeping an 8.5 MB buffer. Not re-run here, and not to be reopened without new evidence.

## Limits

One shared virtual machine with 4 processors, so 10 and 20 workers share them. Nothing was run on ARM,
Windows or macOS. The i9 is the judge of any default or published speed.
