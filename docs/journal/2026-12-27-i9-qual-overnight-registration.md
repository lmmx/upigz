# The overnight i9 qualification of M3a (registration, 2026-12-27)

Registered before any of its data. It is a new experiment with its own attempt. It does not
re-judge the first screen, whose verdict stands: **INVALID**, attempt `20261227T002842Z` at
`e08462a3329c58fd990bb732e7fdf8f2e9980b5c`, evidence commit
`3a53669aa42ea799c36e15e253e53deb7fa20e55`. The rule below does not move once data exists
(RULES C2). Louis authorised one attempt on 27 December 2026.

- **Candidate:** `m3a_lin_composed` at `ce34024c93dd55e741837eebf7268f596785c3df`, as before. The
  harness, its timed regions and its allocation boundaries are byte for byte the same.
- **Recipe:** `bench-i9-qual-overnight` (`.just/i9-qual-overnight.just`), run unattended by the
  shared workstation runner. It refuses to run unless the files named in
  `bench/i9-qual-overnight.frozen` match their digests.
- **Attempts:** one, spent once the first epoch starts. Whatever it gives is recorded, and it is
  not re-run to pass.
- **Slot:** about 3 hours; the recipe stops at 6.

## What the first screen showed

It was judged on 11 rounds of single decodes. All 545 adversarial checks passed, all output was
exact, and 6 of 16 streaming and 14 of 64 fresh A/A cells failed. From its raw rounds:

- **The noise follows M3a.** Streaming at 10 threads, in the same shuffled rounds, the coefficient
  of variation of single decodes was 4 to 9% in the three identical M3a arms on `wd-64`, `binary`
  and `source`, against 0.5 to 1.0% for M1 and 1.0 to 3.1% for M0. On `wd-256` it was 1.6, 2.2 and
  6.1% for M3a, against 2.0 and 0.5%.
- **On `wd-64`, fresh output, it is a slow tail.** With `calloc_4k` at 10 and 20 threads, about
  two thirds of the decodes lie within 4% of the median. Of the rest, 12 of 33 and 7 of 33 are 8 to
  28% above it. M1's slowest, on the same ten chunks, is 1% above its median. The slow ones come in
  early and late rounds and after different arms, and all have the same page-fault count.
  `madv_hugepage` shows a similar tail.
- **In streaming some of it is warm-up.** M3a's buffers go on growing for several rounds, because
  each decode hands them to different chunks. Summed over the four corpora at 20 threads, an M3a
  arm takes 46,000 to 68,000 page faults in round 0, about 20,000 in round 1 and still thousands in
  round 5. M0 takes 232,000 in round 0 and under 20 a round after it. On `wd-64` at 10 threads the
  four slowest decodes are in rounds 1 and 2.
- **No sign of bias.** The A/A means differ by up to 6%, but every one of the 80 intervals
  includes 1.

**What is not known** is why. The code offers two candidates, which the diagnostics below separate.
Threads are not pinned, so two of M3a's workers can share a core, and its 192 KiB ring for each
worker nearly fills the 256 KiB L2 cache that they then share. And `wd-64` is only ten chunks, so
one slow chunk delays the whole decode.

So more repetition alone would answer "is the mean different" and bury the variability. This run
measures both, and reports them apart.

## The decision it settles (PERFORMANCE-POLICY §4a)

| outcome | what follows |
|---|---|
| valid, Track B passes, M3a not variable | the full adoption run (Phase 2 of the plan) is registered on its own |
| valid, Track B passes, M3a variable | the mean gain is established; the variability is a finding against the decoder, and Phase 2 waits until it is explained or accepted by Louis |
| valid, Track B does not pass | no adoption run |
| INVALID | nothing is concluded about speed, and there is no further attempt under this registration |

- **Why each condition:** they are the first screen's, unchanged, so that the question is the same.
  The variability appears at 10 and 20 threads, and 1 and 4 are where it does not.
- **Why cheaper evidence won't do:** the first screen is the cheaper evidence. CI and the cloud
  machines have too few cores to show the effect.
- W5's screen and the CFAR calibration are separate later decisions. Nothing here bears on them.

## What runs

- **Unchanged:** the four corpora and chunk sizes, at their pinned digests; 1, 4, 10 and 20
  threads; the six arms; Track B streaming (`call_ms`) and Track A fresh output (`call_ms` and
  `drop_inc_ms`, under `calloc_4k` and `madv_hugepage`); threads left to the scheduler.
  `map_hugetlb` is left out: this machine reserves no huge pages, and the first screen skipped it.
- **Epochs.** The harness is started 288 times: 36 epochs, each one start for each track and thread
  count, in an order shuffled by epoch. So each comparison is spread over the whole run, and
  differences between starts (where buffers land in memory) are sampled and not mistaken for a
  difference between arms.
- **Rounds in each start:** 4 timed at 1 thread, 12 at 4, 36 at 10 and 36 at 20. Round 0 is
  dropped, as before. That gives 144, 432, 1,296 and 1,296 timed decodes for each arm in each cell.
- **A sample** is one arm's arithmetic mean over one start's timed rounds: the time to decode the
  file that many times, slow decodes included. It replaces the first screen's single decode, whose
  few milliseconds on `source` and `binary` were the weakest measurements. No decode is dropped.
