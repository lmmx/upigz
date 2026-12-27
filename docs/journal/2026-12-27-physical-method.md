# A physical benchmark for upigz, by mibz2's method (2026-12-27)

Louis asked for mibz2's approach to physical benchmarking in place of a separate approximation. This
records what was taken from it, which failure each part answers, what an upigz comparison now
means, and how its size was fixed. The machinery is `bench/physical/`, the first use of it is
[registered here](2026-12-27-i9-physical-registration.md), and mibz2 is cited at
`e332590763d5760baada98188a9f3f83b0f0150c`, the head of its #4111. No i9 time was used.

## What each safeguard answers

| safeguard | the failure behind it |
|---|---|
| a fresh process for every sample | In mibz2, 26 of 144 one-thread runs were slow at full clock: 6.9% more cycles per instruction at the median and 13% at most, which its notebook puts down to where the pages landed. The first upigz screen ran every arm in one process, so it sampled one placement once. |
| every arm in every place, reversed every other cycle | mibz2's CI bench always ran the head arm first in round 0, without a warm-up: that round read 1.06, and biased a 10-round mean by 0.6%. |
| intervals over whole cycles | Within a cycle an arm's place and its time are tied. A cycle averages that out, so cycles are the exchangeable unit. |
| two layouts, `D` and `J` | A 1 KB change left none of mibz2's 327 functions at its old 64-byte alignment. One build can't separate a mechanism from a placement. `J` is a probe of that, not a build to ship. |
| a 2 s pause between batches, never a short one | All 13 of mibz2's low-clock runs at six threads followed 0.2 s idle: 13 of 24 pinned ones, and none of 24 unpinned. After 0 s or 2 s, none of 48 was low. |
| every CPU spins for 100 ms before each process | At 10 workers the low clock appeared in 90% of runs after 0.2 s idle and 40% after 1 s, and in none after the spin. |
| new copies of the executables for each batch | The kernel keeps a file's code in the pages it was first read into, so two copies of one program could differ for a whole run. Nobody has seen it here; the review of this design pointed it out. |
| one cell for each batch, its first round discarded | With no pause and thread counts interleaved, mibz2's pairs spread up to four times wider. |
| samples checked against the registered order, by mibz2's own `verify_grid` | Runs voided by unknown arms, a changed quota record and a missing field, each found only after the machine time was spent. |
| exactness before any time, then a hash on every process | A wrong decoder can be fast. |
| A/A in every cell, both layouts | mibz2's `column-direct` read 1.10 [0.68, 1.79] on five pairs of one program. |
| threads placed by the scheduler | Pinning six workers to six cores made a decode 21% slower, because eight threads were active. A pinned result doesn't stand for the shipped one. |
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
  untimed at 1, 4, 10 and 20 threads, and then 3, 6, 8 and 8 times timed (`source` at 4: 2 and 3). At 10 and 20 threads this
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
- `b` = 5% is the spread between processes of one arm, which the screen can't show.
- A process that decodes once is given at least 6.6% if the decode is over 100 ms, and 10% if not.

**The evidence for the last two** is mibz2's own run of #4111, on this i9 on 26 December, whose raw rounds are on
its `evidence` branch (attempt `20261226T225926Z-e332590763d5`). It is the same regime: fresh
processes, one decode into fresh output, unpinned, back to back after a 100 ms spin. Over 128
rounds of eight arms at 10 threads (`bench/physical/regime.py`):

