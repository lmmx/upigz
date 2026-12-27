# A physical benchmark for upigz, by mibz2's method (2026-12-27)

Louis asked for mibz2's approach to physical benchmarking in place of a separate approximation. This
records what was taken from it, which failure each part answers, what an upigz comparison now
means, and how its size was fixed. The machinery is `bench/physical/`, the first use of it is
[registered here](2026-12-27-i9-physical-registration.md), and mibz2 is cited at
`e332590763d5760baada98188a9f3f83b0f0150c`, the head of its #4111. No i9 time was used.

## What each safeguard answers

| safeguard | the failure behind it |
|---|---|
| a fresh process for every sample | In mibz2, 26 one-thread runs of one program differed by up to 6.9% in cycles per instruction at full clock, by where its pages landed. The first upigz screen ran every arm in one process, so it sampled one placement once. |
| every arm in every place, reversed every other cycle | mibz2's CI bench always ran the head arm first in round 0, without a warm-up: that round read 1.06, and biased a 10-round mean by 0.6%. |
| intervals over whole cycles | Within a cycle an arm's place and its time are tied. A cycle averages that out, so cycles are the exchangeable unit. |
| two layouts, `D` and `J` | A 1 KB change left none of mibz2's 327 functions at its old 64-byte alignment. One build can't separate a mechanism from a placement. On its i9 the aligned build alone was 3% off on pinned one-thread Wikidata. `J` is a probe of that, not a build to ship. |
| a 2 s pause between batches, never a short one | After 0.2 s idle, 13 of 13 six-thread runs were at a low clock. After 0 s or 2 s, none of 48 was. |
| every CPU spins for 100 ms before each process | At 10 workers the low clock appeared in 90% of runs after 0.2 s idle and 40% after 1 s, and in none after the spin. |
| one cell for each batch, its first round discarded | With no pause and thread counts interleaved, mibz2's pairs spread up to four times wider. |
| samples checked against the registered order, by mibz2's own `verify_grid` | Runs voided by unknown arms, a changed quota record and a missing field, each found only after the machine time was spent. |
| exactness before any time, then a hash on every process | A wrong decoder can be fast. |
| A/A in every cell, both layouts | mibz2's `column-direct` read 1.10 [0.68, 1.79] on five pairs of one program. |
| threads placed by the scheduler | Pinning six workers to six cores cost 17%, because eight threads were active. A pinned result doesn't stand for the shipped one. |
| the number of batches fixed first, from earlier raw data | upigz's first screen judged ±5% on 11 rounds of 3 to 15 ms decodes, and 20 of its 80 A/A cells failed. |

**Reused as code:** `coop_measure.py`, byte for byte: the arm order, the batches' rounds and the
refusal of any other grid. **Ported to Python or Rust:** the gate's limits, the settle rule, the
pre-spin, the output hash and the interval. **Left out:** mibz2's `ab` itself, which calls bzip2
decoders, and pinning.

**One departure.** mibz2 found an "A/A contains 1" gate rejected sound runs up to 40% of the time, and
now calls a cell unreadable only if its interval misses [0.98, 1.02] altogether. upigz's frozen gate
is stricter in another way: every interval must lie *inside* [0.95, 1.05]. It is kept, and the run is
sized to meet it. Containing 1 is not required.

## What a comparison means

- **The first decode and the steady state are different programs.** In the first screen, M3a streaming
  at 10 threads took 1.08, 1.07, 1.03 and 1.02 times its median in rounds 0 to 3, and at 20
  threads on `wd-256` it took 40,789 page faults in round 0 and still 2,246 in round 5. The control was
  flat after round 0. So a one-shot process decodes once. A streaming one decodes 2, 4, 8 and 8 times
  untimed at 1, 4, 10 and 20 threads, and then 3, 6, 8 and 8 times timed. At 10 and 20 threads this
  is after the bulk of the warm-up; each process's untimed times are kept so that can be checked.
- **The call and the release are timed apart** in the same process. Fresh output costs a page fault
  for each page, and its release costs an unmapping. Neither stands for the other.
- **The slow tail stays in.** A sample is a mean, never a minimum or a median, and no sample is
  dropped. The tail is also reported on its own, on single calls.

## The precision budget

`bench/physical/power.py` works from the INVALID screen's raw rounds alone. A sample's spread is

    sqrt((1.5 s)² × 2 / m + b²)

- `s` is the screen's spread of one M3a decode in that cell, on logarithms, slow ones included. It is
  stretched by 1.5, because 33 decodes give a spread only to about 25% and the tail is not normal.
- `m` is the timed calls in a process. Its calls are taken to be worth half their number, since
  neighbouring decodes are alike: one cell of the screen had a lag-1 correlation of 0.56, and most
  had none.
- `b` = 4% is the spread between processes of one arm. **The screen can't show it.** mibz2's
  comparable i9 pairs imply 1.2 to 3.0%.
