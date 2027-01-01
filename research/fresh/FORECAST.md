# First price, before implementation

Read [the prior i9 samples](data/i9.txt) with receipt.py. Arithmetic means after warmup of
the 0.1.5 source arm (src e41cd979e57fbaff517f6beaa05e81945743b290), not a new baseline
or measurements from the release scaling run. The [diagnostic log](data/base.txt) separates
first touch from replay by writing a byte per 4096 bytes just before reconstruction inside
the API. At 4T on Wikidata, during these short, very noisy VM runs, the touched arm spent
239 ms summed in touch and 201 + 12 ms in byte work and its CRC. Ordinary replay including
faults spent 393 + 17. The allocation itself took 11–44 µs. At 20 VM workers all service
timers include descheduling. No direct transfer of these measurements.

Physical fresh minus streaming at 20 was +117.05 CPU-ms, **minus** 2.15 ms in equivalent
unused capacity, net +3.70 ms wall. The formulas are CPU / 20 and wall − CPU / 20.
At 10 the excess was 64.32 CPU-ms and +0.50 ms idle. This includes different output
traffic, worker mix, contention and scratch, not simply fault latency. At 20 the difference
in minor faults is 61,290. Even reclaiming every idle slot saves only 3.33 ms at equal CPU
cost. The old 20T release comparison needs 4.51 ms. The 9.97 ms after return belongs only
in the inclusive score. No credit for avoiding it in the primary forecast.

## Combine page provisioning and share it between adjacent jobs

Try Linux x86-64 transparent huge pages, but **give a single worker responsibility for
faulting each aligned 2 MiB interior page**. Earlier [overnight data](../../docs/journal/2026-12-27-i9-qual-overnight-result.md)
on a different decoder found long tails for plain advice. In this decoder 153 jobs average
1.67 MiB each, so even exact direct placement can create competing page faults. Linux can
allocate and clear multiple huge pages before one wins the page table lock. A page spans
several disjoint Rust slices. Use a once flag per complete page. The first replay worker
arriving at an intersection stores a byte *inside its own slice*, then others may proceed.
Touch no page just because the untrusted hint covers it. No join with a future worker.
Compare bare advice, shared touch and original. No required huge pages, changed allocator,
eager whole-output initialization or dirtying unused ranges. Ordinary direct placement,
bounded live scratch, grouped matches, order and full CRC remain. Use the safe advice
API of kevy-madvise 7.0.0 on the pinned compiler as an optional research feature.
Its MSRV (1.97) exceeds 1.80. Keep defaults buildable separately. A production solution
would need a dependency review. No new unsafe code in the crate.

Price a fall from ~65,525 output faults to 127 large plus <=1023 small. The optimistic
limit at 20 is the 117 CPU-ms differential / 20 = 5.85 ms at unchanged idle, or 11.64 GB/s.
The actual zeroing, output writes and bandwidth do not vanish. At 40 GB/s, just one 268 MB
transfer takes 6.71 ms if isolated. It can overlap decoding and an immediate reuse can hit
cache. Never add that floor to measured time. Assume 65% of the differential is recoverable,
0.35 ms added imbalance, metadata and contention. Predict 3.45 ms saved, 25.46 ms or 10.54 GB/s,
and 8 ms saved on drop. At 10 price 0.65 × 6.43 − 0.35 = 3.83 ms saved.
At 20, 45% through 85% recovery gives 2.28–4.62 ms. Reaching 11 needs 83% or a second gain.
If no promotions, expect parity or loss. Silesia has only 83.73 CPU-ms differential
at 20 and more jobs per page. Predict 2.37 ms saved. Measure faults and peak, tail, CPU,
page ownership vs hint alone. Require confirmation under the original decision rule.
If the shared touch arm costs CPU and wall vs the hint without reducing extreme calls,
prefer the simpler arm. If material exposure remains, price further work separately.
