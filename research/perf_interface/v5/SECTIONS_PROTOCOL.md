# Measuring serialized work after C0

[CP54](CHUNK_PROTOCOL.md) found a large elapsed penalty after the
first chunk. This second post-freeze diagnostic tests whether exclusive
ownership of the shared W6 pipeline mutex takes up enough of the later
interval to matter. The estimates under test and both earlier sets
of outcomes are known. No time or count from this experiment can set
a price or alter a decision.

## Observation

Use only the [W6 implementation](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/w6_retained/src/pipeline.rs)
at the same source pin on the analysis VM. Apply the [observer](checks/sections.rs)
to the pipeline in a **temporary copy** using [checked source anchors](sections.py).
Keep the locks, conditions, shared data, algorithm, worker count and
clock boundaries. Use safe Rust. Check three treatments.

1. The original CP28 validation executable.
2. A new executable with the observer off. Collect only the existing
   stage counters and a time span from immediately after recording C0
   to return from the thread scope.
3. The same new executable with measurement on. For every acquisition
   of the pipeline state mutex, bracket the held interval inside the
   guard lifetime. Before a condition wait stop logging, resume after
   reacquisition. Record each drain_commits interval inside the
   corresponding guard. Record whether the drain committed a chunk.
   Keep timestamps in acquisition order under the same mutex. The
   observer adds clocks, stores and bookkeeping to the measured code.

Clip all intervals to the same post-C0 span. Sum the disjoint ownership
intervals. Within those, sum the queue drains and report separately the
subset making progress. Check the ordering, nesting and total number
of commits. Acquisition requests before the lock can overlap each other
and the measured holds. The sum of request times excludes condition waits
and cannot be added to any part of the elapsed span. The other locks used
in the finder are out of scope.

## Comparison

Use `test5-noise` and all twelve generated controls from CP53. The
24 and 6 chunk cases should complete 23 and 5 commits besides C0.
Check all SHA-256 identities, lengths, short hashes, phase counters,
input, host, source and binary digests. Shuffle all 156 treatments
with seed 150188 in eight independent orders, mirroring each to obtain
16 complete blocks. Use two warmups and three timed calls per process,
then the same untimed hash. Retain all 2,496 processes.

Compute ratios of median walls (1 MiB / 256 KiB) separately by layout
and treatment. Compare both observed arms with the original and each
other. Take 256 KiB minus 1 MiB for elapsed changes, with positive
values indicating a smaller-chunk penalty. Compute the difference for
each span, exclusive hold, queue drain and remaining elapsed time.
Use medians of the per-call components and retain the discrepancy with
the median of their sum. Resample whole matched pairs of blocks 4,096
times, preserving all three treatments and both chunk sizes. Use the
2.5th and 97.5th percentiles without adjustment for multiple comparisons.
Report any observer reversals. No timing of a hold can establish the
speedup from removing it. Useful work runs in these intervals and can
overlap other threads. A control in a different binary may have
different layout, allocation behavior and scheduling.