- A process that decodes once is given at least 5.3% if the decode is over 100 ms, and 8% if not.
  mibz2's pairs after a 2 s pause had 7.5%, which is 5.3% for one arm.

Each cell gets the fewest whole batches at which the chance of an A/A miss, anywhere in the 96
intervals of the grid (48 cells, two layouts), is 2%. The `drop_inc` intervals reuse the same
processes and nearly the same times, and are not counted again.

| cell | decode ms, candidate / control | spread of one decode | planned spread of a sample | rounds | cycles | minutes |
|---|---:|---:|---:|---:|---:|---:|
| oneshot calloc_4k binary 1 | 31.3 / 54.2 | 2.5% | 8.0% | 192 | 32 | 3.8 |
| oneshot calloc_4k binary 4 | 10.1 / 12.3 | 1.0% | 8.0% | 192 | 32 | 3.2 |
| oneshot calloc_4k binary 10 | 6.4 / 10.6 | 2.2% | 8.0% | 192 | 32 | 3.2 |
| oneshot calloc_4k binary 20 | 6.1 / 10.9 | 2.1% | 8.0% | 192 | 32 | 3.2 |
| oneshot calloc_4k source 1 | 7.5 / 7.9 | 2.2% | 8.0% | 192 | 32 | 3.1 |
| oneshot calloc_4k source 4 | 4.1 / 4.3 | 1.6% | 8.0% | 192 | 32 | 3.0 |
| oneshot calloc_4k source 10 | 3.0 / 3.2 | 3.6% | 8.0% | 192 | 32 | 3.0 |
| oneshot calloc_4k source 20 | 3.0 / 3.1 | 2.2% | 8.0% | 192 | 32 | 3.0 |
| oneshot calloc_4k wd-256 1 | 324.7 / 602.5 | 0.4% | 5.3% | 96 | 16 | 6.2 |
| oneshot calloc_4k wd-256 4 | 98.8 / 226.9 | 1.8% | 5.3% | 96 | 16 | 3.5 |
| oneshot calloc_4k wd-256 10 | 46.2 / 150.5 | 3.7% | 6.8% | 144 | 24 | 4.3 |
| oneshot calloc_4k wd-256 20 | 37.1 / 140.3 | 1.9% | 5.3% | 96 | 16 | 2.8 |
| oneshot calloc_4k wd-64 1 | 79.6 / 149.5 | 1.9% | 5.3% | 96 | 16 | 2.7 |
| oneshot calloc_4k wd-64 4 | 27.9 / 60.3 | 1.1% | 8.0% | 192 | 32 | 4.1 |
| oneshot calloc_4k wd-64 10 | 11.8 / 36.0 | 9.8% | 15.3% | 648 | 108 | 12.6 |
| oneshot calloc_4k wd-64 20 | 11.6 / 36.1 | 9.8% | 15.2% | 648 | 108 | 12.6 |
| oneshot madv_hugepage binary 1 | 31.8 / 54.8 | 2.2% | 8.0% | 192 | 32 | 3.8 |
| oneshot madv_hugepage binary 4 | 10.5 / 12.1 | 0.8% | 8.0% | 192 | 32 | 3.3 |
| oneshot madv_hugepage binary 10 | 7.2 / 11.1 | 4.3% | 8.0% | 192 | 32 | 3.2 |
| oneshot madv_hugepage binary 20 | 7.6 / 12.2 | 4.1% | 8.0% | 192 | 32 | 3.2 |
| oneshot madv_hugepage source 1 | 7.6 / 8.0 | 2.0% | 8.0% | 192 | 32 | 3.1 |
| oneshot madv_hugepage source 4 | 4.2 / 4.5 | 2.4% | 8.0% | 192 | 32 | 3.0 |
| oneshot madv_hugepage source 10 | 3.1 / 3.3 | 2.9% | 8.0% | 192 | 32 | 3.0 |
| oneshot madv_hugepage source 20 | 3.1 / 3.3 | 2.8% | 8.0% | 192 | 32 | 3.0 |
| oneshot madv_hugepage wd-256 1 | 284.4 / 562.8 | 0.4% | 5.3% | 96 | 16 | 5.8 |
| oneshot madv_hugepage wd-256 4 | 85.7 / 215.8 | 1.9% | 5.3% | 96 | 16 | 3.4 |
| oneshot madv_hugepage wd-256 10 | 49.8 / 156.2 | 2.8% | 5.8% | 120 | 20 | 3.6 |
| oneshot madv_hugepage wd-256 20 | 52.9 / 160.0 | 7.6% | 12.1% | 408 | 68 | 12.5 |
| oneshot madv_hugepage wd-64 1 | 69.0 / 139.1 | 2.4% | 5.4% | 96 | 16 | 2.6 |
| oneshot madv_hugepage wd-64 4 | 24.0 / 56.1 | 1.0% | 8.0% | 192 | 32 | 4.0 |
| oneshot madv_hugepage wd-64 10 | 12.7 / 37.6 | 10.1% | 15.6% | 672 | 112 | 13.1 |
| oneshot madv_hugepage wd-64 20 | 12.3 / 37.6 | 7.6% | 12.1% | 408 | 68 | 8.0 |
| stream 2/3 binary 1 | 30.5 / 28.9 | 0.5% | 4.1% | 72 | 12 | 2.5 |
| stream 4/6 binary 4 | 9.5 / 14.6 | 1.1% | 4.1% | 72 | 12 | 2.1 |
| stream 8/8 binary 10 | 5.5 / 10.3 | 5.9% | 6.0% | 120 | 20 | 3.4 |
| stream 8/8 binary 20 | 5.4 / 10.3 | 4.6% | 5.3% | 96 | 16 | 2.7 |
| stream 2/3 source 1 | 7.6 / 7.9 | 2.0% | 4.7% | 72 | 12 | 1.4 |
| stream 4/6 source 4 | 3.7 / 4.2 | 2.2% | 4.4% | 72 | 12 | 1.4 |
| stream 8/8 source 10 | 3.0 / 3.3 | 5.3% | 5.6% | 96 | 16 | 2.0 |
| stream 8/8 source 20 | 3.0 / 3.5 | 4.3% | 5.2% | 96 | 16 | 2.0 |
| stream 2/3 wd-256 1 | 252.9 / 356.1 | 0.2% | 4.0% | 72 | 12 | 14.5 |
| stream 4/6 wd-256 4 | 72.7 / 144.7 | 1.2% | 4.1% | 72 | 12 | 9.5 |
| stream 8/8 wd-256 10 | 41.1 / 114.2 | 3.7% | 4.9% | 72 | 12 | 9.9 |
| stream 8/8 wd-256 20 | 43.0 / 104.6 | 1.8% | 4.2% | 72 | 12 | 9.7 |
| stream 2/3 wd-64 1 | 64.5 / 87.7 | 0.4% | 4.0% | 72 | 12 | 4.5 |
| stream 4/6 wd-64 4 | 20.9 / 34.4 | 4.4% | 5.5% | 96 | 16 | 4.5 |
| stream 8/8 wd-64 10 | 12.7 / 25.1 | 7.1% | 6.7% | 144 | 24 | 6.8 |
| stream 8/8 wd-64 20 | 14.9 / 24.9 | 8.6% | 7.6% | 168 | 28 | 8.3 |