| input | ms | spread of one arm, from pairs: mean, worst | cycles' variance over independent rounds' | variance shared by a batch |
|---|---:|---:|---:|---:|
| wikidata-x4.made | 126.9 | 1.8%, 2.1% | 1.03 | +0.2% |
| wikidata.bz2 | 36.8 | 3.1%, 4.2% | 1.03 | -0.9% |
| wikidata-h06.made | 33.7 | 2.3%, 2.6% | 0.72 | +0.1% |
| text.bz2 | 14.4 | 3.3%, 3.8% | 1.15 | +1.9% |
| runs.bz2 | 2.9 | 6.2%, 7.1% | 0.89 | -0.0% |
| pattern.bz2 | 8.0 | 4.6%, 5.0% | 1.05 | +1.9% |
| records.bz2 | 14.1 | 2.6%, 3.2% | 0.93 | -0.7% |
| random.bz2 | 14.2 | 2.2%, 2.5% | 1.09 | +0.7% |
| onebyte.bz2 | 3.4 | 5.3%, 6.3% | 1.23 | +1.3% |

So the plan allows 1.4 times the worst spread seen or more. Cycles were as independent as rounds, and
whole batches had next to nothing in common. mibz2's notebook also has much wider unpinned pairs without
a pause, up to 27% (19% for one arm), but those interleaved thread counts and had no pre-spin. What
this evidence does **not** cover: it is another decoder, and only 10 threads.

Each cell gets the fewest whole batches at which the chance of an A/A miss, anywhere in the 96
intervals of the grid (48 cells, two layouts), is 2%. The `drop_inc` intervals reuse the same
processes and nearly the same times, and are not counted again.

