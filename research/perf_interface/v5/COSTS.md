# From a compressed chunk to predicted time

The [sealed model](MODEL.md) describes the algorithm. This note
works through its prices, then compares them with observations. All
numbers used for prediction come from [CP28](../evidence/v5/frozen/seal.json).
The [accounting ledgers](../evidence/v5/audit/) expose the individual
charges, bounds and rescheduled alternatives.

## One hot service

The calibration target is a warm **stage** in VM cycles. The two
layout times enter through their geometric mean and a measured rate
of 3.5856445 cycles/ns. The [estimator](services.py) uses nonnegative
least squares. Weight by the reciprocal of the larger of the measured
time and the stage median, normalize each column, apply ridge penalty
0.01 and repeat with Huber weights for five solves. The 31 services
have 281 [unit prices](../evidence/v5/audit/hot_units.tsv). Leaving out
each of the ten training inputs tests sensitivity to the examples.
Among 1,005 M3a first-pass rows the median absolute error on omitted
inputs is 5.46% and the 90th percentile is 29.71%. This is a check on
the calibration design, which was developed using those data.

Take the first W3 chunk on `wd-64` with the 1 MiB setting. Its
[bit range](../evidence/v5/geometry.jsonl) is [80, 8,415,966), giving
1,051,985.75 coded bytes. There are no stored bytes. Use the `m3_p1`
vector of [18 coefficients](../evidence/v5/frozen/services.json).

| Term | Count | VM cycles per unit | Million cycles |
|---|---:|---:|---:|
| Blocks | 198 | 4,452.925 | 0.882 |
| Coded bytes | 1,051,985.75 | 2.34277 | 2.465 |
| Huffman literals | 626,312 | 4.82118 | 3.020 |
| Matches | 246,136 | 3.45560 | 0.851 |
| Wide matches | 53,848 | 73.84977 | 3.977 |
| Copy bytes | 7,198,398 | 0.22943 | 1.652 |
| Remaining 12 terms together | | | 8.645 |
| **Full dot product** | | | **21.490** |

A wide match counts as a match as well. These coefficients price
correlated features jointly. For instance, removing one training input
moves the block coefficient between 2,296 and 5,449 cycles, while the
whole chunk stays between 21.262 and 22.035 million cycles. The central
hot time is 5.993 ms on the VM. No observed time for `wd-64` enters it.

## Instruction dependencies and memory parallelism

The [trace](../evidence/v5/calibration/trace.json) covers 12,165,230,499
text instructions from three calibration inputs. Of 2,279,699 eligible
2,048-instruction windows, 624 were retained across 78 input, route and
symbol combinations. Dynamic paths drive both the dependency walk
and cache simulation. The [processor calculation](transfer.py) uses
LLVM MCA 19, symbolic register, flags, address and store dependencies,
a finite reorder buffer and separate branch projectors.

For example, read the `cal5-packets / w3 / m3_p1 / i9` row of
[projected CPI](../evidence/v5/audit/projected_cpi.tsv). All amounts
below are cycles per instruction.

* The issue floor after fusion and resource checks is 0.244509.
  Execution adds 0.022998 above throughput. The longest chain gives
  0.342285 and the finite-window interval 0.344594. Only the excess
  over 0.267507 is charged to dependencies, **0.077087**. The total
  core price is 0.344594.
* Predicted branch misses add 0.027197. The VM long-pattern differential
  is 21.06 cycles per assumed miss. The i9 assumption is 16 cycles.
* The cache model groups 42,864 irregular L2 requests into 35,327
  waves and 6,118 LLC requests into 3,687. Each wave pays the latency
  above L1 once. The L2 and LLC charges are 0.003066 and 0.001896.
  This example has no irregular DRAM waves. Serializing every irregular
  fill would add 0.001904. The grouping windows are 128 instructions
  on a solo core and 64 on a paired i9 thread. The limits are 16,
  12 and 6 lines per wave on VM, solo i9 and paired i9.
