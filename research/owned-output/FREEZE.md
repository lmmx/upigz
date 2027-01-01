# Fresh output investigation • pre-implementation decision

2027-01-01 UTC. Started 10:48, reassess at 11:48 if still live, hard stop
12:18 without independent evidence. VM only. No i9 request. Base v0.1.5
82faf6d60cc887c1d3dec695ffca30dd523f5ca1 matches the published .cargo_vcs_info.json
and unpacked src and lock, crate SHA-256
31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197.
This commit contains pricing instrumentation and observations only.

## Price

268385295 bytes at 7.68 vs 9.57 decimal GB/s is 34.95 vs 28.04 ms.
10% throughput needs 3.18 ms saved (46% of the gap). At 94% of ten
workers that corresponds to about 30 CPU-ms or 0.46 µs per 4 KiB page
if completely parallel. The two contracts do different work. Their
difference is not a measurement of the cost of page faults.

See data/price.jsonl and summary.py price. Four-worker wd256 cold vs
resident median is 144.94 vs 118.71 ms on this noisy four-CPU quota.
The latter omits 91.44 ms of serial preparation. The 65,515 fault
difference tracks the 65,524 output pages. Output allocation takes
10 µs median, there is no explicit bulk initialization after calloc,
no staging copy, no reserve/growth and the 7.39 ms drop is outside
decode. Ten workers remove 65,526 faults in the same counterfactual.
data/pages.txt separately prices sparse writes, resident zeroing,
copy and release. Even a free allocation cannot pay. Prewriting
unchanged pages still pays for their first write. Holding the last
output, changing allocator or mapping policy, forcing residency from
untrusted hints, and moving work out of the clock are excluded.
Forecast zero structural speedup on this single member, so no primary
qualification case. Check for regressions.

## One remaining exposed case

If a whole parallel stretch spills from its very first chunk, there are
no borrowed output slices. Keep exclusive access to the result vector.
Let a replay worker take that access temporarily to append consecutive
ready spills outside the mutex while remaining chunks run. Transfer
the first buffer when the output is empty. Grow only by confirmed bytes,
fallibly, and release copied buffers immediately. Defer to the ordinary
end-of-scope stitch on early reserve refusal. Keep ordered CRC and error
handling, same worker count, no new buffer pools. Leave partial spills,
the normal direct placement algorithm and other routes alone. No
guesses from future headers. Test this as a separate research patch.

Median per-call share f of serial stitch copy + buffer release for runs
of >=3 spill chunks on 4 workers, and forecast speedup 1/(1-0.5f).
Half overlap is a hypothesis allowing for lost worker time, extra
reserves, lag and memory contention. Typical 4-worker CPU cost alone
consumes 1/4 of the fully parallel wall saving. The size oracle models
removing spill altogether and is optimistic. The actual arm still copies.

| input | f | forecast |
|---|---:|---:|
| 96 MiB + 2 B (tiny) | .291 | 1.17 |
| wd256 + empty (empty) | .411 | 1.26 |
| two near-halves (halves) | .403 | 1.25 |
| two 48 MiB (equal) | .204 | 1.11 |

Forecast near parity where no long whole-stretch spill is exposed,
including a tiny *first* member. Predict no additional output pages or
peak RSS. Growth may stress tight limits, especially while scratch is
live. Reject on any reproducible memory regression or new failure.
Shorter cases and split Silesia are guards. The VM price sample is small
and timing variation is large. Use independent pairs for the decision.

## Decision before running the intervention

* Require exact bytes before timing and exact observed stock errors,
  including malformed members. Independent cold processes. Count
  output drop separately and check inclusive time. No change to API,
  allocator, decoder kernels, thread startup, streaming or worker count.
* Use 4-worker tiny and empty as the exposed pair. Require >=1.10
  geometric mean throughput ratio **each** in both D (v3) and J
  (same plus release JCC alignment), with paired log 95% lower bound
  above 1. Use 16 alternating pairs per cell and check A/A and
  same-binary enable/disable if gain survives. Confirm on halves or
  equal. If too noisy for independent evidence, STOP. No single-member
  claim from concatenations.
* Check 1/4/10/16/20, both layouts, varied sizes and member distributions,
  cold peak RSS, returned capacity and finite RLIMIT_AS including tight
  successes. Inspect high-water deltas and repeat suspect failures.
  Any consistent regression in memory, correctness or ordinary fresh
  performance blocks advancement, irrespective of exposed speed.
* Stop on disqualification after collecting guards. No i9 slot or
  integration before independent review of an exact head. Do not
  continue tuning a failed arm.