| cell | decode ms, candidate / control | spread of one decode | planned spread of a sample | rounds | cycles | minutes |
|---|---:|---:|---:|---:|---:|---:|
| oneshot calloc_4k binary 1 | 31.3 / 54.2 | 2.5% | 10.0% | 288 | 48 | 5.7 |
| oneshot calloc_4k binary 4 | 10.1 / 12.3 | 1.0% | 10.0% | 288 | 48 | 4.9 |
| oneshot calloc_4k binary 10 | 6.4 / 10.6 | 2.2% | 10.0% | 288 | 48 | 4.8 |
| oneshot calloc_4k binary 20 | 6.1 / 10.9 | 2.1% | 10.0% | 288 | 48 | 4.8 |
| oneshot calloc_4k source 1 | 7.5 / 7.9 | 2.2% | 10.0% | 288 | 48 | 4.6 |
| oneshot calloc_4k source 4 | 4.1 / 4.3 | 1.6% | 10.0% | 288 | 48 | 4.5 |
| oneshot calloc_4k source 10 | 3.0 / 3.2 | 3.6% | 10.0% | 288 | 48 | 4.5 |
| oneshot calloc_4k source 20 | 3.0 / 3.1 | 2.2% | 10.0% | 288 | 48 | 4.5 |
| oneshot calloc_4k wd-256 1 | 324.7 / 602.5 | 0.4% | 6.6% | 144 | 24 | 9.4 |
| oneshot calloc_4k wd-256 4 | 98.8 / 226.9 | 1.8% | 6.6% | 144 | 24 | 5.2 |
| oneshot calloc_4k wd-256 10 | 46.2 / 150.5 | 3.7% | 7.4% | 168 | 28 | 5.0 |
| oneshot calloc_4k wd-256 20 | 37.1 / 140.3 | 1.9% | 6.6% | 144 | 24 | 4.2 |
| oneshot calloc_4k wd-64 1 | 79.6 / 149.5 | 1.9% | 6.6% | 144 | 24 | 4.0 |
| oneshot calloc_4k wd-64 4 | 27.9 / 60.3 | 1.1% | 10.0% | 288 | 48 | 6.2 |
| oneshot calloc_4k wd-64 10 | 11.8 / 36.0 | 9.8% | 15.6% | 672 | 112 | 13.1 |
| oneshot calloc_4k wd-64 20 | 11.6 / 36.1 | 9.8% | 15.5% | 672 | 112 | 13.1 |
| oneshot madv_hugepage binary 1 | 31.8 / 54.8 | 2.2% | 10.0% | 288 | 48 | 5.7 |
| oneshot madv_hugepage binary 4 | 10.5 / 12.1 | 0.8% | 10.0% | 288 | 48 | 4.9 |
| oneshot madv_hugepage binary 10 | 7.2 / 11.1 | 4.3% | 10.0% | 288 | 48 | 4.8 |
| oneshot madv_hugepage binary 20 | 7.6 / 12.2 | 4.1% | 10.0% | 288 | 48 | 4.8 |
| oneshot madv_hugepage source 1 | 7.6 / 8.0 | 2.0% | 10.0% | 288 | 48 | 4.6 |
| oneshot madv_hugepage source 4 | 4.2 / 4.5 | 2.4% | 10.0% | 288 | 48 | 4.5 |
| oneshot madv_hugepage source 10 | 3.1 / 3.3 | 2.9% | 10.0% | 288 | 48 | 4.5 |
| oneshot madv_hugepage source 20 | 3.1 / 3.3 | 2.8% | 10.0% | 288 | 48 | 4.5 |
| oneshot madv_hugepage wd-256 1 | 284.4 / 562.8 | 0.4% | 6.6% | 144 | 24 | 8.8 |
| oneshot madv_hugepage wd-256 4 | 85.7 / 215.8 | 1.9% | 6.6% | 144 | 24 | 5.0 |
| oneshot madv_hugepage wd-256 10 | 49.8 / 156.2 | 2.8% | 6.6% | 144 | 24 | 4.4 |
| oneshot madv_hugepage wd-256 20 | 52.9 / 160.0 | 7.6% | 12.5% | 432 | 72 | 13.3 |
| oneshot madv_hugepage wd-64 1 | 69.0 / 139.1 | 2.4% | 6.6% | 144 | 24 | 3.9 |
| oneshot madv_hugepage wd-64 4 | 24.0 / 56.1 | 1.0% | 10.0% | 288 | 48 | 6.0 |
| oneshot madv_hugepage wd-64 10 | 12.7 / 37.6 | 10.1% | 15.9% | 696 | 116 | 13.6 |
| oneshot madv_hugepage wd-64 20 | 12.3 / 37.6 | 7.6% | 12.5% | 432 | 72 | 8.4 |
| stream 2/3 binary 1 | 30.5 / 28.9 | 0.5% | 5.0% | 96 | 16 | 3.3 |
| stream 4/6 binary 4 | 9.5 / 14.6 | 1.1% | 5.1% | 96 | 16 | 2.7 |
| stream 8/8 binary 10 | 5.5 / 10.3 | 5.9% | 6.7% | 144 | 24 | 4.1 |
| stream 8/8 binary 20 | 5.4 / 10.3 | 4.6% | 6.1% | 120 | 20 | 3.4 |
| stream 2/3 source 1 | 7.6 / 7.9 | 2.0% | 5.6% | 96 | 16 | 1.9 |
| stream 2/3 source 4 | 3.7 / 4.2 | 2.2% | 5.7% | 96 | 16 | 1.7 |
| stream 8/8 source 10 | 3.0 / 3.3 | 5.3% | 6.4% | 120 | 20 | 2.5 |
| stream 8/8 source 20 | 3.0 / 3.5 | 4.3% | 6.0% | 120 | 20 | 2.5 |
| stream 2/3 wd-256 1 | 252.9 / 356.1 | 0.2% | 5.0% | 96 | 16 | 19.3 |
| stream 4/6 wd-256 4 | 72.7 / 144.7 | 1.2% | 5.1% | 96 | 16 | 12.7 |
| stream 8/8 wd-256 10 | 41.1 / 114.2 | 3.7% | 5.7% | 96 | 16 | 13.2 |
| stream 8/8 wd-256 20 | 43.0 / 104.6 | 1.8% | 5.2% | 96 | 16 | 12.9 |
| stream 2/3 wd-64 1 | 64.5 / 87.7 | 0.4% | 5.0% | 96 | 16 | 6.0 |
| stream 4/6 wd-64 4 | 20.9 / 34.4 | 4.4% | 6.3% | 120 | 20 | 5.6 |
| stream 8/8 wd-64 10 | 12.7 / 25.1 | 7.1% | 7.3% | 168 | 28 | 7.9 |
| stream 8/8 wd-64 20 | 14.9 / 24.9 | 8.6% | 8.1% | 192 | 32 | 9.5 |

