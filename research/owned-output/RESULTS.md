# What the returned vector costs on 0.1.5

**Stop the overlap experiment.** The single-member result already lands in
its final allocation. When concatenated members force temporary buffers,
starting assembly earlier sometimes helps, but increases both resident
memory and the risk of an allocation failure. Leave the release unchanged.

[Freeze 2709687](FREEZE.md) predates the patch. [Reproduction](README.md)
describes the driver, corpus identities, diagnostics, clocks and raw fields.
This is a four-CPU-quota AMD VM. The 10/16/20-worker results exercise those
code paths under oversubscription. They do not predict physical i9 scaling.

## The cost on the primary input

The supplied 10-worker i9 rates imply 34.95 ms fresh and 28.04 ms streaming.
Saving 3.18 ms would reach 8.448 GB/s. Equal occupancy does not distinguish
useful work from time spent servicing faults. Two independent checks locate
the output cost.

1. On this host the stock 10-worker Wikidata run reproduced the memory
   pattern in both layouts. D median fresh versus streaming was 68,122
   versus 6,078 minor faults and 303.5 versus 59.4 MiB peak RSS. J gave
   68,125 versus 6,319 and 303.5 versus 59.4 MiB. The streaming decoder
   retains different scratch, so subtracting those numbers alone would
   undercount destination faults. Input loading was outside the call.
2. For the same fresh pipeline, 268,385,295 bytes occupy at least 65,524
   4 KiB pages. A cold diagnostic versus a destination made resident
   beforehand differed by 65,515 faults at four workers and 65,526
   at ten (difference of medians). A separate comparison supplies the
   same allocation in both arms and changes just prior page writes.

In the second comparison, median paired differences over 12 pairs are
untouched minus prewritten. A positive difference means more time for the
untouched vector. The final column counts preparation in each arm. Each
column is summarized separately.

| Layout | Workers | Additional faults | Decode wall ms | System CPU ms | Wall with preparation ms |
|---|---:|---:|---:|---:|---:|
| D | 4 | 65,521 | +72.5 | +184.3 | −163.8 |
| J | 4 | 65,523 | +24.0 | +143.7 | −142.4 |
| D | 10 | 65,523 | +120.3 | +292.5 | −30.9 |
| J | 10 | 65,529 | +47.0 | +157.8 | −140.3 |

The fault delta is stable. The VM time per fault is not. Changes in user
CPU, scheduling noise and interactions with replay contribute to wall
differences. All four medians including preparation favor leaving first
writes in replay.

The physical requirement is writable storage for all caller-owned bytes
during the result's lifetime. A specific minor-fault count is a property
of this cold demand-paged setup. The public API gives the caller independent
ownership, with no point at which the decoder may assume the last result
can be overwritten. The page preparation comparison is a diagnostic only.

## What is left to remove

For wd256, the final ISIZE plus 323 bytes is sufficient. The ordinary
parallel path once calls fallible try_zeroed_vec, splits at committed lengths,
replays and hashes into those disjoint destinations, then truncates. It
requests initialized storage, with **zero explicit bulk resize bytes, zero
spill bytes and zero output growth** here. One anonymous writable mapping
of 268,386,304 bytes appears in the unmodified D trace. None of the
remaps is of that size. Scratch growth is separate. The allocation call
cost a median 10 µs at four workers in the price run. Neither allocator
bookkeeping nor moving output reclamation out of the clock can supply the
missing 3.18 ms. Result drop is already outside the API clock. At ten
workers in stock D it added 13.9 ms here, leaving 48.0 MiB resident with
scratch live.

An extra 256 MiB resident zeroing pass took 13.9 ms with four workers
in the standalone test. A resident copy from a hot 64 KiB source took
21.9 ms. Touching one byte per page cost 126.2 ms on new pages and
2.5 ms the second time, including scope overhead. VM timing was highly
variable. These medians price individual operations, without attributing
a bulk fill or final copy to the fitting path.

In contrast, gzip ISIZE describes only the final member modulo 2^32.
Here are medians from four-worker diagnostic calls. Reserve time includes
growth. Copy includes first writes into the destination. Free measures
releasing the individual spill buffers inside the decode. Output drop
measures the separate cost after return.

| Members | Spill MiB | Reserve ms | Copy ms | Free ms | Output drop ms |
|---|---:|---:|---:|---:|---:|
| wd256 alone | 0 | 0 | 0 | 0 | 7.39 |
| 2 B then remainder of 96 MiB | 0 | 0 | 0 | 0 | 6.67 |
| 2 × 48 MiB | 48 | 0.20 | 25.30 | 1.94 | 3.17 |
| 96 MiB then 2 B | 96 | 0.08 | 54.43 | 4.98 | 5.61 |
| wd256 then empty | 255.95 | 0.10 | 170.47 | 12.19 | 14.19 |
| wd256 in near-halves | 134.76 | 1.36 | 216.30 | 4.41 | 8.63 |
| split Silesia | 97.21 | 0.35 | 41.33 | 3.85 | 6.40 |

For wd256 then empty, stock allocated 39 spill buffers and recorded
134,153 faults. Supplying the exact total before decode removed all
39 and reduced the count to 68,588. The oracle depends on ground truth
that gzip does not provide in advance. Guessing from possible headers
would give unverified bytes control over placement and reservation.

## Frozen experiment and independent timing

When the very first chunk of a stretch cannot fit, no final slices have
been lent to workers. The trial lends one worker exclusive access to
the Vec, adopts the first spill for an empty output, and appends ready
buffers in sequence outside the lock. A declined early reservation leaves
the remaining buffers for the end-of-scope stitch. Once any direct slice
is carved, this operation is unavailable. No extra worker, page advice,
allocator change or speculative output estimate is involved.

