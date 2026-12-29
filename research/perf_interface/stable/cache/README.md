# Stable cache timing probes

## The spent receipt

[CP57](../DIAGNOSIS.md) identifies five cache failures. In 128 KiB
spread mode the one-lane chronological half gap exceeds 20% in elapsed
and CPU. The two-lane alternating-pair gap exceeds 20% in elapsed. At
four lanes elapsed MAD exceeds 15%, and at ten lanes elapsed breaches
both MAD and chronological limits. They remain failures.

[Readback](readback.py) independently checks all 504 chase rows from
the same pinned archive. Median process CPU divided by lanes × elapsed
is a useful diagnostic of how different aggregate and critical-path
timings can be. A slight excess over one fits the nested clock
boundaries. The ratio includes coordination and any accounting error.

| Spread lanes | 128 KiB | 1 MiB | 8 MiB |
|---:|---:|---:|---:|
| 1 | 1.001 | 1.000 | 1.000 |
| 2 | 0.946 | 0.981 | 0.896 |
| 4 | 0.818 | 0.952 | 0.978 |
| 10 | 0.672 | 0.931 | 0.974 |
| 20 | 0.693 | 0.726 | 0.972 |

Every row had two minor faults and no major fault. At one lane, 128
KiB, seven observations have three involuntary switches. All seven
are in the eight longest elapsed observations. The other seventeen
have one switch. Long work can itself cross more scheduling boundaries.
The near-unity solo ratios also argue against a large interval wholly
descheduled. At ten spread lanes 128 KiB has 15.24% wall MAD against
4.67% process CPU MAD. Variation in the slowest lane could matter more
than the average. These counts identify neither the physical page
mapping nor the source of a stall. None of these ratios is a price.

## Probe

Build `chase.c` using GCC with `-O2 -std=gnu11 -pthread -Wall -Wextra
-Werror`. A fresh child accepts `chase BACKING KIB STEPS SEED OBS CPU...`.

* Use `base` for MADV_NOHUGEPAGE or `huge` for MADV_HUGEPAGE. Each
  pinned lane creates a private guarded mapping and touches one word
  per 64-byte line of a random cycle. Check every lane's exact VMA for
  zero or full AnonHugePages before and after timing. THP can reduce
  sensitivity to fragmentation and translation and can change the
  cache sets used. It changes the backing contract. VM page contiguity
  does not imply host physical contiguity.
* KIB is a power of two from 64 through 8192. THP rounds the allocation
  to at least 2048 KiB. Only KIB participates in the cycle. STEPS is a
  whole number of laps between 2¹⁸ and 2²⁵ loads per lane inclusive.
  SEED is 1 through 2³¹−1. Supply 1–20 distinct allowed CPU IDs.
* The caller walks lane zero. A barrier releases the team after one
  verified full lap per lane. The outer clocks include release and
  completion barriers, exclude setup and teardown, and end while all
  workers are alive. OBS 0 has no inner clocks. OBS 1 adds per-lane
  raw wall and thread CPU pairs around the walk. This separates
  reporting while alive from [worker exit](../cpu/PLAN.md).
* Output twelve integers in order, elapsed raw ns, monotonic ns,
  process CPU ns, usage ns, minor faults, major faults, voluntary and
  involuntary switches, total loads, total THP KiB, sum of inner wall
  ns and sum of inner CPU ns. Both inner sums are zero for OBS 0.
  `study.validate` checks the 128 KiB screen. [The interface](../interface.py)
  also handles other sizes.

