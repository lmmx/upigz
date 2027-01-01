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
