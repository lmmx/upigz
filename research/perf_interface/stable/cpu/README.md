# Can a short-lived worker retire without a CPU clock read?

## What failed on the i9

The archived run at `9d395291` remains INVALID. The unmodified runner
at `a736602b` used two waves, singleton placement only at one lane
and a shared four-lane mask at four. CP50 measures a fresh process
clock interval containing all creation and all joins. Its raw integer
product and sum of elapsed loop spans survived replay. A failure here
does not measure the time cost of reading a worker clock.

The short four-worker plain cell caused **three** CPU gate failures.
Across 24 blocks the process clock's MAD / median was 20.34%. Its
chronological and alternating-pair splits were only 3.58% and 8.36%.
CPU / sum of busy spans ranged from 0.186 to 0.624 with median
0.467. Every one of the 24 was below the gate's lower bound on their
median. The paired exit/plain process CPU ratio was 2.460.

In these same 24 plain samples the process clock and getrusage
differed by just 733–2,325 ns. The kernel's two interfaces agree
while both miss the coverage check. Compare median per-block ratios
from the [readback](../audit39.py).

| Iterations per lane across both waves | Workers | Exit / plain wall | Exit / plain CPU | Exit / plain sum of loop walls |
|---:|---:|---:|---:|---:|
| 262,144 | caller | 1.0004 | 0.9998 | 0.9994 |
| 262,144 | 1 | 1.0048 | 1.0043 | 1.0084 |
| 262,144 | 4 | 1.0116 | 2.4596 | 1.0024 |
| 4,194,304 | caller | 0.9982 | 0.9972 | 0.9981 |
| 4,194,304 | 1 | 1.0008 | 1.0009 | 1.0008 |
| 4,194,304 | 4 | 0.9983 | 1.0896 | 0.9991 |

The implied observer sensitivity falls sharply with longer worker
lifetimes. Neither an arithmetic error nor a proportional difference
in executed work explains this pattern well. The raw receipt lacks
per-worker CPU, descheduling and last-accounting times. It cannot
settle kernel causation or supply a multiplier to fix missing CPU.

## Mechanism and counterfactuals

