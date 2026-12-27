# Why the W6 chunk recommendation failed

On `test5-noise` the 256 KiB setting **saves time finding work and
decoding the first chunk**. What happens next reverses the choice.
The rest of the call takes an extra **239–245 µs** in a reporting
build. V5 allowed 17 µs. A separate probe found both substantial
serialized work under the shared pipeline mutex and a cost of observing
it. The smaller chunks still lose when direct suffix decoding is disabled
by the input encoding.

These are post-freeze local diagnostics. They neither replace the
[original observations](RANKING.md#both-vm-call-errors) nor add cases
to the score. The [timing plan](CHUNK_PROTOCOL.md) and [lock
plan](SECTIONS_PROTOCOL.md) were on origin at `af325180` and `c9a52264`
respectively before the corresponding collections. Both studies use
four threads on the analysis VM. The restored VM session can have
different performance from the original. There is no i9 inference here.

![W6 time difference by phase and lock coverage, 256 KiB minus 1 MiB](../evidence/v5/sections/results/reversal.svg)

## First check the reporting build

The [first run](../evidence/v5/chunks/) has 136 exact checks and
2,176 timed processes. It includes all five original W6 streaming
pairs and twelve new stored inputs. Each process makes two warm calls,
three timed calls and an untimed hash. All 6,528 calls passed the
length check. All separately hashed outputs matched. No quota
throttling was recorded. The two layouts are separate observations
of the same setting.

Let R be the median time at 1 MiB divided by the median at 256 KiB.
Values below one favor **1 MiB**. The reporting driver retains fields
already returned by the decoder after each timed call. The comparison
driver is the unmodified original executable. The median absolute
change due to the build was 2.21% for walls and 3.88% for R. Seven
of 68 wall changes and one of 34 ratio changes had intervals excluding
parity. No central direction changed. On `test5-noise` the JCC 1 MiB
wall changed by −6.0% [−9.8%, −1.8%]. Neither change in R resolved.

| File, default / JCC | v5 | Original study | New reference | Reporting build |
|---|---:|---:|---:|---:|
| Dictionary | 0.768 | 0.879 / 0.902 | 0.813 / 0.767 | 0.847 / 0.803 |
| Events | 1.092 | 1.165 / 1.159 | 1.119 / 1.113 | 1.113 / 1.100 |
| Interleave | 0.662 | 0.632 / 0.619 | 0.639 / 0.656 | 0.671 / 0.650 |
| Noise | 1.165 | 0.730 / 0.711 | 0.860 / 0.799 | 0.828 / 0.777 |
| Object | 0.692 | 0.758 / 0.738 | 0.726 / 0.723 | 0.719 / 0.726 |

The five settings give the same central signs in each measurement.
Times and ratios vary between sessions. For example, the loss on
noise is smaller here. Use the original study for the scored regrets
of 36.98% and 40.72%. V5 abstains on events. Its timing evidence
includes parity in the JCC layout across all three measurements.
The repeat-heavy sixth file uses the single-thread bypass at 1 MiB.

## Where the extra wall time occurs

The [original forecast replay](../evidence/v5/chunks/results/forecast.tsv)
keeps the actual job objects from the central schedule. The simulation
agrees with all ten frozen walls within 0.05 ns. It publishes the plan
after the first header scan, worker starts, striped search and the two
fences. The caller starts C0 at that instant. The reporting build uses
the corresponding clocks already present in [W6](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/w6_retained/src/pipeline.rs#L1247-L1564).
Take each API time minus its finder and C0 times to get the rest.
This includes earlier setup outside those clocks, rounding, pipeline
completion, joins and final checks. Other workers can progress during C0.

Each number below is a difference in µs, **256 KiB minus 1 MiB**.
Positive means smaller chunks cost time. The 95% intervals in both
experiments use 4,096 matched resamples of eight pairs of mirrored
blocks, preserving all calls within a process, with no adjustment for
multiple tests. See [individual walls](../evidence/v5/chunks/results/walls.tsv)
and [paired changes](../evidence/v5/chunks/results/changes.tsv).

| Noise phase | v5 | Default [95%] | JCC [95%] |
|---|---:|---:|---:|
| Finder through plan publication | −66.13 | −53.50 [−73.00, −32.50] | −40.00 [−63.50, −12.00] |
| Direct C0 | −31.53 | −29.00 [−32.50, −17.00] | −15.50 [−18.00, −13.00] |
| Rest of API | +17.38 | +239.35 [222.65, 256.20] | +245.25 [209.87, 289.78] |
| Nonadditivity of medians | 0 | −0.15 | +12.25 |
| Whole API | **−80.29** | **+156.70** [127.00, 212.60] | **+202.00** [147.95, 241.05] |

Different files have different bottlenecks. In the reporting
build, smaller chunks save nearly 2.9 ms of C0 time on events in
both layouts, enough to offset the rest. On object they add 3.34
and 3.43 ms to discovery alone. Interleave spends an extra 3.70
and 3.95 ms after subtracting finder and first-chunk time.

## Is direct suffix decoding necessary for the loss?

**No.** The three ordinary controls use independent seeds in the same
generator as noise. For each seed the three other encodings share a
decoded hash, compressed size, block count and chunk offsets. Moving
five bytes between neighboring stored blocks crosses the 32 KiB window
threshold. The first chunk always runs directly. The subsequent
chunks either start writing directly, switch after 131,052 output
bytes or stay in the token parser throughout. All reported prefixes
match those identities. Both sizes preserve exactly 24 and 6 chunks
respectively with zero recoveries.

The table gives medians of six contrasts per row (three seeds and two
layouts). The last column is the range of the six point estimates in µs.

| Encoding | Reference R | Report R | Change in rest of API |
|---|---:|---:|---:|
| Ordinary | 0.827 | 0.814 | +223 to +247 |
| Immediate | 0.851 | 0.825 | +217 to +261 |
| Delayed | 0.855 | 0.861 | +223 to +267 |
| Tokens only after C0 | 0.870 | 0.898 | +191 to +279 |

All 24 reference ratios and all 24 reporting ratios have upper
limits below one. The corresponding 24 intervals for the change in
the rest of the API are all positive. Relative to immediate switching,
the reference tokens-only to immediate ratio of R spans 0.962–1.146.
All six intervals include one. Across the [18 comparisons of aligned
encodings](../evidence/v5/chunks/results/encodings.tsv), one reference
and two reporting changes resolve, on different rows. These controls
preserve the sign. They do not prove identical costs for all encodings.

## What the pipeline serializes

A [second experiment](../evidence/v5/sections/) covers noise and the
twelve controls. All 156 exact checks, 2,496 timed processes and 7,488
timed calls passed. No quota throttling was recorded. It compares the
unmodified executable with a separate temporary build with mutex
recording off and on. Each active guard logs the time from just after
acquisition until just before releasing it. Each condition wait ends
the current interval and starts another on return. The observer
checks disjointness, nested drain intervals and counts. Its post-C0
interval **ends at the thread join**, before final verification.

For all 26 file and layout positions every treatment favored 1 MiB.
The measurement intervals exclude one in all reference and recording-on
rows and in 25 recording-off rows. Enabling recording shifted R by a
median absolute 6.54% versus off, with four intervals excluding one.
Across positions the extra span attributed to turning recording on
ranged from −86.6 to +156.7 µs. The observer clearly affects timing.
Use these values to locate work and design the next calibration.

| Noise, 256 KiB minus 1 MiB (µs) | Default [95%] | JCC [95%] |
|---|---:|---:|
| Post-C0 span, off | +226.99 [171.59, 288.92] | +253.77 [234.87, 266.98] |
| Post-C0 span, on | +306.06 [277.02, 329.05] | +282.57 [250.42, 306.76] |
| ↳ Under mutex | +161.35 [142.31, 171.81] | +146.37 [133.98, 157.41] |
| ↳ Outside recorded holds | +146.45 [138.75, 154.20] | +139.01 [124.33, 160.09] |
| ↳ Nonadditivity | −1.74 | −2.81 |
| Within held time, draining commits | +93.52 [83.42, 101.19] | +82.94 [75.61, 85.92] |
| Extra span from recording | +79.07 [15.50, 124.44] | +28.80 [1.39, 52.41] |

Inspect the [recorded spans](../evidence/v5/sections/results/walls.tsv)
and [differences](../evidence/v5/sections/results/changes.tsv). The
default 256 KiB median records 148 acquisitions or reacquisitions
after C0 and 23 committed chunks. At 1 MiB those counts fall to 40
and five. At 256 KiB the summed time waiting to acquire the mutex
is 792 µs in a span of 471 µs. Concurrent waits overlap. Adding
them to the span would count the same elapsed time multiple times.

[Draining commits](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/w6_retained/src/pipeline.rs#L300-L432)
includes cloning the saved window, producing the next history and
queuing replay under the state mutex. At 256 KiB the [simulator](../evidence/v5/sections/results/schedule.tsv)
charges 27.42 µs in total for the window jobs, of which 9.16 µs
appears on the critical path. At 1 MiB it charges 5.51 and 1.22 µs.
These jobs are ordered, but other queue operations do not compete
for the same lock in v5. The recorded drain includes additional
operations. Its elapsed increase alone is large compared with the
forecast increase for all window jobs. In the six tokens-only controls
the median increase under the mutex is 257 µs, compared with 151 µs
for immediate switching. Outside the recorded holds those increases are
61 and 140 µs. Parts of the pipeline can redistribute time while
preserving the winner.

The gap therefore extends beyond choosing a direct-suffix price.
Measure the cost of ordered history copies, allocator activity and
state transitions under contention on **new calibration inputs**. A
future simulation can give the shared state an explicit exclusion
constraint. Neither the recorded hold nor the extra elapsed time is a
portable mutex price. Useful work overlaps other threads, and the act
of measuring changes the path.

## Checking both experiments

The following reads the checked-in files, verifies hashes, recomputes
matched resamples and compares all tables and the plot byte for byte.
It requires no benchmark, binary or i9 archive. Run from the interface
root in the [analysis environment](README.md#checking-the-published-results).

```sh
python3 -m v5.chunk_effect evidence/v5/chunks
python3 -m v5.section_effect evidence/v5/sections
```

To retain regenerated results, give either command a second argument
naming a new directory. The [first](chunk_probe.py) and [second](sections.py)
collectors require the original VM characteristics and CP28 W6
reference binaries. Each has a `build OUTPUT` command for its
temporary observer and a `collect REFERENCE OBSERVER CORPORA OUTPUT`
command for a new, separate receipt. Both use the same local source
pin and locked dependencies. Leave the published receipts in place.
