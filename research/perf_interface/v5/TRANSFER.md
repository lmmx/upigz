# Where the forecast loses accuracy across machines

On the same 160 W3 wall positions, the median absolute error rises
from **10.04% locally to 24.93% on the i9**. The VM price and the
extra transfer to the i9 are both too optimistic in every position.
The additional transfer error is larger in absolute log units in
107/160. These are familiar corpora, with no new calibration data.

## Matched design

The [validation design](VALIDATION.md#supplementary-vm-panels-on-familiar-inputs)
and predictions were frozen at CP28. The [transfer protocol](TRANSFER_PROTOCOL.md)
specifies the additional comparisons. After a disconnect, the incomplete
694-process attempt was set aside. The [complete W3 run](../evidence/v5/matched_w3/)
starts at step zero. The [second run](../evidence/v5/matched_waves/) was
collected separately. The CPU, quota, cache-sharing labels, OS, kernel
and THP mode match the calibration VM. Both original executable hashes
match for each study. The restored guest may be on a different host.
These two studies do not enlarge the six-input validation set.

| VM study | Timed processes | A/A processes | Exact checks | API samples | Walls | Direct pairs |
|---|---:|---:|---:|---:|---:|---:|
| W3 at 1 and 4 threads | 1,728 | 576 | 96 | 3,528 | 160 | 80 |
| W3, W5 and W6 | 2,112 | 288 | 152 | 4,224 | 228 | 186 |

A/A processes are included in the first and fourth numeric columns.
Each layout, configuration and timing boundary gives one wall. Call
and inclusive times share a process. Prices and calls were fixed before
any run. The [walls](../evidence/v5/readback/matched/walls.tsv),
[pairs](../evidence/v5/readback/matched/pairs.tsv) and
[noise controls](../evidence/v5/readback/matched/aa.tsv) keep every row.

## W3 wall time

Let X denote forecast, Y observation and F = X / Y. Compute

    F(i9) = F(VM) × T
    T = (X(i9) / X(VM)) / (Y(i9) / Y(VM)).

The table gives medians of 100 × |factor − 1|. These medians need not
multiply. The last two columns count cells strictly below 15% absolute
wall error. All five boundaries, both layouts and four corpora are
equally represented on each row. Only threads 1 and 4 have direct
matches. SMT does not enter the model for this comparison.

| W3 subset | n | Local error | Transfer error | i9 error | VM below 15% | i9 below 15% |
|---|---:|---:|---:|---:|---:|---:|
| M3a, 1 thread | 40 | 6.53% | 7.59% | 13.22% | 40 | 29 |
| M0, 1 thread | 40 | 7.89% | 19.05% | 26.13% | 30 | 0 |
| M3a, 4 threads | 40 | 11.10% | 10.71% | 20.93% | 26 | 4 |
| M0, 4 threads | 40 | 15.70% | 28.74% | 40.62% | 17 | 0 |
| All | 160 | 10.04% | 14.57% | 24.93% | 113 | 33 |

![Matched errors by thread count and arm](../evidence/v5/readback/matched/transfer.svg)

The VM median has a 95% whole-corpus interval of [8.83%, 10.94%].
The 90th percentile absolute error is 21.34% and throughput MAPE
is 13.65%. Frozen wall bands cover 109/160 observations locally and
34/160 on the i9. Forecasts fall below the *measurement* interval on
158/160 VM rows and 160/160 i9 rows. For the
[transfer ratio itself](../evidence/v5/readback/matched/transfer.tsv),
128 forecasts are below the lower 95% limit and 32 are inside.
This check compares the forecast to measurement
uncertainty alone. It does not measure the coverage of forecast bands.

### Decomposition

Use L(z) = 100 × ln(z). Apply the [API identity](ATTRIBUTION.md#ratios)
within each host, then subtract VM from i9. For each host the work
factor is modeled busy time / measured CPU. The concurrency factor
is measured CPU per API wall / modeled busy slots. For inclusive
positions multiply by the forecast inclusive-to-call ratio divided
by the observed inclusive-to-call ratio. Each other row uses one for
this third factor. The table contains arithmetic means of signed log
differences, which add to L(T) before rounding.

| W3 subset | Work | Concurrency | Release uplift | Total |
|---|---:|---:|---:|---:|
| 1 thread | −12.97 | +0.05 | −0.21 | −13.13 |
| 4 threads | −41.63 | +20.38 | −0.84 | −22.09 |
| 4 KiB inclusive | −26.21 | +7.59 | −2.56 | −21.19 |
| THP inclusive | −28.85 | +11.21 | −0.08 | −17.73 |
| All | −27.30 | +10.21 | −0.53 | −17.61 |

The **t1 comparison** is especially informative. The mean
work change is −18.90 for M0 and −7.03 for M3a. The concurrency
term is negligible. Even the 16 t1 streams have a mean shortfall
of 10.58 log points in transfer. A missing SMT penalty or output
release cannot explain that result.

The [clock controls](CLOCK_RESULTS.md) show that worker clock reads
can alter reported process CPU on this VM. Treat the multithreaded
work and concurrency terms as accounting values only. For example,
on `source` M3a, default layout and fresh THP, the measured API process
CPU / wall ratio is 0.519 locally and 1.494 on the i9. Modeled occupancy
is 2.224 and 2.275 respectively. The local process clock enters the
work and concurrency terms with opposite signs. A clock discrepancy
would cancel in the wall and in T. The [scaling comparison](WALL_ONLY.md)
uses elapsed times alone.

### A single-worker transfer in detail

Take `wd-256`, 1 MiB chunks, t1, default layout and streaming.
M0 runs all work on the caller. M3a uses a worker and a caller
writer, with predicted occupancy of 1.001 in each model.

| Arm | VM forecast / measured (ms) | i9 forecast / measured (ms) | Predicted i9 / VM | Measured i9 / VM | Transfer error |
|---|---:|---:|---:|---:|---:|
| M0 | 382.349 / 401.104 | 269.254 / 352.800 | 0.704 | 0.880 [0.876, 0.884] | −19.94% |
| M3a | 282.008 / 303.785 | 229.384 / 251.648 | 0.813 | 0.828 [0.820, 0.838] | −1.81% |

The [solo i9 transfer](../evidence/v5/audit/service_per_1000_vm_cycles.tsv)
prices 1,000 VM first-pass cycles at 1,055.70 for M0 and 1,153.99 for
M3a. The respective M0 resolve and M3a replay prices are 1,014.05
and 1,447.27. M0 gets much less additional service time in cycles.
After clock conversion the [i9 schedule](../evidence/v5/audit/i9_walls.tsv)
for M0 assigns 192.32 ms to issue, 16.57 to backend, 40.27 to branches,
12.71 to L2 and 7.39 to LLC misses. Its additional dependency charge
is zero. This means the execution estimate dominates the dependency
bound. The simulator adds only 0.003 ms of LLC queueing.

On that M0 row, serializing fills adds 5.27 ms against an 83.55 ms
shortfall. Even the full frozen sensitivity envelope ends at 326.36 ms,
below the measurement interval [352.68, 352.91]. This case points to
a missing cost in effective work or processor transfer before adding
scheduling or fresh-output complexity. Total times cannot identify
which individual service is at fault.

## Do winners transfer?

Join both full endpoint keys in order and the layout. Draw 4,096
matched samples of each ratio B/A within each host, keeping that
host's own mirrored blocks or batches. Divide the two sets of draws
using independent host seeds. A 95% measurement interval for the
ratio of ratios can exclude one while both hosts favor the same arm.
A **resolved flip** requires opposite winners with both original
intervals excluding parity. No adjustment for multiple tests is made.

The [direct cross-host ledger](../evidence/v5/readback/matched/directions.tsv)
contains 112 rows. “Change” counts intervals for the ratio of ratios
that exclude one. “In interval” counts predicted changes inside the
measurement intervals. The last column is median absolute percentage
error in the predicted ratio of ratios.

| Pair | n | Resolved on both | Raw flips | Resolved flips | Called on both | Change | In interval | Error |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| W3 M3a vs M0 | 80 | 78 | 1 | 0 | 68 | 41 | 27 | 14.43% |
| W6 vs W3 stream | 10 | 7 | 0 | 0 | 0 | 4 | 7 | 2.35% |
| W6 vs W5 high stream | 10 | 4 | 2 | 0 | 0 | 1 | 6 | 1.56% |
| W6 vs W3 fresh | 12 | 3 | 2 | 0 | 0 | 1 | 11 | 1.32% |

The W6 results are exploratory. The registered i9 stream uses four
warmups and six timed calls here, compared with two and three on the
VM. No invalid route or indirect W5 comparison enters this join. The
two fresh flips are the call and inclusive time for one `wd-256`
setting. The only central **forecast** flips are both layouts of
W6 vs W3 on `wd-64` at 1 MiB. Both machines' medians favored W3.
The frozen intervals abstained on both.

The only raw W3 reversal was the JCC layout of `source` at four
threads in streaming mode. M0 / M3a was 0.9984 [0.9644, 1.0521] on
the VM and 1.1629 [1.1614, 1.1663] on the i9. Both forecasts abstained.
The VM had 74/74 correct calls, all resolved, and 79/80 correct forced
signs. Its six abstentions are exactly the six measured-close and
forecast-close pairs. A perfect conditional count here says little
about ranking similar alternatives.

## W3, W5 and W6 on the same VM

Median absolute wall error is **10.23% [6.37%, 12.02%]**, p90 is
16.29%, throughput MAPE is 11.45% and 196/228 walls are in band.
All 24 W6 route and chunk checks agree. The 54/54 correct calls
include 52 resolved comparisons. The two unresolved calls are the two
fresh boundaries of one `wd-256` split vs direct setting. The Wilson
interval [93.4%, 100%] describes a selected group of easy comparisons.
Every call is a low-thread or bypass control.

| Family | n | Resolved | Forced hits | Correct / called | Abstentions | Median absolute ratio error |
|---|---:|---:|---:|---:|---:|---:|
| W6 vs W5 high stream | 12 | 5 | 10 | — | 12 | 1.75% |
| W6 vs W3 stream | 12 | 9 | 12 | — | 12 | 2.50% |
| W5 high vs W3 stream | 12 | 10 | 10 | — | 12 | 2.41% |
| W6 vs W3 fresh | 24 | 6 | 17 | — | 24 | 2.07% |
| W6 vs W5 fresh ablation | 24 | 10 | 22 | — | 24 | 3.56% |
| Chunk size | 12 | 8 | 11 | — | 12 | 0.98% |
| Low-thread controls | 84 | 56 | 77 | 48/48 | 36 | 4.04% |
| Small-input bypass | 6 | 6 | 6 | 6/6 | 0 | 2.00% |
| All | 186 | 110 | 165 | 54/54 | 132 | 3.08% |

V5 abstained on all **118 measured-close** ratios (97 correct if
forced, 41/47 on resolved rows) and all **128 forecast-close** ratios
(107 correct if forced). Measured-close Spearman correlation was
0.560 [0.152, 0.735] over whole-corpus resamples. The worst forced
choice cost 5.69%. By the two-win rule there are no selected stream
winners in 12 triples. The forced top arm matched all 12 medians,
seven with resolved winners. The complete order was right in eight.
Both layouts share one forecast on each of just six settings.

![All six familiar-input streaming triples in both layouts](../evidence/v5/readback/matched/stream.svg)

## Repeatability

| Study | A/A ratios | Median absolute A/A change | p95 | Above 8.5% | A/A intervals excluding one | Cross-layout sign changes |
|---|---:|---:|---:|---:|---:|---:|
| W3 | 80 | 1.17% | 7.01% | 4 | 11 | 1/40 |
| W3/W5/W6 | 36 | 2.23% | 8.19% | 2 | 3 | 15/93 |

No cross-layout sign change was called or resolved on both sides.
In the W3 run 18 processes overlapped some quota throttling. In the
second run 67 did. None were removed. The A/A results are a reminder
that the six mirrored block pairs give limited measurement precision.
Neither the original uncertainty allowance nor the call rule was changed.

## Replay

Follow [the instructions](README.md#checking-the-published-results)
to obtain the scores. Then run `python3 -m v5.portability /tmp/cfar-scores /tmp/cfar-matched`.
This checks the hashes, reconstructs the within-host medians and
intervals, verifies the identities and emits the comparison tables
and plots. The full verification command checks these files against
the committed bytes. It starts no benchmark.
