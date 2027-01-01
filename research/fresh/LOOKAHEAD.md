# Price a second structural change • before implementation

The isolated token side exit missed badly. Leave the kernel alone. Interior
advice alone misses the primary interval requirement, with 20-worker D
0.870 [0.750, 1.008] and J 0.845 [0.725, 0.984]. Preserve that verdict.
The incremental hypothesis is independent of the token loop.

**Avoid an entire second pass over the compressed input.** The large-file
automatic path scans for the next member in every interval before decoding,
solely to select the chunk size. This reads 40.10 MB on Wikidata and 68.24 MB
on Silesia, plus header lookalikes. It precedes allocation and useful decoding.
The decoder already has to verify the actual trailer on every member. In fresh
output the result is private until validation. Keep the early Horizon fallback
for a nearby header, use the small chunks for the first long member even if
another actually follows, and switch back to 1 MiB on verified continuation.
Do not retry the decoded prefix or change member history. Keep streaming
and explicit sizes exactly as they are. Continue searching for block starts,
including all recovery and crossing checks. This removes the global member
lookahead, not gzip validation. Test multi-member output and damage including
the new first-member policy. No scan-only shortcut on the streaming path.

At 40 GB/s the scan alone consumes 1.00/1.71 ms of bandwidth. Some traffic
hits cache or overlaps ordinary block search, and the loss of prefetching
can slow later work. Forecast 60% exposed, 0.60/1.02 ms at 20 workers.
Combined with the original page price this gives 4.05 ms on Wikidata,
10.80 GB/s. At 85% page recovery and full scan savings the upper scenario
is 5.62 ms or 11.52 GB/s. Require evidence for incremental improvement over
plain advice, not a more favorable release comparison by itself.

Before pricing a full build, compare the identical finder with and without
the scan in one binary, 12 mirrored trials, D and J. Require identical
boundaries on both files and a median paired reduction of at least 0.5 ms
at 4 and 1 ms at 20 workers in both Wikidata layouts here. This 4-CPU VM
cannot predict physical scale. If met, compare base, hint, combined and
duplicate at 16 and 20 with 24 mirrored groups, 4 and 10 with eight. In
addition to the original 20-worker requirements, require >=2% incremental
wall improvement vs hint **in each layout**, pooled log interval excluding
parity across layouts (average paired log ratios per round), supporting
CPU and no material guard concerns. Require fresh output checks, first
member fallback, physical storage and pressure checks, and all original
breadth guards for the new candidate. One decision, no tuning the worker
count, threshold or endpoints. If missed, stop. No workstation action.

## Stop before integration

[Same-binary results](data/find.txt). The 153 Wikidata and 260 Silesia intervals
matched exactly on every call. At 20 workers the median paired saving on
Wikidata was 2.545 and 2.650 ms here, though the ordinary ratio interval
spans parity. At four workers J saved 1.590 ms but D only **0.405 ms**,
below the 0.5 ms minimum. This is the median of the within-pair differences
of two-call arithmetic means, not the difference of the two marginal medians.
The latter would reverse the decision. Keep the paired measure. No decoder
change, no alteration to multi-member policy, no combined timing. The VM
numbers cannot be imputed to the i9.
