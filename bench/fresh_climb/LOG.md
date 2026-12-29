# Local fresh-output log

All ratios below are candidate time divided by the named comparison. Lower
is better. These are exploratory local comparisons under PLAN.md. See
[the separate record branch](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence)
for raw samples, builds, check results and individual decisions.

## Initial traces

At `fb898e1` the pass-1 barrier leaves three independent recoveries for
the caller on docs. Across 18 D traces per decoder and cell, median chain
times were 9.69 and 10.19 ms at 10 and 20 threads, respectively. On binary
20T the chain took 0.004 ms and there were no continuations. Binary
finder, pass 1, window handoff and replay took 6.22, 19.31, 0.39 and 8.90 ms.
Only 4, 14.5 and 8 workers respectively claimed any searches, pass-1 jobs and
replays (medians). Worker times include preemption. Treat the trace as a
mechanism check, never as an estimate of relative speed. Windows contained
no markers in 13/13 non-final docs chunks and 15/18 binary chunks. Both
Wikidata files and source have markers in every non-final window.

## R1. Overlap one recovery

If pass 1 ends strictly between the next two guesses, try continuing in
the worker to the second guess. Never extend to the stretch sentinel or
cascade speculative work. Count the false start only if chained. Expect
less caller work on docs, with a possible longer worker tail. Reject if
the tail or additional work costs the gain. No binary improvement expected.

Price `b0d56bc`, 16 mirrored pairs per cell per layout, seed 2901,
768 fresh processes and 24 exact preflights. Ratios are API / with drop.

| cell | vs fb898e1 | vs qualified | copy API |
|---|---:|---:|---:|
| docs 10T | 0.848 / 0.852 | 0.939 / 0.939 | 0.967 |
| docs 20T | 0.951 / 0.953 | 1.004 / 1.006 | 1.036 |
| binary 20T | 1.033 / 1.030 | 1.050 / 1.049 | 1.013 |

Exploratory intervals vs fb898e1 for docs API were [0.795, 0.905]
and [0.905, 0.999]. Including release the latter reaches 1.0001.
Binary is inconclusive [0.973, 1.096]. Every pooled copy interval
extends beyond 5% in at least one direction. Carry the docs improvement
forward for replication. This Xeon Platinum 8573C VM has a four-CPU
quota. Do not pool prices with the earlier EPYC or with the i9.

Ten new D traces per cell at b0d56bc using 23b543f's instrumenter
found extensions at 1, 5 and 13 on every docs call and nowhere else.
Median docs chain times fell to 0.009 and 0.008 ms. The longest pass-1
worker grew to 36.4 and 41.0 ms, so total time is the relevant test.
Independent review notes that the cap bounds continuation calls. A single
block can still cross an arbitrary number of bits.

## R2. Keep the caller working

With R1 as the incumbent, count the caller toward the requested limit
for pass 1 and replay, stop starting workers on exhausted queues and
allocate worker scratch only on first claim. Test whether short replays
and binary gain from fewer launches. Retain only with a consistent
advantage or a demonstrable benefit in combination. Test the ordinary
and failed-spawn paths before any selection.

Price `a796166` vs R1, seed 2902, 15 mirrored pairs per layout,
1,500 new processes, 50 exact preflights. API / with drop were
1.029 / 1.030 and 1.011 / 1.010 for docs 10T and 20T, 1.051 / 1.048 for
binary 20T, 1.014 / 1.008 for wd-64 20T and 0.980 / 0.987 for source
20T. All five API intervals cross 1. The docs 20T copy itself reads
1.073 [1.016, 1.133]. Binary was slower in both layouts. There is
no convincing benefit. **Reject R2** and remove its worker changes.

## R3. Overlap finder and token decoding

