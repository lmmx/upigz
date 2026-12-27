# A CPU time counter that depends on observation

**Use elapsed times for conclusions on the VM.** For two phases of
identical four-worker integer loops, adding a read of the thread CPU
clock at the end of each worker changed the median CPU reported by
the process from 3.30 to 14.42 ms. Median elapsed time moved from
3.795 to 3.796 ms. Both process clocks read by the main thread showed
the effect. The first control already sampled worker clocks, so it
could miss the reporting effect. This result limits what can be
inferred from the
[work and concurrency partition](ATTRIBUTION.md).

The [protocol](CLOCK_PROTOCOL.md) records three successive checks.
All use the analysis VM. Each step was on origin before collection.
The results neither establish a specific kernel bug nor measure a
correction for any decoder. They do not establish how the i9 accounts
for worker CPU.

## The signal in the original experiment

The W3 and W6 programs read process resource usage across an API call.
A median CPU time below the median elapsed time can occur if the
process is blocked. The comparison alone cannot diagnose accounting.
For multithreaded API positions, excluding replicas and release, the
[main](../evidence/v5/readback/walls.tsv) and
[supplementary](../evidence/v5/readback/matched/walls.tsv) ledgers show
the following. W6 includes all opponent positions.

| Study | Positions | CPU below wall | Minimum CPU / wall |
|---|---:|---:|---:|
| Six new VM inputs | 244 | 15 | 0.725 |
| W3 VM | 48 | 11 | 0.519 |
| W3/W5/W6 VM | 104 | 10 | 0.641 |
| W3 i9 | 144 | 0 | 1.283 |
| W6 i9 | 306 | 0 | 1.044 |

For example, take W3 M3a, `source`, four threads, THP, default layout.
Twelve processes report a median API wall of 5.040 ms and median CPU
of 2.616 ms. Ten of these processes report less CPU than wall. No
process in this cell was throttled. The one-thread counterpart reports
10.072 ms of wall and 10.068 ms of CPU.

## Checks in order

1. [CP47 C control](../evidence/v5/cpu_clock/summary.tsv). All 960
   trials measured each worker's CPU time inside the loop boundary.
   The process clocks covered the sum of those times in every case.
   Getrusage exceeded the worker sum by at least 3.95 µs, the process
   CPU clock by at least 2.21 µs. This rules out a general inability to
   count workers when instrumented this way.
2. [CP49 Rust check](../evidence/v5/scope_clock/summary.tsv). Use
   the same getrusage wrapper as W3 and read only elapsed time inside
   workers. With one worker in each of two phases, at 2²² iterations
   per lane, the median sum of worker walls was 2.36 ms. Median reported
   process CPU was 0.454 ms for implicit completion and 0.473 ms for
   explicit join. In four of 288 implicit cases and zero of 288 joined
   cases the process CPU increase after return exceeded five times
   the read interval plus 10 µs. In one such case it rose by 1,308 µs
   in at most 31.2 µs. Waiting for worker retirement is insufficient to
   explain the discrepancy shared by both variants.
3. [CP50 C comparison](../evidence/v5/clock_effect/summary.tsv).
   All 2,688 trials used one binary. Randomize clock reads in workers,
   keeping the fixed integer workload, two phases, explicit joins and
   caller measurement unchanged. Every product agreed. No quota
   throttling was recorded. All cases and intervals are in the table
   linked above.

### When a worker reads a clock

Below, each row uses the four-worker, 2²⁰-iteration treatment and
32 blocks. The first four columns are medians in ms. The last column
gives the **paired change** in process getrusage CPU relative to
no worker CPU readings, with a 95% percentile interval from 4,096 block
resamples. It need not equal the difference of the preceding medians.

| Worker CPU reads | Process usage | Process clock | Elapsed | Sum of loop walls | Process usage change [95%] |
|---|---:|---:|---:|---:|---:|
| None | 3.30 | 3.30 | 3.795 | 13.95 | — |
| Thread clock before | 3.49 | 3.49 | 3.758 | 13.98 | +0.47 [−0.92, 1.61] |
| Thread clock after | 14.42 | 14.42 | 3.796 | 13.99 | +11.13 [10.08, 12.53] |
| Thread clock at both ends | 14.42 | 14.42 | 3.785 | 13.97 | +11.22 [10.19, 12.52] |
| Thread getrusage at both ends | 3.81 | 3.81 | 3.777 | 13.94 | +0.81 [−0.82, 1.89] |
| Both measures at both ends | 14.38 | 14.38 | 3.767 | 13.95 | +11.18 [10.07, 12.48] |
| Process clock after | 14.41 | 14.41 | 3.773 | 13.97 | +11.02 [10.02, 12.60] |

With a thread clock read at exit, the paired elapsed change was
−0.023 ms [−0.081, +0.041]. Summed loop wall changed by +0.022 ms
[−0.016, +0.089]. Even the parent measuring the **entire child** saw
a CPU increase of 11.14 ms [10.09, 12.58]. None of the 8 intervals
for process CPU change in the one-worker and four-worker exit-read
cases includes zero. All 8 corresponding elapsed intervals include
zero. On the caller alone at the same 2²⁰ iterations, the process
CPU change was −0.009 ms [−0.024, +0.017]. These are descriptive
contrasts with no multiplicity adjustment.

## Consequences for CFAR

If a reported CPU total is a fraction q of actual CPU, the estimated
work error in log units shifts by −100 ln(q), and the concurrency
error by +100 ln(q). They cancel. The VM terms can therefore look
large and opposed even when the modeled wall is close. The original
CPU samples and the calculated partitions remain available. Do not
use them to decide whether a multithreaded VM miss comes from too
little work or too much assumed parallelism. See the
[wall-only comparison](WALL_ONLY.md) for evidence independent of
process CPU.

The frozen service prices use elapsed primitive times on distinct
calibration inputs. The [broadcast microbenchmark](micro.rs) reads
per-worker scheduler statistics across 400 signal and acknowledgement
cycles. This is a different counter and protocol. The test here does
not validate its accuracy. No decoder process CPU time enters the
forecast, wall target, measured direction, confidence interval or
abstention rule. No observation was rescaled, replaced or removed.

## Replay without measuring anything

From the interface root, run these checks or `python3 -m v5.verify --scores`.

```sh
python3 -m v5.cpu_clock check evidence/v5/cpu_clock
python3 -m v5.scope_clock check evidence/v5/scope_clock
python3 -m v5.clock_effect check evidence/v5/clock_effect
```

Each check verifies the study identity, row order, integer products
and byte-exact summary. To repeat an individual decoder-free control
on the matching idle analysis VM, replace `check` by `collect` and
use an unused output path outside the repository. The Rust study
requires the locally available pinned wrapper and compiler.