The [mibz2 boundary study](https://github.com/lmmx/mibz2/tree/a7fb5afa5a733af3eecf011a2e9cb455aaf7a7e5/research/composition-probes/process-clock-staleness)
found that a stale opening sample on spinning peers could inflate
a process delta. Reuse its contrast between fresh and unrefreshed
boundaries and its signed process minus thread residual. Here the
opening precedes worker creation, the closing follows joins, and
the concern is **lost tail time at exit**. The opening-boundary
explanation alone cannot establish that joining is sufficient.
No assumption about a tick frequency enters either test.

The [probe](probe.c) holds loop work constant and compares direct
return, a scheduler yield, and sleeping on an eventfd until the
issuer has seen all workers in state S. Main and worker masks are
singleton, with the issuer sharing the first lane. Worker reads
are off, at the end only, or around the loop. In the final arm
subtract the issuer and summed loop CPU from the process delta to
expose setup and teardown. Also subtract summed worker CPU since
birth instead of loop CPU to get the smaller **exit residual**.
The lifetime readings stop before the optional yield or sleep.
Both residuals include legitimate work outside the worker clocks.
Caller controls never count the issuer twice.

### First VM study

[Plan](PLAN.md) at `40331e5`, 1,824 fresh processes, 18.997 seconds
across 24 blocks, no cgroup throttle increment. Every four-worker
configuration failed for every boundary. All caller and one-worker
configurations passed. The tie breaker favors raw by construction
against itself. It cannot restore raw CPU coverage.

Two short waves at four workers show the problem directly.

| Boundary | Plain CPU / span | Exit / plain CPU | Exit / plain wall | Exit / plain whole-child CPU | A/A median absolute wall error |
|---|---:|---:|---:|---:|---:|
| Return | 0.366 | 2.859 | 1.025 | 2.251 | 10.03% |
| Yield | 1.120 | 1.030 | 1.110 | 1.046 | 23.81% |
| Park | 1.172 | 1.090 | 1.160 | 1.087 | 12.99% |

The whole-child column is the change in the launcher's
RUSAGE_CHILDREN across one complete child. Waiting through process
exit leaves the effect visible. Merely issuing eight waves with raw
returns still produced coverage 0.373. Yield and park kept every CPU
check inside its bounds. Both failed wall checks. For yield at short
length the exit arm had 15.70% wall MAD. Its two-read arm in block
21 failed the dual-clock limit, with 1,427,298 ns raw and 1,452,730 ns
monotonic. This observation remains in every summary. For park the
short exit wall ratio exceeded 1.15. [All controls](controls.tsv)
and [paired contrasts](paired.tsv) include long lengths and failures.

Among short two-wave four-worker two-read runs, median process minus
issuer minus summed worker loop CPU was 210,443 ns for raw, 236,714 ns
for yield and 269,559 ns for park. Subtracting worker lifetimes gave
9,168, 16,135 and 62,959 ns respectively. An observed lifetime sum is
a useful boundary check but is unavailable to the plain worker.

### Longer trains

The [next plan](TRAINS.md) at `c6e6b3b` changes the number of launches,
retaining the lifetime of each worker. The same compiler produced the
same binary hash. The [576 records](trains.jsonl.gz) cover 54.429 s of
blocks. Nine blocks had cgroup quota throttle increments. The following
are diagnostics under VM contention, without clean transfer claims.

| Boundary | Waves × per-worker iterations | Plain coverage | Exit / plain CPU | A/A wall median absolute error | A/A CPU median absolute error |
|---|---|---:|---:|---:|---:|
| Return | 64 × 2¹⁷ | 0.360 | 3.113 | 12.12% | 7.27% |
| Yield | 64 × 2¹⁷ | 1.090 | 0.985 | 14.69% | 6.54% |
| Park | 64 × 2¹⁷ | 1.143 | 0.972 | 14.04% | 6.40% |
| Return | 16 × 2²¹ | 0.814 | 1.214 | 11.69% | 6.33% |
| Yield | 16 × 2²¹ | 1.005 | 1.034 | 5.63% | 3.24% |
| Park | 16 × 2²¹ | 1.021 | 0.990 | 10.27% | 4.65% |

Yield passed the long control and all CPU checks. Its short wall MAD
was 15.84% on plain, 15.92% on the replica and 16.28% on exit. Park
passed all frozen sample gates but failed the added A/A precision rule
at both lengths. Ten of twelve replica comparisons had p90 absolute
error above 15%. No mechanism cleared both configurations. See
[all controls](train-controls.tsv) and [pairs](train-paired.tsv).
Yield remains an experimental scheduling intervention.
A measurement protocol using it must retain controls that test it
again on that workload, accounting implementation and host.

### Within-process crossover

[CP63](CROSS.md) at `c13d602` froze a new matched comparison.
Within each child process keep all eight measured windows per
treatment. Group them or interleave them in balanced orders.
Maintain the same work, observer, four lanes and fresh thread
lifetimes in each design. No independent child is shared with the
combined panel. There were 96 children, 3,072 raw windows, 172,032
fresh worker lifetimes and 86.477 seconds of child launch intervals.

| Order and worker length | A/A median wall error | Wall p90 | A/A median CPU error | E/A wall | E/A CPU | Plain CPU / span |
|---|---:|---:|---:|---:|---:|---:|
| Grouped short | 17.42% | 33.45% | 8.43% | 1.038 | 1.010 | 1.089 |
| Crossed short | 4.96% | 20.62% | 2.85% | 1.075 | 1.031 | 1.103 |
| Grouped long | 12.22% | 23.26% | 6.66% | 0.957 | 0.986 | 1.007 |
| Crossed long | 4.78% | 13.53% | 2.53% | 1.010 | 1.004 | 1.008 |

The preregistered directional test succeeded at both lengths.
Crossing reduced median absolute same-work wall error by 12.46
and 7.44 percentage points respectively. All crossed **train**
quality checks passed. The full VM verdict **withholds the
recommendation**. Quota counters increased in ten children
(27,430 µs recorded in total), four long grouped and six long
crossed. There is no exemption based on the magnitude. The
[raw windows](cross.jsonl.gz) and [diagnostics](cross-report.json)
also show why scope matters. Of 32 uncombined short crossed window
positions, 27 still failed wall stability. The short crossed p90
remained above 15%. The medians of the residual wall fraction
inside the enclosing clock and outside individual windows ranged
from 0.18% to 0.53% across schedules. No residual was netted out.

The separate [combined VM panel](../panel-vm/ledger.txt) uses fresh
processes at new lengths and different wave counts. All its CPU
controls cleared exit accounting, coverage and observer ratios.
Four-worker controls had wall stability and wall A/A errors.
The caller alone exceeded the added A/A threshold on both clocks
at both lengths. That points to residual variation even without
worker exits. The crossover result cannot amend the panel.

## Why both clocks might miss CPU

The upstream Linux source gives a plausible path that distinguishes
the exit effect from stale opening reads on live peers.

1. [Linux v6.8 thread_group_cputime](https://github.com/torvalds/linux/blob/v6.8/kernel/sched/cputime.c#L312-L351)
   refreshes only the caller. For other running threads it reads
   accumulated CPU since their last accounting event. The result
   also includes the group's saved total for departed threads.
   [RUSAGE_SELF](https://github.com/torvalds/linux/blob/v6.8/kernel/sys.c#L1851-L1856)
   uses adjusted thread-group accounting, so process CPU and usage
   are related checks.
2. Ordinary nonleader threads are
   [auto-reaped](https://github.com/torvalds/linux/blob/v6.8/kernel/exit.c#L745-L768).
   [__exit_signal](https://github.com/torvalds/linux/blob/v6.8/kernel/exit.c#L184-L201)
   adds the recorded sum_exec_runtime into the group.
   [exit_notify precedes do_task_dead](https://github.com/torvalds/linux/blob/v6.8/kernel/exit.c#L890-L922).
   The final schedule-out can occur after the saved snapshot. The
   same accumulation appears in [v6.18](https://github.com/torvalds/linux/blob/v6.18/kernel/exit.c#L196-L212).
3. [A thread CPU read](https://github.com/torvalds/linux/blob/v6.8/kernel/time/posix-cpu-timers.c#L195-L201)
   invokes [task_sched_runtime](https://github.com/torvalds/linux/blob/v6.8/kernel/sched/core.c#L5586-L5600)
   which updates the scheduler's running task.
   [Yield](https://github.com/torvalds/linux/blob/v6.8/kernel/sched/core.c#L8534-L8549)
   invokes the scheduler. A confirmed park also forces a scheduling
   boundary. Refreshing recorded runtime before exiting could reduce
   a missing tail disproportionately for very short threads.

These are upstream references. The studies did not trace either
running kernel's tick, exit path or distro patches. They establish
sensitivity to a scheduling or sampling intervention. They cannot
separate every source of undercount or generalize to long-lived peers.

## Replay and files

From this directory use Python 3.10 or later. No executable from a
receipt is needed. A line beginning `REFUSED elapsed clocks` during
the first replay is the retained failure. The program verifies byte
identity of the summaries and returns successfully on matching replay.

```sh
python3 score.py
python3 score.py --trains
python3 cross_score.py
python3 -m unittest -v test_cpu
```

Rows in `vm.jsonl.gz` and `trains.jsonl.gz` start with a source, build and VM header.
The 24 blocks then contain one JSON array per child with block,
cell, total child CPU in ns and C record. A trailer records block,
duration and cgroup throttle counters before and after. Every
`*_MAD`, `*_half` and `*_AA` column is a fraction of the cell
median. A paired ratio is measured / reference within block.
`pair3` and `pair10` are the third and tenth sorted two-block means,
without confidence-interval claims. Residuals are signed nanoseconds.
In `cross.jsonl.gz` each child record follows the header with block,
case, order, enclosing launcher wall and CPU, throttle snapshots and
32 window objects plus one enclosing measurement. All CPU and elapsed
values are integer ns. The VM collection scripts exclusively create new files and have a
model and quota check. Keep the published experiments sealed.

## Independent clock review of the proposed calibration

Reviewed [CP64](https://github.com/lmmx/upigz/tree/f8bb3f0bb71e90fe6ddf71a4bb43ca1c1f0759a0/research/perf_interface/stable)
at `f8bb3f0bb71e90fe6ddf71a4bb43ca1c1f0759a0`, including
`CALIBRATION.md`, the CPU launcher arguments in `interface.py`,
`protocol.validate` and the all-or-nothing summary.
The reviewed machinery digest is
`ccb11d5b213bb4268e4c02d377e051f8ba111cbddd490069d081dc834a38e6ca`.
The offline design is internally consistent for these **scoped
controls**. Maintain **HOLD**. There is no hardware clearance.

* The six caller/one/four by short/long cells each have four arms
  and 24 ordered observations. That is 576 child processes and
  38,400 newly launched worker lifetimes. Including caller loops gives
  96,636,764,160 dependent multiplies across lanes. Counting a single
  lane per wave gives 48,318,382,080 serial multiplies, about 30 s
  under the plan's illustrative three-cycle, 4.9 GHz assumptions.
  That makes 29–66 s for these children an approximate planning
  budget with little margin at the low end. It uses no i9 timing samples.
* All arms retain the frozen wall and process CPU stability gates,
  22/24 joint ceiling and getrusage agreement, and the short/long
  busy-span coverage bounds. E/A observer, X/A observer and B/A
  same-work ratios are checked on both clocks. The stricter B/A
  absolute error test catches noisy ratios centered at one. Each X
  also checks process coverage of measured interval CPU.
  Observed worker lifetime sums plus issuer must fit in process CPU.
  Caller E uses monotone lifetime readings. Caller X compares its
  intervals to the issuer without adding it a second time.
* The review identified two consistency checks now present in CP64.
  Require the issuer interval to fit inside the process interval
  even on A/B. Require enough inter-block time for every declared
  quiet reading. Neither condition proves operator provenance.
* The controls are excluded from both output maps. A failed quality
  condition withholds both maps. Even a clean invented fixture
  remains under HOLD. [review.py](review.py) pins this exact design,
  checks the registry and mutates observer wall, same-work precision,
  coverage, exit accounting, issuer containment and overlapping
  caller intervals independently. Run `python3 -I review.py`.

The scope limitation is material. A yield may alter execution and
does not promise a context switch. A passed control cannot qualify
unmodified short worker exits or guarantee accurate CPU in unrelated
long-lived pools. During handoff or ordered publication a counted
waiter can still be reacquiring the mutex. During cache and page
tests peer workers remain alive across process-clock boundaries.
Barriers do not certify refreshed accounting on every CPU. Treat
those process intervals as the named observer's measurements with
possible pending peer time. Their own agreement, observer and
coverage checks bound particular discrepancies. They cannot prove
that every unit of busy work was accounted. No inference to decoder
CPU, thread-count corrections or prices follows.