That is 11,256 rounds, 67,536 timed processes and about 5.2 hours.

**How it fails if the assumptions do** (2,000 simulated runs each; the second row is the plan):

| single decodes | between processes | least one-shot spread, against the plan's | variance shared by a batch | lasting difference between copies | runs with every A/A cell inside |
|---|---:|---:|---:|---:|---:|
| 1 times | 3% | 0.8 times | 0% | 0% | 100% |
| 1.5 times | 5% | 1 times | 0% | 0% | 99% |
| 1.5 times | 5% | 1 times | 2% | 0% | 84% |
| 1.5 times | 5% | 1 times | 5% | 0% | 32% |
| 1.5 times | 5% | 1 times | 0% | 1% | 95% |
| 1.5 times | 5% | 1 times | 0% | 2% | 45% |
| 1.5 times | 6% | 1 times | 0% | 0% | 93% |
| 1.5 times | 7% | 1 times | 0% | 0% | 64% |
| 2 times | 5% | 1 times | 0% | 0% | 80% |
| 1.5 times | 5% | 1.25 times | 0% | 0% | 67% |
| 1.5 times | 5% | 1.5 times | 0% | 0% | 5% |
| 2 times | 6% | 1.25 times | 2% | 1% | 1% |

So the budget holds against spreads somewhat above the plan's and not against much worse. What would
break it:
- **one-shot processes spreading 1.5 times the plan's least,** 15% for a short decode;
- **between-process spread of 7%;**
- **batches that disagree.** If 5% of the paired variance is common to a whole batch, two thirds of
  runs fail. #4111's inputs had -0.9 to 1.9%. The report gives the intervals over whole batches,
  so it would be seen;
- **lasting differences of 2% between copies of one program.** New copies for each batch turn such a
  difference into noise. Kept for a whole run, 1% would already have failed most runs.

**Layout** costs no precision, because each layout is compared with itself. It costs samples: two
layouts double the run.

## The check before signalling, and what it changed

`power.py --check` puts the overnight run's own spreads, within and between starts, in place of the
assumed ones for every cell, and keeps the least spread of a one-shot process. The plan had to pass
every A/A cell in at least 80% of simulated runs. That run (`20261227T013206Z`, evidence `832366c2`,
all 288 starts of 36 epochs) is VALID by its own rule.

**The plan reviewed at `7729774e` failed: 0%.** It was never signalled. 45 of the 48 cells were at or
inside the plan's spread. The other three were `source` at 4 threads, where starts differed by 14 to
48%: for long stretches every arm alike took up to six times as long. Decodes of 4 ms on 4 of 20 CPUs
would let the clock fall (governor `powersave`), and that harness had nothing to hold it up. That is the
likeliest reading, not a measurement: its clock was averaged over whole starts.

This benchmark spins every CPU for 100 ms before each process. `bench/physical/clock.py` asks whether
that is enough. In the overnight run, by what each start had decoded just before `source`:

| track | what the start decoded just before | blocks of `source` | that slowed | earliest slow decode, ms of decoding in |
|---|---|---:|---:|---:|
| fresh | binary | 30 | 7 | 58 |
| fresh | nothing | 6 | 6 | 87 |
| fresh | source | 36 | 16 | 0 |
| stream | binary | 30 | 3 | 126 |
| stream | nothing | 6 | 6 | 0 |

Straight after heavy work on `binary`, the first slow decode came 58 ms in or later. With nothing
before it, streaming slowed from its first decode. And in every archived mibz2 comparison on this i9 that ran unpinned, back to back and
after the same spin (37 of them):