That is 8,640 rounds, 51,840 timed processes and about 4.0 hours.

**How it fails if the assumptions do** (2,000 simulated runs each; the second row is the plan):

| single decodes | between processes | least one-shot spread, against the plan's | paired variance in common within a batch | runs with every A/A cell inside |
|---|---:|---:|---:|---:|
| 1 times | 2% | 1 times | 0% | 100% |
| 1.5 times | 4% | 1 times | 0% | 99% |
| 1.5 times | 4% | 1 times | 2% | 85% |
| 1.5 times | 4% | 1 times | 5% | 34% |
| 1.5 times | 5% | 1 times | 0% | 92% |
| 1.5 times | 6% | 1 times | 0% | 53% |
| 2 times | 4% | 1 times | 0% | 76% |
| 1.5 times | 4% | 1.25 times | 0% | 70% |
| 1.5 times | 4% | 1.5 times | 0% | 6% |
| 2 times | 5% | 1.25 times | 2% | 5% |

So the budget holds against spreads somewhat above the plan's and not against much worse. Three things
would break it:
- **between-process spread of 6%,** which would be about twice the most mibz2 saw;
- **one-shot processes spreading 1.5 times the assumed least,** 12% for a short decode;
- **batches that disagree.** If 5% of the paired variance is common to a whole batch, cycles are not
  independent and two thirds of runs fail. Identical arms alternate within 2 s, so there is no known
  reason for it, but the report gives the intervals over whole batches so that it would be seen.

**Layout** costs no precision, because each layout is compared with itself. It costs samples: two
layouts double the run.

The overnight run gives the spread between starts on this machine before this one is signalled. If it
contradicts the 4%, the plan is changed, registered and reviewed again before any data.

## Too few repetitions, or an unsteady decoder?

The control runs in the same rounds, so it separates them. If both arms spread, the machine or the
sample size is at fault (PRECISION). If only the candidate does, by twice or more, the decoder is
(DECODER). If a program is reliably faster than itself, the measurement is (BIAS). Only the first and
last can be repaired here.

## Checks

- `test_physical.py`: whole synthetic grids whose answer is known (PASS, LOSS, STOP, a gain in one
  layout only, a cost only in the release), 20 kinds of broken or unfinished run that must be refused, the A/A
  failures of each class, other work on the machine, and the runner with a
  stand-in process that crashes, or gives a wrong output.
- `just bench-i9-physical 1` runs the whole recipe on six short cells. CI runs it on every change.
- In the disassembly of the two builds, 887 of the decoders' 6,788 branches cross or end on a 32-byte
  boundary in `D`, and 3 in `J`. The runner checks this before each run.