* Total i9 CPI is 0.376753, against 0.335966 on the VM. Each target
  component is divided by that **VM total** before multiplying by
  measured VM service. This preserves the full measured price on the VM.
  Taking medians by input, then across inputs, with normalization to
  the median total gives the final transfer.

For each 1,000 VM cycles the [transfer table](../evidence/v5/audit/service_per_1000_vm_cycles.tsv)
gives the following cycle costs. The last column shows the explicit
paired execution penalty already included in the paired total. Other
differences include private-cache pressure and normalization.

| Service | VM dependency increment | i9 solo | i9 paired | Paired execution penalty |
|---|---:|---:|---:|---:|
| M0 first pass | 94 | 1,056 | 1,497 | 320 |
| M3a first pass | 91 | 1,154 | 1,830 | 496 |
| W5 high first pass | 41 | 1,145 | 1,992 | 559 |
| W6 high first pass | 58 | 1,134 | 2,073 | 584 |
| W6 direct suffix | 89 | 1,139 | 1,889 | 534 |
| M3a replay | 0 | 1,447 | 2,748 | 1,082 |

The extra dependency price on the four i9 first passes falls to zero
after aggregation. The individual path above illustrates what a median
can obscure. Other i9 services such as the W6 suffix retain a dependency
charge. Cache overlap also differs by path. For W6 high first pass,
serializing fills adds 28.44 cycles per 1,000 on solo i9 and 50.77
when paired. Branch misses, overlap groups and sibling collisions
are projections. No target decoder PMU counts were used.

## Sharing resources