The cycle constructor ports [mibz2's SplitMix64 shuffle and cyclic
linkage](https://github.com/lmmx/mibz2/blob/48b9d0e9b3f21e2de0da6d155372022973d15e5e/research/distillate/src/probe.rs).
Its source blob is `fe1bdbf10e6789b93161f93719026b261dbb5b8b`.
We retain all timings, check bounds and alignment on every link of the
warm lap and require the first return to zero at exactly the final
node. The timed walk uses volatile dependent loads and must close.

One reason to verify the entire tour is visible in the older local
[distillate probe](../../distillate/src/probe.rs). It starts at zero
and links the permutation as an ordered list. An interior zero can
overwrite its own outgoing edge, cutting the prefix off the reachable
cycle. [The test](test_cache.py) mirrors that builder without timing.
At 128, 1024 and 8192 KiB it reaches 692/2048, 5901/16384 and
9774/131072 lines. This finding is specific to that builder. The
[CP56 machine probe](../../v5/machine.c) closes a shuffled order
correctly and [#39](../../independent_i9/probe.c) checks a full cycle
built by insertion. Both remain unchanged.

## Development evidence

[CP58 protocol](PROTOCOL.md) and code at `40331e5` preceded the
[CP59 VM observations](vm/manifest.json). The 864 fresh processes took
23.03 s on this EPYC guest using vCPUs 0–3 with no cgroup throttling.
Each failure below affected replica B. A-only screening would have
missed all three unstable arms.

| Backing | Loads/lane | Failing width and elapsed check | Worst A/A p90 |
|---|---:|---|---:|
| Base | 2²⁰ | 2 alternating, 4 MAD and alternating | 61.11% |
| THP | 2²⁰ | 4 MAD | 54.38% |
| Base | 2²³ | None | 36.09% |
| THP | 2²³ | None | 29.33% |

The [screen](vm/review.json) chose THP with 2²³ loads. The longer
walk helped under both backing choices. The THP comparison on a VM
cannot identify the original failure's cause on an i9. The selected
case still has substantial same-work uncertainty. For instance,
the one-lane median absolute B/A elapsed error is 12.16%.

| Lanes | O/A median wall | O/A median CPU | A/A absolute wall median / p90 | Process / summed O thread CPU | O wall occupancy |
|---:|---:|---:|---:|---:|---:|
| 1 | 0.961 | 0.961 | 12.16% / 27.61% | 1.00019 | 99.99% |
| 2 | 1.045 | 1.028 | 8.38% / 23.30% | 1.00042 | 98.71% |
| 4 | 1.039 | 1.028 | 8.37% / 29.33% | 1.00050 | 94.92% |

O/A compares full launches, so these changes include run-to-run noise
as well as observer cost. Occupancy here is summed inner walk walls
divided by available lane-time. Each pair of observer readings
contributes to elapsed work. Close process and thread counters in O
cannot certify the unobserved A and B counters.

## Longer walks and adjacent replicas

[CP61](STRESS.md) at `2bf828d` froze a second schedule and an
independent random cycle. [Observed runtime](stress-vm/manifest.json)
was 89.93 s for 864 children, excluding lock waits. The cgroup
throttling counter rose **43 times across 22 of 24 blocks**. Block
counts cannot attribute the effect to any particular row. Retain all
observations, treat this as a stress diagnostic and keep it separate
from the first screen and [CP62 panel](../VALIDATION.md).

| Order | Loads/lane | Worst A/A p90 | Median error >8.5% | p90 >15% |
|---|---:|---:|---:|---:|
| Grouped | 2²³ | 41.86% | 3/6 | 6/6 |
| Separated | 2²³ | 37.37% | 5/6 | 6/6 |
| Grouped | 2²⁵ | 20.97% | 2/6 | 4/6 |
| Separated | 2²⁵ | 28.50% | 1/6 | 3/6 |

Each denominator counts three widths and two clocks. All four satisfy
the [development checks](stress-vm/review.json). **None** satisfies
the later 8.5% precision requirement on every width and clock.
Grouped 2²⁵ wins the prescribed worst-p90 comparison but still gives
9.97% elapsed and 9.99% CPU median absolute error at one lane.
Grouping by itself has no consistent advantage. Grouped 2²⁵ child
durations, including process and setup time, have medians of 152–167 ms
depending on width, versus 42–44 ms at 2²³. This is a meaningful cost
for a noisy result under throttling. Retain the original 2²³
development recommendation for independent validation.

## Replay

From this directory, using Python 3.10+ and GCC on x86-64 Linux

```sh
python3 -I study.py check vm
python3 -I stress.py check stress-vm
python3 -I test_cache.py
python3 -I readback.py
```

The last command requires the pinned Git evidence object at
`9d395291` and checks its outer digest. It reads only the raw JSONL
member. [CP57](../DIAGNOSIS.md) separately reproduces the official
refusal. The two study checks recompute scorecards from ordered raw
samples without executing trials. The tests also exercise argument
rejection and cycle construction with a deliberate early closure,
outside any timed boundary. Keep the data files paired with their
frozen sources. The manifest digests detect changes to inputs,
without authenticating the host. Neither study authorizes a physical
run or changes existing estimates.