- **What that changes in the claim.** The gate's limits are the same, but passing it now says that
  identical arms' long-run means agree within 5%, not that single decodes do. That is the reason
  variability is judged separately below. The intervals are also narrower, so a smaller Wikidata
  loss counts as beyond noise. And the mix of rounds differs: with 36 timed rounds a start in place
  of 11, M3a's slow first rounds weigh less at 10 and 20 threads, which favours it slightly, and
  with 4 at 1 thread they weigh more.
- **Order.** Each round decodes all six arms, so A/A and A/B pairs are interleaved. The harness's
  shuffle has a fixed seed, so repeated starts would replay one sequence. The arms' starting order
  therefore follows a Latin square over each six epochs, which puts every arm in every place of
  every round equally often (`bench/test_i9_qual_overnight.py`). Corpus and backing order rotate.

## The repetition budget

Fixed from the first screen's data alone, with `bench/i9_qual_overnight.py power`. It takes the
standard deviation of all 33 timed M3a decodes of each cell, slow ones included, draws each epoch's
mean from the normal limit that implies, and applies the unchanged gate to 36 samples. One start could not show how much starts differ, so a random offset for each arm in
each epoch is assumed.

| spread of single decodes | assumed spread between starts | runs with every A/A cell inside the gate |
|---|---:|---:|
| as measured | 0 | 100% |
| as measured | 2% | 100% |
| 1.5 times as measured | 2% | 100% |
| 1.5 times as measured | 3% | 100% |
| 2 times as measured | 3% | 94% |
| as measured | 4% | 89% |
| as measured | 5% | 21% |

So the run can still come back INVALID if identical arms differ by 4% or more from one start to the
next, for instance if an arm kept one speed for a whole start. The first screen argues against that,
because its slow decodes are mixed in with fast ones, but one start can't rule it out. The report
gives each arm's spread between starts beside what single decodes alone would produce, so such a
failure would be recognised as the decoder's. A lasting bias between two identical arms would still
fail the gate, as it should.

## The rule

1. **Validity.** All of these, or the run is INVALID:
   - every A/A pair's 95% interval, in every cell of both tracks, lies inside [0.95, 1.05];
   - every timed decode succeeds at the right length, and no cell is missing;
   - **outside load:** CPU time used by anything but the harness averages at most 1 of the 20
     CPUs, and exceeds 2 in at most 10% of the starts;
   - **clock:** cycles over task time is within 10% of its median for that track and thread count
     in at least 90% of the starts. A start whose clock was not counted is not within it.
2. **Each track's verdict** is `analyze_qual.py`'s, and **Track B's pass** is
   `bench/i9_qual_verdict.py`'s. Both files are unchanged: a gain on Wikidata beyond noise, no
   Wikidata loss beyond noise, the 5% and 10% limits on secondary losses, and the 2x rule.
3. **Track A** is reported by backing. As before, `madv_hugepage` is unsuitable as a default if
   a cell's slowest timed decode is over 1.5 times its fastest. With 100 times the decodes that is
   a stricter test than it was, so the quantiles are given beside it.
4. **Memory** is not judged, as before.

Before each epoch the recipe waits for outside load to fall below half a CPU, for up to 30 minutes
in the whole run. It never repeats or drops a start. Temperatures and throttle counts are
recorded, and count through the clock rule. The analyzer's t value for 36 samples is an
approximation 0.1% below the exact one; it is left as it is.

## The decoder's variability

Reported for every cell and arm, on single decodes: mean, standard deviation, the 5th, 25th, 50th,
75th, 90th, 95th and 99th percentiles, the slowest, the share over 1.15 times the median, and the
mean time by round since the start.

**M3a is variable in a cell** if its three arms' pooled 95th percentile is at least 10% above their
median, and that excess is at least twice the larger of M1's and M0's. The rule is applied twice: to
timed rounds 1 to 11 of each start, which are the rounds the first screen had, and to all of them,
because 36 rounds could dilute a slow start-up out of sight. The variability **persists** if either
finds any cell variable by `call_ms`, and both counts are given. For comparison, the first screen's
data has 9 variable cells of 48: 5 streaming and 4 fresh. The rounds after the 11th are listed too,
as the steady state. This never changes the verdict above, in either direction. It
is stated beside it, as a finding about the decoder.

**Diagnostics,** after the last epoch, are no part of the verdict: 4 interleaved passes of 40
timed rounds over all four corpora, both tracks (`calloc_4k`), at
- 10 and 20 threads as above;
- 10 threads with one CPU for each core (`taskset`). If a cell's excess at 10 threads falls below
  half, workers sharing a core are supported as the cause there;
- 10 and 20 threads with chunks a quarter the size. If the excess falls below half, too few chunks
  is supported as the reason one slow chunk shows.

The report works this out for each cell; one whose default excess is under 10% says nothing about
the cause. If neither falls, the cause stays unknown and is reported so. If the diagnostics stop
early, the verdict stands and the outcome line says so: a decode that fails there is a correctness
finding about the decoder.

## Throughput

Decoded bytes over mean time, for every arm, corpus, thread count and backing. Streaming, fresh
`call_ms` and fresh `drop_inc_ms` have separate tables, and nothing averages them.
