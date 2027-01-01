# Where the next millisecond would have to come from

The first pass remains the expensive dependency. It must determine the next bit position, classify the code and maintain two live outputs, the token sequence and symbolic history. The new replay saves work, but shortening that pass alone would now require an implausibly large change to reach 12 GB/s. The paired root reduced dependent lookups without materially reducing the time spent maintaining both outputs.

## Useful work and traffic

[Account reconstructed from receipts](data/account.json) · [surplus by route](RESULTS.md#logical-traffic) · [storage witnesses](../resource_model/README.md#discharged-semantic-and-lifetime-proof-obligations)

For 153 Wikidata chunks, 22,325,282 literals and 9,672,603 matches deliver 268,385,295 bytes. The matches account for 246,060,013 of them. The split tape contains 9,672,716 four-byte commands, including 113 literal-only commands, and the literals. It costs 61.02 MB each way. The live match sources and destinations alone account for 984.24 MB in symbolic history and 492.12 MB in byte replay. Symbolic literal stores add 44.65 MB. Rewinds read and write 528.74 MB of symbolic history. CRC sees 268.39 MB. These are decimal logical bytes. Cache reuse, bulk copies, allocation, input, output delivery and extra writes make a sum of these terms unsuitable as a memory-bandwidth estimate.

The 152 non-final windows expose 4,980,736 entries, including 2,192,352 markers. The sum of distinct marker origins within chunks is only 24,863. That sparsity makes compact handoff tempting. But the entire ordered handoff is only 1.676 ms of **summed** service, and halving it in the current schedule saves 0.200 ms at 16 workers. Even a [counterfactual history oracle](PACKET.md) saved only 12.6% of isolated first-pass time, with reset and bookkeeping retained. A real replacement has to discover and preserve the live origins.

The [0.1.5 groups](https://github.com/lmmx/upigz/blob/36319fbcd16c8531236ad18d2784dff86f743d81/research/decode_budget/COPIES.md) amortized span checks within a match. The new [four-command packet](../../src/decode/replay.rs#L240) covers 8,861,120 worker commands, 91.6% of the tape. An all-striped replay would cover 8,961,884 instead. The live source test finds just 19,363 self-references. Of those, distances of at least 64 permit a group at a time. The two linear buffers allow a stale **suffix** between stores. Modulo aliasing could clobber a live **prefix**. The previous witnesses and the candidate's [poison and origin checks](CHECKS.md) address different parts of that obligation.

One real cost is more speculative work. Including both first pass and worker replay, surplus read/write volume rises from 2,755.22 to 3,081.78 MB on Wikidata and 5,803.85 to 6,385.19 MB on Silesia. These totals include literal traffic. The striped variant replaces worker replay where used. No extra output, token or stripe allocation is requested by this design.

## Instruction and cache account

One [Cachegrind capture per arm](data/cache/) of the 4-worker Wikidata History driver. Four workers use 1 MiB input chunks, while the isolated 153-chunk account uses 256 KiB. The simulation serializes the threads through one 32 KiB data cache and a 256 KiB second cache. Work assignment changes, particularly between caller and worker replays. There are no hardware counters here.

The [function partition](account.py) charges the out-of-line u16 overlap routine to the first pass and the byte overlap to replay. It includes table preparation and the root join. All costs appear once. Counts in millions.

| Machine functions | Instructions 0.1.5 | Packet + snapshot | Combined | Combined minus 0.1.5 | Conditional misses 0.1.5 → combined | Second data misses 0.1.5 → combined |
|---|---:|---:|---:|---:|---:|---:|
| First pass | 1,875.35 | 1,841.06 | 1,917.74 | +42.39 | 13.57 → 13.39 | 2.31 → 2.52 |
| Byte replay | 561.99 | 432.22 | 432.24 | −129.75 | 3.51 → 2.46 | 2.96 → 3.85 |
| CRC | 79.83 | 79.86 | 79.86 | +0.02 | 0.01 → 0.01 | 0.003 → 0.007 |
| Reverse scan | 59.34 | 33.82 | 40.28 | −19.06 | 0.003 → 0.002 | 0.05 → 0.06 |
| Unresolved symbols | 325.62 | 308.26 | 309.24 | −16.38 | 0.54 → 0.34 | 0.73 → 0.97 |
| Other | 25.44 | 26.92 | 26.86 | +1.42 | 0.33 → 0.33 | 0.06 → 0.09 |
| **Whole process** | **2,927.56** | **2,722.15** | **2,806.21** | **−121.36** | **17.97 → 16.52** | **6.11 → 7.50** |

The two targeted groups save 87.36M instructions together. The reverse scan and unattributed code also differ. Give the change no design credit for those differences. The measured whole-process count falls 4.15%. Read references fall from 856.28M to 776.08M, write references from 551.43M to 544.27M. Wider operations can move more bytes with fewer references. D1 misses decline from 37.12M to 35.68M. At 64 bytes per miss the fill proxies move from 2.376 to 2.283 GB and from 391 to 480 MB respectively. This excludes writebacks. The second-cache increase and greater surplus make extrapolation to SMT particularly uncertain.

Code placement is another cost. In the ordinary History executables `.text` grows from 445,757 to 452,701 bytes. `nm -CS --radix=d` shows the first-pass body shrinking from 5,746 to 5,166 bytes while the two replay bodies grow from 3,570 to 5,097 and 5,225 to 6,334. The new overlap helpers take 606 and 1,757 bytes and the join 654. [Binary identities](data/binaries.json).

## Why the forecast missed

The [pre-data price](BROADCAST.md) assumed that shortening the serial lookups and removing unpredictable branches would pay for construction. It targeted 6M joins and 2M fewer mispredictions. The new root delivers **7,337,880** joins, reducing 41.678M code decisions including distances to 34.340M. The three literal tests alone fall from 32.00M to 24.67M. But their [simulated misses](data/combo.json) fall from only 9.51M to 9.23M. The refill test adds about 0.30M misses vs the packet arm. The builder adds 0.55M. The full first pass has 0.57M more conditional misses than packet alone.

The width-factored builder costs 34.75M instructions, far better than 391M for the rejected scalar composition. Yet the first-pass body goes from 1,718M with packets to 1,760M when pairs are added. Variable counts still require two cursor updates, ring widening, capacity checks, truncation and bit refill. The combined first pass costs 76.67M more instructions than packet alone. At the pricing assumptions of three instructions per cycle and 15 cycles per miss, that is about 26M cycles of instruction throughput and 9M cycles of branch pressure. A gross seven-cycle latency saving per eliminated lookup would be about 51M cycles **if fully exposed**. These quantities overlap. They cannot be added into a cycles prediction. Much of the eliminated work was predictable or overlapped with stores. On Silesia there are only 457,827 joins in 63.99M decisions, while the setup and stores remain.

The [register accumulation test](EMIT.md) directly tested whether deleting the repeated commits could rescue that cost. It lost on the frozen threshold. The evidence favors the replay mechanism. It does not establish that the join is independently profitable on the i9.

## What is exposed

Two different questions need separate clocks.

1. **What was the next output waiting for on the VM?** The [instrumented trace](data/trace.jsonl.gz) partitions each gap between ordered retirements by the state of the earliest outstanding chunk. Each interval enters exactly once. Service that finished before the previous chunk retired adds zero. Each number below is the mean of four calls, in elapsed ms. [All 16 cells and all states](data/exposure.txt).
2. **Which events set the modeled finish time?** The [critical path calculation](critical.py) carries costs through the original bounded event simulation. A worker may have been busy on a different chunk before it could start this one. The chain includes that dependency. The following trace does not. Neither measure attributes physical i9 cycles to stages.

| Wikidata VM | Horizon | Before start | First pass | Before commit | Commit | Before replay | Replay | Before write | Retire |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4T release | 94.447 | 1.767 | 25.174 | 0.155 | 0.324 | 0.288 | 61.489 | 4.907 | 0.344 |
| 4T combined | 85.941 | 1.540 | 27.605 | 0.179 | 0.379 | 0.285 | 50.897 | 4.662 | 0.394 |
| 16T release | 119.769 | 7.507 | 22.742 | 1.074 | 0.288 | 1.503 | 40.535 | 44.111 | 2.009 |
| 16T combined | 103.818 | 5.972 | 18.548 | 1.164 | 0.192 | 4.821 | 25.663 | 43.404 | 4.054 |

The horizon excludes trailing join and trailer work. Before-write time is the gap from a worker result becoming ready, or previous retirement if later, to its ordered write. It includes preemption and competition for the caller. At 16 workers with four CPUs the 44 ms alone exceeds the entire i9 call. It is not a recoverable i9 wait. Even the direction of the replay contribution changes between 16 and 20 on this VM. The 4T reduction mostly occurs while the next chunk is replaying. Neither observation motivates a scheduler change.

## Transferring service to the published curve

Use the [previous measured comparison](https://github.com/lmmx/upigz/blob/36319fbcd16c8531236ad18d2784dff86f743d81/research/decode_budget/RECEIPTS.md) as one calibration check. For the earlier fixed-group improvement, 3.59 ms modeled at 20 workers compared with 3.533 and 3.251 ms saved in two physical runs. This is a precedent for the model class, not an error bound for another kernel.

[price.py](price.py) uses the released 153-chunk m1 samples, with summed medians of 204.576 ms first pass, 1.676 ms ordered handoff, 60.870 ms worker replay including CRC **or** 61.018 ms striped replay, and 0.060 ms combining CRCs. A standalone checksum diagnostic must not be charged twice. These serialized times set proportions. Scale service to the productive CPU allowance and rerun the unchanged queue model. At 16 workers that means 20 token slots, six output buffers and the existing ordered handoff. Hold the residual fixed.

Physical recheck occupancy was 9.374 and 15.679 CPU-equivalents for 10 and 20 workers. Multiplying the unused fraction by published wall time yields 1.76 and 5.45 ms of equivalent unused capacity, with caller CPU counted as busy. That estimate is not additional to the residual. For 16 use 12.543, 13.525 and 14.998 active CPU scenarios from endpoint shares and interpolation. Cross 83%, 91% and 96% useful fractions with replay multipliers 0.9, 1 and 1.2 and both head-tie choices. [Reproduction and assumptions](METHOD.md).

| Workers | 0.1.5 wall ms | Useful CPU-ms | Residual ms | Forecast saving ms | Saving with observed services ms | Projected GB/s |
|---|---:|---:|---:|---:|---:|---:|
| 10 | 28.130 | 239.95 | 3.531 | 2.765 | 1.182 (0.914–1.617) | 9.959 |
| 16 | 25.189 | 310.02 | 4.479 | 2.292 | 1.056 (0.776–1.410) | 11.121 |
| 20 | 25.212 | 359.73 | 5.315 | 2.139 | 0.879 (0.703–1.221) | 11.029 |

Medians and full scenario ranges. No i9 candidate observations. The forecast used 10% less first-pass service and 15% less replay. [Isolated, same boundaries](data/confirm-stages.txt) measured 213.345 → 208.994 ms first pass, 1.753 → 1.723 ms handoff, 68.062 → 58.937 ms worker replay and 64.132 → 55.705 ms striped. Use ratios 0.979605 and 0.865938 for the two changed services, with handoff held constant and the replay ratio applied to either route. Silesia gave 287.189 → 300.668, 3.235 → 3.108, 89.827 → 83.901 and 84.484 → 68.605 ms respectively.

At 16 workers the [modeled service path](data/critical.json) goes from 20.710 to 19.651 ms. The individual median first-pass contributions are 16.237 → 15.011 ms, replay 4.186 → 4.088 ms and handoff 0.308 → 0.325 ms. The medians come from different cases. Directly comparing those component medians would overstate first-pass savings because the binding events change. On the original chain the two service ratios save a median 0.877 ms. Recomputing each schedule adds a median 0.205 ms per case compared with that fixed-chain approximation. In separate interventions the observed first-pass reduction alone saves 0.308 ms and replay alone 0.787 ms. Half transfer of both saves 0.625 ms. The combined figure is from a new simulation, not a sum of isolated savings.

## How much confidence to place in 11.121

The four blocks of the stage diagnostic ran in release, candidate, candidate, release order, five rounds each. The main estimate uses **all** ten rounds per arm. A [post-measurement sensitivity check](data/sensitivity.json) applies the same service model to the two halves independently. The first two blocks imply a median loss of 0.495 ms, the last two a gain of 2.204 ms. Omitting the same round position from each of the four blocks gives five median savings ranging from −0.084 to +2.059 ms. Neither half nor any of these deletion checks reaches 12 in any modeled case. No sample has been removed from the main calculation. There are too few independent blocks to convert these sensitivities into a confidence interval.

In the full projection, six of 54 scenarios reach 5% lower wall time, zero reach 12 GB/s. The grid is deliberately varied, not sampled from a distribution. A scenario count is not a probability. The larger 7–9% native VM improvements in the History driver could reflect the greater exposure of replay, different resource sharing, layout and order effects. The separate VM contract screen gives 4.4% at 16 with a wide interval. These cannot establish the realized i9 gain.

[One-percentage-point grid](sensitivity.py), first point whose saving reaches 2.82323 ms. Read columns separately. Queue transitions can make the response locally nonmonotone.

| Changed service vs 0.1.5 | First case to reach 12 | Median reaches 12 | All cases reach 12 |
|---|---:|---:|---:|
| First pass alone | 15% | 19% | 24% |
| First pass with observed replay | 11% | 14% | 19% |
| Replay with observed first pass | 34% | 49% | None through 70% |

With observed replay the median savings at 13% and 14% shorter first pass are 2.667 and 2.880 ms. The present gain leaves 1.767 ms still to find. A plausible next design has to remove a substantial part of the first pass **including** the cost of producing commands and maintaining live history. Folding another predictable branch or shaving a fraction of handoff has insufficient budget.