| threads | a run takes | runs | over 1.5 times their median | slowest, times the median |
|---:|---|---:|---:|---:|
| 1 | 10 to 25 ms | 714 | 0 | 1.13 |
| 1 | longer | 2888 | 1 | 1.92 |
| 1 | under 10 ms | 844 | 0 | 1.14 |
| 2 | 10 to 25 ms | 216 | 0 | 1.14 |
| 2 | longer | 216 | 0 | 1.47 |
| 2 | under 10 ms | 72 | 0 | 1.13 |
| 3 | 10 to 25 ms | 216 | 0 | 1.09 |
| 3 | longer | 216 | 0 | 1.35 |
| 3 | under 10 ms | 72 | 0 | 1.06 |
| 4 | 10 to 25 ms | 1602 | 0 | 1.13 |
| 4 | longer | 1630 | 24 | 1.80 |
| 4 | under 10 ms | 108 | 0 | 1.10 |
| 5 | longer | 96 | 3 | 1.63 |
| 6 | 10 to 25 ms | 84 | 0 | 1.07 |
| 6 | longer | 168 | 3 | 1.62 |
| 6 | under 10 ms | 60 | 0 | 1.07 |

None of the 3,988 runs of 25 ms or less was slow. So the spin holds the clock up, but for tens of
milliseconds, not for ever. Hence, before any data:
- **streaming `source` at 4 threads** decodes 2 times untimed and 3 timed, not 4 and 6. Its timed calls
  end about 21 ms in, not 43. Nothing is lost: after its first decode neither arm warms up there. A
  one-shot process there is over in about 5 ms;
- **a failure of this kind gets its own class, CLOCK,** from the CPU time of each process, which a
  fallen clock multiplies in both arms;
- for these three cells the plan's own spreads are kept, because the overnight figures come from a
  regime without the spin. With that (`--keep source/4`), the check passes in 100% of runs. **This is
  the one assumption the check doesn't test.** If the clock falls anyway, no number of repetitions
  would help, and the run will say CLOCK.

The overnight run also settles two choices here. M3a's streaming tail on `wd-64` is mostly a process's
first rounds, which are untimed here on purpose. Its one-shot tail there strikes about one decode in
five at 10 threads, with no memory of the one before, so independent processes sample it fairly.

## Too few repetitions, or an unsteady decoder?

The control runs in the same rounds, so it separates them. If both arms spread, the machine or the
sample size is at fault (PRECISION). If only the candidate does, by twice or more, the decoder is
(DECODER). If both arms' processes sometimes need far more CPU time for the same work, the clock fell
(CLOCK). If a program is reliably faster than itself, the measurement is (BIAS). All but
DECODER can be repaired here.

"Reliably" needs care. Among 160 intervals about eight exclude 1 by chance, and one that fails the gate
usually does so by being off centre. In the reviewer's simulations of pure noise, 96 of 115 failures
excluded 1 at 95%. So BIAS is judged at a level corrected for the whole grid.

## Checks

- `test_physical.py`: whole synthetic grids whose answer is known (PASS, LOSS, STOP, a gain in one
  layout only, a cost only in the release), 23 kinds of broken grid or run
  that must be refused, the A/A failures of each class over many seeds, other work on the machine,
  and the runner with a stand-in process that crashes, or gives a wrong output.
- `just bench-i9-physical 1` runs the whole recipe on six short cells. CI runs it on every change.
- An independent review of the first version (`aacf39d4`) found two faults: the budget's evidence came
  from another regime, and noise was called BIAS. Neither could give a false PASS. This version
  answers both, and eight smaller findings.
- In the disassembly of the first two builds, 887 of the decoders' 6,788 branches cross or end on a 32-byte
  boundary in `D`, and 3 in `J`. The runner checks this before each run.