Compare directly to R1 to isolate the change. One fresh-only worker wave
takes search slots in order. Each slot's lookup is cached exactly once,
with no nested lock. Each worker looks up the right edge first so a ready
pair of boundaries can begin pass 1 before slower searches finish. Every
search still runs. Claim the index and stop permission together under a
short lock to prevent a delayed worker from creating a hole. Only present
starts scan across gaps to their next successor, and optionally one more
for R1. Preserve the ordered retry, exact allocation and separate replay.
Streaming uses the same search intervals in its original two steps.

Predict earlier token work and fewer launches. Reject if the extra storage
or waits for adjacent lookups outweigh the benefit on the target cells.
Confirm actual simultaneous search and token spans in a separate trace.

All 20 tests passed. The independent [R3 review](https://github.com/lmmx/upigz/blob/research/m3a-fresh-local-evidence/r3/R3.md)
found the race resolved. Following its diagnostic comment, the trace at
d9c968e includes failed speculative decodes. The 112 D traces (16 per cell)
each observed intersecting search and token spans on different workers.
The median union of their intersections was 17.30 / 9.83 ms for docs
10/20T and 8.57 ms on binary 20T. These times include preemption and a
logging lock. They cannot estimate time saved. Every search completed
once. On docs, there were 17 token starts, three extensions, one discarded
error and 14 replays. Binary had 19 starts, no extensions or errors and 19
replays. The common traversal and finder interface changed on R3. The
streaming algorithm still completes the same search before decoding.

Price `9512db0`, seed 2903, 20 mirrored pairs per layout.
2,000 new processes, 50 exact preflights. The incremental
comparison is against R1. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 0.888 [0.844, 0.933] | 0.886 | 0.847 | 0.864 | 0.930 |
| heldout-docs 20T | 0.962 [0.910, 1.017] | 0.963 | 0.879 | 0.932 | 1.007 |
| binary 20T | 0.966 [0.918, 1.016] | 0.967 | 0.936 | 0.952 | 1.016 |
| wd-64 20T | 0.986 [0.926, 1.050] | 0.988 | 0.965 | 0.989 | 0.980 |
| source 20T | 0.909 [0.826, 1.000] | 0.911 | 0.962 | 0.977 | 1.036 |

**Carry R3 for further testing.** The docs 10T copy is itself 0.930.
Its identical twin vs R1 is about 0.954. Binary incremental estimates
by layout disagree (1.030 D vs 0.906 J). None of the 20 layout-specific
copy intervals fit wholly inside 5%. The mechanism worked, but the
magnitude is uncertain. Test further against R1 before selecting it.

## R4. Advance the history as each replay starts

Change just replay. Compute the next window, output slice and CRC slot
on each ordered claim instead of retaining every window and waiting for
the last one before starting the first replay. The lock covers the history
update only. Test whether this hides handoff on binary and Wikidata and
reduces memory. Reject if initial contention or per-worker allocations
offset the gain. The exact-size output is still allocated after chaining.

Price `86e2a9e`, seed 2904, 15 mirrored pairs per layout.
1,500 new processes, 50 exact preflights. The incremental
comparison is against R3. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 0.974 [0.934, 1.016] | 0.975 | 0.819 | 0.826 | 0.982 |
| heldout-docs 20T | 0.999 [0.946, 1.056] | 1.001 | 0.849 | 0.950 | 0.976 |
| binary 20T | 0.969 [0.906, 1.036] | 0.970 | 0.948 | 0.969 | 1.010 |
| wd-64 20T | 1.019 [0.961, 1.081] | 1.020 | 0.977 | 1.011 | 0.997 |
| source 20T | 0.978 [0.909, 1.053] | 0.979 | 0.895 | 0.886 | 0.970 |

**Set R4 aside.** Binary moved in the right direction in both layouts,
but all incremental intervals include 1. Docs 20T was flat and the
wd-64 estimate worsened. Relative median RSS against R3 was 0.988 on
binary and within 1% on docs. This does not justify serializing claims
around a whole window resolution. R5 starts again at R3.

## R5. Prioritize long replays

Try the original eager history pass followed by descending work order.
Use command count plus output cache lines as a cheap proxy. Bind the
window, output slice, original index and CRC slot before reordering.
Only an earlier error in chain order masks a job. Expect shorter tails
on docs where the penultimate of 14 replay jobs has the most commands.
Drop if this adds scheduling work without a reliable improvement.

Price `2c80423`, seed 2905, 15 mirrored pairs per layout.
1,500 new processes, 50 exact preflights. The incremental
comparison is against R3. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 1.002 [0.920, 1.092] | 1.005 | 0.882 | 0.932 | 0.991 |
| heldout-docs 20T | 0.968 [0.907, 1.033] | 0.971 | 0.856 | 0.884 | 0.969 |
| binary 20T | 1.022 [0.962, 1.086] | 1.019 | 0.946 | 0.994 | 1.016 |
| wd-64 20T | 0.945 [0.891, 1.002] | 0.948 | 0.960 | 0.920 | 0.988 |
| source 20T | 1.005 [0.923, 1.093] | 1.003 | 0.968 | 0.910 | 0.964 |

**Reject R5.** All incremental intervals cross 1. The docs 20T point
is 0.968 but the identical copy is 0.969. The wd-64 cell suggests a
possible improvement. Binary moved the other way and docs 10T was
flat. This does not justify sorting plus different error cancellation.

## R6. Feed pass 1 with the same candidates more cheaply

Every cold binary 20T decode spends several ms finding starts. In the
initial D trace this includes 18 searches with median participation of
four workers. Test whether decreasing the search work changes more than
the earlier scheduling trials. Change only the fresh screening of possible
dynamic headers. Screen the eight bit offsets together with shifts and
masks and compute precode completeness by summing groups of three in units
of 1/128. Preserve the first passing start, full header check, fallback,
horizon, actual token decoder, replay and streaming finder. This changes
neither chunk size nor decoding of precode symbols. Require differential
tests against the original scanner and head-to-head measurements, including
source and Wikidata. Reject divergence or lack of a clear benefit.

The independent [static review](https://github.com/lmmx/upigz/blob/research/m3a-fresh-local-evidence/r6/r6-screen/SCREEN.md)
covers the pre-formatting prototype. Its notes explain why 20 input bits
suffice for the first mask and how the seven masked groups reproduce
the exact tree-completeness decision. The full checker is unchanged.
Nine unit tests passed, including all 2^20 mask inputs, all 512 table
entries, HCLEN from 4 through 19, real starts at offsets 0 through 7 and
different stored fallbacks on damaged data. A separate build checked all
86 actual dynamic ranges in the five 20T preflights against the original
finder, including the one empty range on source. All agreed.

Price `d4c07dd`, seed 2906, 20 mirrored pairs per layout.
2,000 new processes, 50 exact preflights. The incremental
comparison is against R3. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 0.916 [0.874, 0.961] | 0.920 | 0.794 | 0.830 | 0.991 |
| heldout-docs 20T | 0.905 [0.870, 0.941] | 0.907 | 0.776 | 0.833 | 0.939 |
| binary 20T | 0.916 [0.857, 0.980] | 0.916 | 0.895 | 0.909 | 1.012 |
| wd-64 20T | 0.967 [0.925, 1.011] | 0.973 | 0.981 | 0.983 | 1.004 |
| source 20T | 0.671 [0.622, 0.724] | 0.681 | 0.644 | 0.633 | 0.981 |

**Carry the screen forward.** Each target improved in both layouts.
For docs 20T the copy differs materially, with the twin still at about
0.964 vs R3. The primary estimate on wd-64 remains uncertain.
The reviewer-requested extra unit checks, after price, include an
oversubscribed or invalid header's rejection, HCLEN 19 at the two
load-boundary offsets, the stored search cutoff, both hits in one
interval and arbitrary padding. All ten unit tests passed. No algorithm
change in these tests. The public non-default `stored_after` multiplication
can already overflow at extreme caller values with overflow checks on.
This study does not change that shared policy or use such settings.

## R7. Isolate the effect of overlap after the faster search

The new screen shortens the very stage that R3 overlaps. Restore R1's
separate finder and pass-1 waves with just the R6 search change. Test
all four combinations in one new binary per layout. Include fb898e1
and qualified M3a, plus the identical candidate control. The 35 mirrored
pairs per cell and layout at seed 2907 give equal positional coverage
of all seven arms. Use the same five cells as R6.

Prefer the simpler two-wave version if the overlap benefit disappears
after removing search work. Carry the combined version only for a
consistent incremental target gain or a material benefit supported by
both layouts with no repeatable guard loss. Compare the two search effects
separately too. Require fresh final confirmation against qualified M3a
without any added arms. All local decisions remain exploratory.

The R7 build at `9a104a6` completed 4,900 new processes and 70
exact preflights. The columns below are API ratios. The incremental
comparison here is **R6 divided by R7**, so a smaller number favors
overlap. The three targets also favor overlap including release, at
0.945, 0.954 and 0.948.

| cell | R3/R1 | R6/R7 [95%] | D | J | R7/R1 | R6/R3 | R6/qualified | R7 copy |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| docs 10T | 0.949 | 0.944 [0.904, 0.985] | 0.927 | 0.961 | 0.927 | 0.921 | 0.845 | 0.999 |
| docs 20T | 0.975 | 0.954 [0.911, 0.998] | 0.964 | 0.944 | 0.928 | 0.909 | 0.837 | 0.982 |
| binary 20T | 0.945 | 0.947 [0.911, 0.985] | 0.982 | 0.914 | 0.912 | 0.914 | 0.907 | 1.002 |
| wd-64 20T | 0.968 | 0.973 [0.938, 1.009] | 0.977 | 0.969 | 0.988 | 0.992 | 0.971 | 1.002 |
| source 20T | 0.911 | 0.960 [0.894, 1.029] | 0.967 | 0.953 | 0.656 | 0.691 | 0.646 | 1.002 |

**Keep the combined R6.** Cheaper search still helps even with
overlap. Overlap still helps with cheaper search. The incremental
sign agrees across layouts on every target, with some individual
layout intervals crossing 1. The copy is close in point estimates
but its pooled docs 20T interval still extends below 0.95. This
replication favors paying for the additional synchronization.
Restore the R6 source with the extra tests (`b6ef9ff`).

## R8. Overlap preparation of independent windows

One serial cost survives both search variants. All 13 non-final docs
windows and 15/18 binary windows in the baseline traces held bytes only.
When a completed chunk cannot need continuation, is not final, has at
least a full window of output and has no markers, pack the bytes on its
worker. Use the result only at its place on the chain. Keep the original
history handling for every other case. This still allocates the exact
output after chaining. Expect a shorter serial handoff on binary.
Reject if the extra scan or earlier allocation offsets the gain, or if
the improvement is too small to justify a second history route.

Price `de54372`, seed 2908, 20 mirrored pairs per layout.
2,000 new processes, 50 exact preflights. The incremental
comparison is against R6. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 0.983 [0.937, 1.030] | 0.981 | 0.806 | 0.819 | 0.994 |
| heldout-docs 20T | 0.998 [0.936, 1.063] | 0.999 | 0.781 | 0.847 | 1.020 |
| binary 20T | 1.013 [0.961, 1.068] | 1.021 | 0.890 | 0.883 | 1.038 |
| wd-64 20T | 0.987 [0.936, 1.041] | 0.990 | 1.009 | 1.014 | 0.999 |
| source 20T | 1.103 [0.911, 1.335] | 1.105 | 0.696 | 0.642 | 1.088 |

**Reject R8.** The history change lost on binary in J and won in D.
The combined API ratio was 1.013 with a p95 ratio of 1.22, and the
incremental intervals cross 1 on every cell. The source copy also
moved +8.8%. None of the 20 copy intervals by layout and metric
were wholly within the 5% band. No consistent gain to justify the
extra scan, allocation or history path. Return to R6.

## R9. Does early continuation still pay with overlap and a faster finder?

R1 shortened the serial end of chaining. It can give one worker a longer
job and the R1 docs 20T result was marginal. Its interaction with the
changed pass-1 start order hasn't been isolated yet. On the incumbent
remove only speculative continuation, leaving false finishes, the shared
worker wave, dynamic header screen and every repair in place. Check the
two docs targets, and binary 20T where the extension never fires. Also
test both files at four threads, the local CPU quota. Use 40 mirrored
pairs per layout with seed 2909, plus the same controls. These two extra
cells are exploratory, outside the qualification.

Prefer ordinary continuation on the chain if there is no material docs
benefit left. Keep worker continuation if it clearly helps at 10T or
20T across layouts without a repeatable adverse effect elsewhere. Look
separately at the longest jobs and tails, including the identical copy.
Do not select by the four-thread cells alone.

Use binary at 256 KiB and docs at 1024 KiB for all three thread
counts. The local-only controls at four threads have no matching panel
in the physical plan, so supply both descriptors explicitly. Check
their retained chunk counts against the higher-thread cases.

Price `9c6d4ec`, seed 2909, 40 mirrored pairs per layout.
4,000 new processes, 50 exact preflights. The incremental
comparison is against R6. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| heldout-docs 10T | 1.146 [1.112, 1.181] | 1.145 | 0.894 | 0.932 | 0.982 |
| heldout-docs 20T | 1.097 [1.056, 1.140] | 1.094 | 0.891 | 0.949 | 0.971 |
| binary 20T | 1.009 [0.976, 1.043] | 1.005 | 0.887 | 0.925 | 1.023 |
| heldout-docs 4T | 1.165 [1.116, 1.216] | 1.157 | 0.935 | 0.965 | 1.017 |
| binary 4T | 0.967 [0.937, 0.998] | 0.968 | 0.882 | 0.907 | 0.995 |

**Restore R6.** Returning recovery to the chain cost 14.6% and
9.7% in docs API at 10T and 20T, with both layouts adverse at both
counts. The respective p95 ratios were 1.11 and 1.01. The four-thread
docs cost was 16.5%. Binary 20T remained inconclusive with a p95 ratio
of 0.97. The binary 4T comparison favors R9 even though its 19 starts
require zero recoveries. Only five of 20 layout-specific copy intervals
fit in the 5% band. All copies in this round are of R9.

Instrumented D builds at `f670f0d` separately checked 70 calls each
on R6 and R9. Every search interval ran once. R6 saw search and token
wall spans intersect across workers in 69/70 calls, including every
docs and binary call. The exception was one source call. Binary 20T
had no extensions with either version. Docs always had 17 token
starts, 14 replays and one speculative error. Only R6 ran the three
worker extensions.

| docs | R6 chain ms | R9 chain ms | R6 longest start ms | R9 longest start ms |
|---|---:|---:|---:|---:|
| 10T | 0.0068 | 10.70 | 35.18 | 27.63 |
| 20T | 0.0076 | 10.79 | 51.81 | 38.16 |

Medians of ten per-call observations. These separate instrumented
runs show the trade. Even the combined wave alone at 20T took 58.39
vs 43.40 ms in this trace, larger than the chain difference. Do not
sum the medians or infer a speed ratio from these different builds
with logging and descheduling. The price is the uninstrumented,
interleaved whole API measurement above.

## R9b. Check the unexpected binary difference

Repeat the binary comparison alone with R6 as candidate, its identical
copy and R9 as the extra decoder, changing their roles in the binary.
Include 4T, 10T and 20T with 256 KiB throughout, plus the same two
references. Use 60 mirrored pairs per layout and seed 2912. Inspect the
new estimates separately. A consistent adverse point supported by both
layouts and a pooled interval above 1 would be reason to investigate.
In particular examine whether R9's advantage at 4T persists, and whether
R6 is still ahead of qualified on binary. Four threads here do not earn
or cost any physical credit. Do not add a thread-count switch.

This comparison is sensitive to code placement. No actual extensions
on this input means that a difference cannot be attributed to executing
one. Preserve all the scheduled work and costs without pooling the runs.

Price `b6ef9ff`, seed 2912, 60 mirrored pairs per layout.
3,600 new processes, 30 exact preflights. The incremental
comparison is against R9. All figures are API ratios except the
release column which includes output release.

| cell | incremental [95%] | with release | vs fb898e1 | vs qualified | copy |
|---|---:|---:|---:|---:|---:|
| binary 4T | 1.004 [0.971, 1.038] | 1.002 | 0.918 | 0.925 | 1.013 |
| binary 10T | 0.989 [0.959, 1.020] | 0.993 | 0.865 | 0.910 | 0.969 |
| binary 20T | 1.003 [0.977, 1.030] | 1.000 | 0.876 | 0.899 | 0.997 |

**Select R6** (`b6ef9ff`, including the extra screen tests).
The 4T difference did not reproduce. At 20T the relative incremental
estimate is 1.003 with no material change to the price including
release. Against qualified on binary 20T the API ratios were 0.914
D, 0.884 J and 0.899 [0.875, 0.923] pooled. At 4T and 10T the
pooled estimates were 0.925 and 0.910. Only two of twelve D and J copy
intervals fit wholly within 5%. The independent cost checks still need
the selected version in a child without added arms. The selection
changes the crate README to distinguish historical measurements.
Every decoder source file is identical to the tested R6 tree.

## Confirmation, after selecting the decoder

Run a full fresh-process confirmation from the unchanged physical child
with no exploratory arms. Both layouts, all twelve fresh cells, 60 new
mirrored pairs per layout with seed 2991. This is a local oversubscribed
Xeon with no i9 prespin or machine gate. Do not combine with exploration.
Inspect API and API plus release, per-layout and pooled candidate/qualified
and copy intervals, tails and peak memory. Compare point estimates to the
repair margins only as a risk screen. If a guard is adverse or unclear
check a distinct targeted comparison against both reference decoders on
that workload to diagnose reproducibility. Retain every result. No
physical clearance for a measurement failure or unresolved material risk.

Separately run the reserved alternate files at 24 pairs per layout
(seed 2992), the combined-member control at 12 pairs (2993) and the
selected build's release correctness, reference and stress checks.

For the local diagnostic follow-up, select guard cells mechanically.
Include a primary if either metric has pooled upper bound above 1.03
or either layout point above 1.03. Include a secondary if its D or
pooled upper bound exceeds 1.05 or J point exceeds 1.05. Also include
any cell over 1.10 median peak RSS ratio. If any are flagged, use
the same selected tree in a separate four-arm binary at 80 pairs
per layout, seed 2994, adding fb898e1. This changes the code layout,
so report both experiments separately, including adverse reads. No
replacement of the original confirmation, dropping points or expanding
a physical sample. A repeat point above the relevant guard in both
experiments is a reason to stop and investigate. No post hoc choice
of control. Reserved inputs remain diagnostic only.

### Test-only cleanup before confirmation

Both release configurations passed all 25 tests at `5769a8e`. The
all-target Clippy comparison found one extra warning for constant-size
chunks in R3's stored-block fixture. Switch its expected-output loop
to `as_chunks::<192>()`. The fixture takes exactly a whole number of
blocks. Keep the original diagnostics and repeat verification. This
changes only the test module in the crate. Use the new revision for
all confirmation and reserved workloads.