[Independent i9 primitives](i9_primitives.json) from
[`mibz2@48b9d0e9`](https://github.com/lmmx/mibz2/tree/48b9d0e9b3f21e2de0da6d155372022973d15e5e)
supply the frequency curve, LLC queue, chase bandwidth, stream rates
and incremental base-page cost. [Machine derivation](machine.py)
records which quantities come from the VM. The [engine](engine.py)
recomputes rates on each job completion, page transition and arrival.

* Let C be solo CPI and S the occupied part on the limiting shared
  resource. Independent occupancies collide with probability (S/C)².
  Paired time is at least the maximum of C + S²/C, 2S and the narrower
  core estimate. Increase private-cache charges where the paired
  simulation warrants it. Assume spreading across ten cores, so 12
  active threads have four sharing a core with another thread and
  20 have all threads paired. The guest twin probe could not identify
  this effect. The first chunk above costs 24.799 million solo i9 cycles,
  or 4.684 ms at 5.294 GHz. Under continuous pairing at 4.881 GHz the
  same service takes 8.056 ms, before shared bandwidth limits.
* The observed LLC curve ranges from 0.97 outstanding lines at 11.02 ns
  to 71.04 at 24.55 ns. Divide outstanding lines by latency. The peak
  is **3.514 lines/ns** at 54.96 lines and 15.64 ns. Interpolate only
  on the rising rate branch. Apply additional wait to uncovered waves
  and cap aggregate service at the peak.
* One DRAM chain measures 81 ns/load. Ten-worker chase rates are
  7.10, 13.75 and 22.8 GB/s for 1, 4 and 32 lanes per worker. Use the
  estimated irregular lines per wave, clamped at 12 on the i9, with
  both single-core and package limits. Read rates at 1, 4, 10 and 20
  workers are 21.07, 35.80, 32.95 and 30.90 GB/s. Logical write
  rates are 16.79 and 16.14 GB/s at one and ten. Allocate each limit
  by max-min sharing. A compute-bound task gives up its unused share.
  Only uncovered elapsed time appears as a capacity cost.

## Scheduling and fresh output

For a thread launch, transfer VM ns by 3.5856445 / 5.294 to preserve
cycles. Predicted first ready, issue, join and wake times are 29.67,
12.16, 10.77 and 6.09 µs. A cache-line handoff costs 25.15 ns.
Worker j, numbered from zero, can begin after first ready + j × issue.
The caller is available after N issues. Wake and broadcast demand
apply at redispatch. Credits limit retained work. A replay releases a
token credit and ordered output releases its own credit. The dependency
graph changes with decoder, geometry and boundary.

For each 4 KiB page, subtract populated-copy cost from the total fresh
service. At one worker this gives 3,725 + 1,013 − 1,379 = **3,359 cycles**.
At ten it gives 4,270 + 1,053 − 2,133 = **3,190 cycles**. Fresh traffic
uses (1.05 + 4.12) / (4.01 + 3.99) = 0.64625 of populated traffic.
Transfer the VM huge-page to base-page cost ratio to obtain 744.7 and
707.2 cycles per 4 KiB equivalent. Each 2 MiB extent is installed
once. The [28,448 VM store observations](README.md#concurrent-first-writes)
supply an arrival-gap curve for extra attempts. The target rate of
successful promotion and the target race curve are unknown.

Auxiliary vectors use their own lifetimes and are freed inside the
call. Output release is charged separately at **0.024078 ns/byte**
for 4 KiB and **0.000968 ns/byte** for THP. Both are transferred
from the VM. The low-thread split also has a serial zero fill before
launch. These operations can compete for bandwidth.

### The whole W3 call

Return to `wd-64`, M3a, ten threads, 1 MiB, fresh 4 KiB. Follow the
[forecast](../evidence/v5/audit/i9_walls.tsv) and its
[measured endpoint](../evidence/v5/readback/walls.tsv) in default layout.

* All ten first passes sum to 44.704 ms at solo turbo. Total hot work
  is 57.681 ms. For each phase, compute the slot floor, the tighter
  caller and worker restriction and the longest precedence chain.
  Summing the successive increments over phases gives 5.424 + 0.524
  + 0.485 = **6.433 ms** as a lower bound. These are constraints on
  the schedule, never overheads to add to a predicted wall.
* The plan has 51 tasks, 29 worker launches across phases, 16,382
  output pages and 4,969 auxiliary pages. The realized critical path
  takes **9.737 ms**. Its first pass occupies 5.429 ms and replay
  3.262 ms. In a separate partition of the same time, output and
  auxiliary first writes occupy 1.250 and 0.382 ms, capacity 0.668 ms
  and uncovered launch and join 0.292 ms.
* The observed call is **12.366 ms**. The forecast spends 82.135 ms
  of busy time at 8.44 slots. Process CPU is 91.291 ms at 7.38 CPU
  seconds per wall second. Both differences make the forecast too fast.
  Adding the release price for 67,098,931 bytes gives 11.353 ms
  inclusive. The median of paired call plus release is 15.518 ms.
  Median release alone is 2.990 ms. The medians need not add.
* With THP the plan installs 32 extents and predicts no duplicate
  faults for this setting. It gives 9.589 ms API and 9.654 ms
  inclusive. Observed times are 13.379 and 13.506 ms. The forecast
  misses the direction of the call change even though it correctly
  predicts a saving on the inclusive boundary.

Across the 48 W3 API positions at 20 threads, the mean modeled shares
are 27.56% capacity, 4.50% explicit SMT, 4.55% launch and join, and
0.05% wake and synchronization together. The precedence increment
alone represents another 12.17% of wall in the **lower-bound**
calculation. The [placement check](PLACEMENT_RESULTS.md) exposes a
case where the model charges almost nothing for extra idle workers.
The [earlier qualification](QUALIFICATION.md) shows that fresh vector
allocation and new physical page faults can also diverge.

### A close W6 versus W5 comparison

In [panel 22](registration_w6.json), `heldout-docs` at ten threads,
1 MiB, streaming in default layout, W6 and W5 high-thread scan 16
intervals each. Their paths produce 14 and 15 surviving chunks and
three and two discarded starts, respectively.

| Quantity | W6 | W5 high |
|---|---:|---:|
| Hot schedule lower bound, ms | 5.192 | 7.142 |
| Critical first pass, ms | 5.103 | 7.190 |
| Critical member scan, ms | 0.349 | 1.491 |
| Predicted busy time / observed CPU, ms | 42.588 / 52.868 | 41.418 / 42.131 |
| Predicted slots / observed CPU per wall | 6.23 / 4.82 | 4.04 / 3.60 |
| Predicted / observed wall, ms | 6.840 / 10.971 | 10.253 / 11.694 |

The predicted W5/W6 ratio is 1.499. The observed ratio is 1.066.
The direction is correct but the gain is overstated. The W6 busy
time deficit and excess assumed concurrency act together. Neither
arm incurs an explicit sibling penalty at ten active workers. See the
[matched log-ratio partition](ATTRIBUTION.md#ratios) across all inputs.

## Rescheduling tests

Each entry gives **median absolute wall error / correct forced signs**.
There are 320, 374 and 454 wall positions and 160, 232 and 404 pairs.
The middle column includes controls and the invalid stored route.
The first three alternatives stress individual assumptions. The rest
are the diagnostic removals in [the fixed design](uncertainty.py).
All rerun the schedule. A dash indicates an inapplicable experiment.

| Scenario | Primary W3 | W6 registration | New VM |
|---|---:|---:|---:|
| `central` | 27.12% / 156 | 22.30% / 210 | 15.59% / 361 |
| `serialized_fills` | 26.73% / 156 | 21.69% / 208 | 14.89% / 359 |
| `skip_discards` | 27.12% / 156 | 22.30% / 210 | 15.64% / 361 |
| `no_huge_races` | 27.26% / 156 | 22.30% / 210 | — |
| `no_dependency` | 27.12% / 156 | 22.30% / 210 | 18.81% / 361 |
| `no_branch` | 36.90% / 156 | 35.21% / 214 | 38.32% / 369 |
| `no_capacity` | 35.09% / 154 | 28.28% / 212 | 15.59% / 361 |
| `no_memory` | 37.33% / 154 | 32.01% / 212 | 20.15% / 359 |
| `no_launch` | 28.30% / 154 | 24.06% / 212 | 17.49% / 353 |
| `no_sync` | 27.13% / 156 | 22.31% / 212 | 15.66% / 361 |
| `no_scheduling` | 28.31% / 156 | 24.10% / 214 | 17.50% / 353 |
| `no_output_faults` | 28.98% / 156 | 26.14% / 210 | 24.46% / 361 |
| `no_aux_faults` | 32.56% / 140 | 25.07% / 210 | 18.39% / 357 |
| `no_teardown` | 31.44% / 156 | 24.94% / 210 | 17.08% / 357 |
| `no_page_or_release` | 40.63% / 132 | 32.51% / 210 | 28.46% / 357 |
| `no_transfer` | 31.15% / 160 | 28.96% / 208 | — |
| `no_smt` | 27.40% / 156 | 23.44% / 204 | — |

Removing capacity disables the shared ceilings and added LLC wait.
Removing memory also zeroes the projected L2, LLC and DRAM losses.
Removing dependencies affects the additional instruction charge,
leaving task precedence intact. Removing scheduling sets launch,
handoff and wake prices to zero while preserving the graph. The two
fault tests preserve ordinary writes. Teardown covers both auxiliary
and output release.

These changes cannot be added together. Even a fixed number of correct
signs can conceal swaps. For example, removing the dependency charge
flips 20 VM signs. Serializing irregular fills moves the VM wall median
below 15% while losing two forced hits and still missing both physical
targets. Selecting that scenario now would use the evaluation as
training. The only v5 estimate is the sealed center. See the
[full results](../evidence/v5/stability.json) for every sign count and
the [replay](STABILITY.md) for the independent check.
