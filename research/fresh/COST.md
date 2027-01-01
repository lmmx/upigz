# Which work sets the fresh finish?

## Observed facts

[Prior qualification arithmetic](data/i9.txt) and [new VM diagnostics](data/base.txt)
answer different questions. At 20 workers the earlier physical 0.1.5 source needed
514.765 CPU-ms over 29.065 ms for Wikidata fresh, versus 397.716 over 25.366 for
streaming. Each fresh call paid for about 70,267 minor faults against 8,977. Its
310.35 MiB peak includes input, 255.95 MiB of output and scratch. A fresh result
cannot borrow any of that output from a subsequent call. Drop took another 9.973 ms
and decoder teardown 0.856 ms. Streaming had no returned buffer and 1.449 ms
decoder teardown. [Published scaling](PLAN.md) is the target denominator.

Read [probe.py](probe.py) against the published source. For these single-stretch
members event timestamps are nanoseconds. The interval to the stretch callback
includes headers and finding boundaries. Allocation measures just the fallible
zeroed vector. Pool wall includes spawn, last-worker tail and join. Its capacity
is worker count times span. First, commit, replay and waits sum same-worker
elapsed intervals. Divide waits by workers. The unassigned balance per worker
includes lock acquisition, notification, CRC combining, pool startup and join.
CRC updates are **inside** replay, so byte time subtracts those timed updates.
Tail after the last active job overlaps waits and housekeeping. Finish is the
remaining time outside finder, allocation and pool, including pool setup and trailer.
The table reports separate medians, which need not add. Logging is after the total
event but inside the diagnostic driver clock. It contaminates CPU and the driver
call, so use event total for diagnostic wall and uninstrumented screens for effects.

At four workers ordinary Wikidata took 310.9 ms, with 307.3 ms inside the pool.
First-pass elapsed summed to 742 ms, commit 3.5 ms, reconstruction including
first touch 393 ms and CRC updates 17.4 ms. That leaves very little scope in the
allocation call, ordered commit or thread exit alone. The controlled pre-touch was
also inside the scope, immediately before each replay. It transferred substantial
work from replay without eliminating it. The 20-worker VM has only four CPUs.
Long wait and phase timers there include preemption and simultaneous work, and the
four-worker data are variable too. Do not price Linux faults by differencing these
few independent medians.