Four workers, 16 alternating pairs per cell. Throughput ratios above
one favor the trial. Brackets show paired log 95% intervals. Peak RSS
is median MiB, stock to trial.

| Shape | Forecast | D ratio | D RSS | J ratio | J RSS |
|---|---:|---:|---:|---:|---:|
| 96 MiB + 2 B | 1.17 | 1.326 [1.031, 1.707] | 130 → 160 | 1.094 [0.912, 1.312] | 130 → 161 |
| wd256 + empty | 1.26 | 1.007 [0.747, 1.358] | 314 → 401 | 1.245 [0.978, 1.584] | 314 → 365 |
| 2 × 48 MiB | 1.11 | 1.247 [1.003, 1.551] | 129 → 129 | 1.280 [1.010, 1.623] | 129 → 129 |
| Near-halves | 1.25 | 1.262 [0.935, 1.705] | 390 → 358 | 1.018 [0.781, 1.328] | 394 → 365 |

Neither designated exposure clears both layouts. Including output
drop gives D/J ratios of 1.317/1.087 for the tiny tail and 0.992/1.234
for the empty tail. The equal split is a secondary observation. It
cannot replace the two frozen cases.

A separate 12-pair check alternated identical stock calls (A/A) and
switched assembly off and on inside one executable per layout.

| Shape | D A/A | J A/A | D same binary | J same binary |
|---|---:|---:|---:|---:|
| wd256 | 1.069 | 0.970 | 1.031 [0.841, 1.263] | 0.906 [0.685, 1.198] |
| 96 MiB + 2 B | 0.976 | 1.036 | 1.101 [0.887, 1.365] | 1.042 [0.775, 1.400] |
| wd256 + empty | 1.191 | 1.027 | 1.022 [0.676, 1.546] | 1.069 [0.854, 1.337] |
| 2 × 48 MiB | 0.849 | 0.933 | 1.149 [0.785, 1.681] | 0.931 [0.720, 1.204] |

All A/A intervals include 1, but the spread of their point estimates
alone exceeds the target. No same-binary wall interval excludes 1.
The apparent equal-split gain fails to replicate across layouts. The
two-pair worker guards are useful for exactness, capacity and gross
RSS effects only.

## Why fewer faults did not guarantee lower memory

With wd256 then empty, four-worker D median faults fell from 134,156
to 112,656, yet peak RSS rose by 87 MiB. After dropping both output and
decoder, median RSS was still 58.3 versus 40.3 MiB. J gave 59.9 versus
40.3 MiB. The untimed large-mapping trace recorded 41 versus 8 writable
anonymous maps, 55 versus 24 unmaps and 11 versus 49 remaps, stock then
trial. The latter includes 38 incremental output expansions. This is
consistent with allocator reuse and retention. The trace cannot identify
every arena allocation. The assumption that dropping each buffer earlier
would release its pages immediately failed.

A separate capacity counterexample needs no timing argument. Concatenate
two copies of the 96 MiB Wikidata prefix, then a 65 MiB zero member.
Stock grows its initial 65 MiB plus margin to about 130 and then 260 MiB.
The trial reaches 192 MiB through exact reserves. The last member then
forces ordinary geometric growth to 384 MiB. Both return 257 MiB.
The remap trace confirms the growth steps, and the capacity difference
repeats in D and J with 4, 10, 16 and 20 workers. The single-worker
route stays at 260 MiB. Capacity consumes address space even if much
of it never contributes to RSS.

## Correctness and constrained runs

All 59 repository tests passed with the patch. Before timing, 13 inputs
× 5 worker counts × 2 layouts × 2 binaries produced 260 exact outputs.
The inputs include 4, 32, 96 and nearly 256 MiB of Wikidata, Silesia,
different member arrangements and the capacity counterexample. Twelve
malformed cases across the same worker counts and layouts gave 120
matching public errors including their text. This checks the sampled
inputs only. Resource failures differed.

The first RLIMIT_AS sweep used 190 paired runs. Both succeeded 36 times,
both returned OutOfMemory 141 times, and each arm alone succeeded twice.
All stock-only successes were the 544 MiB growth case in D and J. The
two trial-only successes were near-halves. Nine pairs had an abort in
one process and OutOfMemory in the other. Four stock and five trial
processes aborted under low limits, including alternative stack and
small allocation failures. Those are recorded verbatim, excluded from
successes, and left to the separate thread-start investigation.

The follow-up used new processes and alternated the arm order. It
repeated 544 MiB and tested higher limits to allow for extra worker
arenas at larger counts. Results below are **byte-exact successes** on
the three-member growth case. All other outcomes here were OutOfMemory.

| Workers | Address-space limits, MiB | Pairs | Stock | Trial |
|---:|---|---:|---:|---:|
| 4 | 544 | 24 | 19 | 0 |
| 10 | 928, 976, 1040 | 12 | 11 | 4 |
| 16 | 1312, 1360, 1424 | 12 | 8 | 0 |
| 20 | 1568, 1616, 1680 | 12 | 9 | 1 |

The trial lost 42 of 47 stock successes in these 60 targeted pairs.
Another 40 follow-up pairs covered empty and tiny tails at all five
worker counts. Of those, 28 succeeded in both arms and 12 failed in
both. These are targeted stress cells, not population failure rates.
One untimed syscall census ran concurrently with part of the four-worker
confirmation, in separate processes. No throughput claim uses that batch.
The guest cgroup reported no OOM kills.

There is no independent case for qualification. A future proposal would
have to cover the ordinary single-member cost inside the API clock and
keep both physical residency and subsequent growth bounded on these
counterexamples. No i9 run was queued.