[Prior per-chunk account](https://github.com/lmmx/upigz/blob/04b9c74/research/successor/MODEL.md)
gives 22.33M literals and 9.67M matches. With the grouped 0.1.5 copier, the 61.02 MB
split tape is produced and consumed once. The first pass also makes a symbolic
history with 984 MB live match traffic and 529 MB rewinds. Byte replay accounts
for 492 MB live match traffic and the CRC reads 268 MB. Grouped copies can touch
dead suffix bytes too. These are logical operations, many in cache. Memory
bandwidth cannot be inferred by adding them. At 11 GB/s the final dirty bytes
alone represent 11 GB/s, and first-touch clearing can compete with those stores.
The CPU differential includes bandwidth stalls. Adding a separate full-memory
pass charge to CPU would count some of the same time twice.

At 20 workers the fresh pipeline has 22 token slots. The diagnostic's storage
column counts final pooled lane capacities plus actual remaining phi and window
boxes and 192 KiB per ring before truncation, about 20.2 MiB on Wikidata.
This excludes tables, stacks, queues, Vec headers and allocator slack. It is
neither traffic nor peak RSS. The ring is local to the worker, the symbolic
summary is dead after commit, and the tokens and prior byte window remain live
through replay. There is no intermediate full chunk output on an exact hint.
The streaming queue can reuse a bounded set of output buffers and uses a
striped head path. Fresh can return directly after the last CRC and validation
but must physically instantiate every byte in one new allocation.

## Recomputing the finish after an intervention

[finish.py](finish.py) is a sensitivity calculation made **after** the original
[forecast](FORECAST.md). It does not revise the gate. It uses the two existing
sets of isolated 256 KiB service measurements for 0.1.5 from 36319fb. Model only
ordinary successful single members with no recovery. Each worker takes ordered
commits under one lock, then ready replays before additional first passes up to
threads + 2 live tokens. Completed replays free tokens and their checksums drain
in order. Model every CRC update within replay, estimating its share from the
separate hash measurement capped at replay time. The last drain determines
completion. In particular a late first pass can block many otherwise ready
destinations, and a late replay can retain many hashes without holding all
their tokens. An earlier completion that just adds waiting need not help.

For each worker count, fit service to 83/91/96% of physical fresh CPU. Charge
60/100/120% of the measured fresh minus streaming CPU difference by output size
during replay. Vary relative byte service by 0.9/1/1.2. Cross the two sample
sets for 54 scenarios. Keep the residual to actual wall fixed, including time for
finding, synchronization, mismodeled occupancy, validation and teardown inside
the call. Simulated idle is already in the span. No adjustment based on candidate
VM wall. A fixed residual and proportional time transfer are assumptions.
There is no measured physical breakdown between zeroing, faults and bandwidth.

[All extrema and medians](data/finish.txt). At 20 workers on Wikidata median
modeled idle is 1.75 ms and residual 3.87 ms. Shortening one service by 10% and
replaying all dependencies saves 1.46 ms for first pass, 0.39 for byte work,
0.59 for incremental fresh service, 0.043 for commit, 0.030 for CRC and about
0.001 for combine. Small negative individual scenarios reflect queue transitions.
Do not add sensitivity estimates. Recovering the pre-priced 65% of incremental
service and charging 0.35 ms gives 3.54 ms median (1.70–4.68), consistent with
the initial 3.45 ms estimate. The high end could reach the target. At the
center about another 1 ms is needed, roughly 7% of first-pass service at the
local slope. Neither CRC nor dropping the Vec can credibly provide that.

## Physical denominator, checked at full precision

The [published scaling receipt](data/published.txt) replays all 8,208 rows
and three duplicate controls using the site's original reader. It measures
the published crate in a separate process per sample. The unrounded fresh
geometric mean at 20 is 28.909448 ms, and the target is 24.398663 ms.
Streaming at 20 is 25.212763 ms, leaving a gap of 3.696684 ms to fresh and
0.814100 ms to the target. The fastest stream was at 16, 25.189375 ms.
The [sensitivity sheet](data/transfer.txt) uses the quoted 9.284 GB/s
instead, changing the needed saving by 0.00108 ms. The CPU and release
evidence in [i9.txt](data/i9.txt) is from another qualified run of the
same decoder source. The closeness of the differences does not make those
measurements interchangeable.

For a common budget of B CPUs, write wall as (user CPU + system CPU) / B
plus the remaining wall. At 20 on the i9, 20 is also the number of logical
CPUs. The extra CPU term is 5.852 ms and the remainder changes from 5.480
to 3.327 ms, recovering 2.153 ms in fresh. With the same CPU use even
perfectly busy fresh workers need 25.738 ms. On streaming there can be
**B helpers and a separate caller**, while fresh uses **B − 1 helpers
and the caller**. Below hardware capacity, the arithmetic with B equal to
the requested count is a normalization and can even go negative. It does
not count waiting threads. Occupancy on SMT siblings is also different
from having that many independent cores.

## Separate system time from useful work

[In-call component measurements](data/split.txt) on the VM use B = 4,
the CPUs available to each child even at 20 requested workers. Retain the
same two getrusage calls that were already counting minor faults. Record
user and system time, then print them at process exit. User time includes
runtime, cache and bandwidth stalls, and system time includes scheduler
and synchronization work as well as fault handling. Neither equals a
single algorithmic phase. The maximum disagreement with the separate
process clock was 1.526 CPU-ms. These calls are adjacent, not simultaneous.

For Wikidata, differences in arithmetic means in ms. Positive means
ordinary fresh cost more. The last three columns sum to the wall
difference before rounding. [Paired limits](data/split.txt) are wide.

| Workers | Layout | Subtract from fresh | Wall difference | User / 4 | System / 4 | Remainder |
|---:|:---:|---|---:|---:|---:|---:|
| 4 | D | Stream | 52.50 | −5.49 | 63.36 | −5.37 |
| 4 | J | Stream | 17.55 | −6.15 | 34.38 | −10.68 |
| 20 | D | Stream | 140.57 | 41.44 | 80.89 | 18.24 |
| 20 | J | Stream | 68.08 | 15.83 | 58.44 | −6.19 |
| 4 | D | Advised fresh | 60.05 | −4.53 | 56.69 | 7.89 |
| 4 | J | Advised fresh | 31.30 | −0.42 | 29.10 | 2.62 |
| 20 | D | Advised fresh | 60.20 | 0.44 | 52.31 | 7.45 |
| 20 | J | Advised fresh | 81.75 | 21.35 | 57.17 | 3.23 |

At four workers both layouts put the bulk of the incremental CPU cost
in the kernel. At 20, less kernel work is still visible, but user time
and unused capacity move too. On Silesia D at 20, 22.33 ms extra system
work per four CPUs is offset by 5.65 ms less user work and 17.53 ms less
unused capacity. The ordinary fresh and stream means differ by −0.86 ms.
A smaller fault count by itself does not determine the finish.

A [same-executable control](data/cause.txt) alternated only the child's
THP policy. In four Wikidata 20-worker comparisons, process system CPU
ratios were 0.564, 0.645, 0.563 and 0.517. Ratios for API wall were
0.911 and 1.008 with the qualification caller, 0.907 and 0.802 with
the History caller. Three of these four wall intervals include parity.
Here system CPU includes input, output release and process teardown.
This supports a mechanism and exhibits variability. It cannot repair
the failed comparison with the unmodified release.

## Live state and dependencies, traced together

[Paired diagnostic traces](data/flow.txt) use the original code with extra
timers and state counters. At 20 workers, Wikidata, median over four
runs per contract, the 153 first passes, commits and replays each cover
the same file. Exact byte counts, caller order, slot updates and per-trace
capacity inequalities are checked before aggregation.

| Quantity | Fresh | Streaming |
|---|---:|---:|
| Time-weighted live tokens / limit | 17.70 / 22 | 21.62 / 24 |
| Fraction of pool time at token limit | 39.8% | 57.2% |
| Live full intermediate outputs / limit | 0 / 0 | 3.75 / 6 |
| Pool time at output limit | — | 50.7% |
| Token, ring, summary and window capacities at join, MiB | 20.26 | 21.67 |
| Intermediate output and striped capacities at join, MiB | 0 | 13.52 |
| Data delivered by direct striped head, MiB | — | 12.72 |
| Condition-variable time per pool worker, ms | 110.60 | 115.28 |
| Last measured job through join, ms | 0.68 | 0.94 |

These counts are from the canonical inputs with an exact final size.
Being at a cap does not imply that a worker is idle. In the fresh traces,
the median maximum number of queued checksums **after** draining was 27,
more than the 22-token limit. A completed replay can return its storage
while its hash waits for a predecessor. This is why a token cap by itself
does not bound that map. On these inputs a bound is the number of
committed chunks. There is no added storage limit from the experiment.

The VM's 20 workers share four CPUs. Summed event durations include
preemption. At four workers Wikidata fresh spent 565 worker-ms in first
pass and 328 in replay byte work versus 2.27 in ordered commit, 11.02 in
CRC updates and 0.056 in hash combination. The streaming caller can
either write an already processed output or replay and write the missing
head itself. At four workers it delivered about 40 MiB by that second
route. In this probe the four-worker fresh total median was actually
lower than streaming, whereas the uninstrumented comparison and other
probes can give the opposite direction. Preserve both observations.
Logging, concurrent clock reads, preemption and a tiny sample limit these
traces to identifying where work and dependencies are. The timing gate
uses the original uninstrumented libraries.

## Output traffic

The [allocation microtest](data/memory-summary.txt) uses separate vectors
and never hands one to a decoder. At the Wikidata size and 20 VM workers,
the median allocation was 4.83 µs on the ordinary arm and 4.22 µs on the
hinted one. The latter paid another 17.77 µs for advice. Cold full writes
took 43.64 versus 27.63 ms. Writing one byte per 4 KiB first took 47.74
versus 20.58 ms in a separate cell. The repeat full writes delivered 19.18
and 19.28 GB/s in the fill cell. Cold provisioning changed substantially.
Sustained stores to this already populated allocation barely changed.
The microtest includes its own thread lifetimes. Do not subtract a stride
median from a fill median or apply its VM bandwidth to the i9.

## Which dependency was still unfinished?

[Reconstruction from the same traces](data/depend.txt) distinguishes a
job finishing late from the time spent in order-maintenance code. For
chunk i in compressed order, let F(i) be its first-pass end timestamp.
Its observed interval blocked by earlier work is from F(i) to the latest
F(j) for j ≤ i. These intervals can overlap. Their sum divided by pool
span gives the time-weighted number of completed first passes still
missing a predecessor. No attribution of lock handoff or time waiting
for a free worker to this lower bound. Identify first passes by compressed
bit position on traces with no recovery, cross-check all commit and
replay timestamps and verify the order of each CRC drain.

On Wikidata fresh at 20, the median was **4.96 slots** in this state.
About 79% of first passes beat at least one predecessor. Integrating
the recorded wait intervals showed 44.3% of worker wait time during
a full token pool, 66.3% with an unfinished earlier first pass blocking
some later result, and **41.4% with both**. At four workers the overlap
of both was only 0.4%. These are separate medians. Simultaneous states
do not establish that adding tokens would remove these waits. A full
pool can also coincide with every worker doing useful work.

In all four ordinary Wikidata fresh samples at each measured worker
count, the last replay to finish belonged to an earlier chunk in the
file. At 20, median time from the last first-pass result to
pool exit was 3.53 ms in the VM. The interval from last commit through
last replay was 2.87 ms, then only 0.0044 ms through final CRC retirement
and 0.68 ms through join. The interval from last commit includes work
already in progress. It is not the service time of the last chunk.
Streaming at 20 spent 0.096 ms from last replay to last retirement,
including outstanding ordered writes. On Silesia at 20 the file's
last chunk was the last replay in two of four fresh traces. This is
a small sample on an oversubscribed machine. It supports the dependency
model but gives no physical scheduling forecast.

## How much first-pass service would have to disappear?

A final [scale check](data/required.txt) reruns the same calibrated jobs
for every whole-percentage reduction from 0 through 60 in first-pass
service. It holds each case's residual fixed and tests savings against
the full-precision 4.5107847 ms requirement. Report the first grid point
that meets the target **and keeps meeting it at all larger sampled
cuts**. Queue transitions can make individual steps nonmonotone. An
even sample gives a half point at the median. The columns are the
range over 54 assumed calibrations, not a confidence interval or odds.

| Relief of incremental service | Extra charge, ms | Cases sufficient with no first-pass cut | First-pass reduction required, min / median / max |
|---:|---:|---:|---:|
| 0% | 0 | 0 | 24 / 32 / 45% |
| 45% | 0.35 | 0 | 9 / 16 / 23% |
| 65% | 0.35 | 4 | 0 / 7.5 / 18% |
| 85% | 0.35 | 28 | 0 / 0 / 14% |

With the page intervention rejected, a 30% cut to first-pass service
alone still saves only 4.28 ms at the median. Under the original
65% recovery assumption, about 7.5% was required, close to the earlier
local estimate. Even the artificial limit of free commit, reconstruction,
CRC updates and combination with unchanged incremental cost and first
pass saves a median 4.58 ms, clearing the bar in only 29 of 54 cases.
Reconstruction must still produce real output. This calculation prices
the scale of the problem and offers no new implementation or i9 claim.
