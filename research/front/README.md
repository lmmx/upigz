# Parallel token discovery after upigz 0.1.5

**Stop. Neither implementation qualifies for a 12 GB/s attempt.** The lower-work cursor reverses the previous first-pass instruction penalty. Its 16-worker Wikidata streaming gain is 5.95% in D and 5.54% in J. The alternative with a single checked input span, called runway here, gains 6.62% and 3.18%. No streaming point on either corpus reaches 10%. There are also unresolved one-worker and memory guards. Keep the published decoder and the independent work separate.

[Exact-head handoff](HANDOFF.md) · [Reproduction](METHOD.md) · [60-minute decision](CHECKPOINT.md) · [All 60 cells](GRID.md) · [Checks and memory](CHECKS.md)

## The 42 million instructions

The [earlier result](FORECAST.md) is a **net increase** in first-pass instructions. Adding grouped literals to the snapshot and replay change cost 76.674M on Wikidata. The explicit join took 34.754M, the body added 42.172M and other work fell 0.252M. The preceding change had already saved 34.288M in discovery. Together they added 42.386M there and saved 129.749M in byte replay.

Cursor stores a literal twice in a 32-bit entry, so the high half can go to the byte tape while alternating bytes provide two widened symbols for history. It pairs only on trees rich in short codes. It also rebases the compressed cursor from the current bit position. The join still costs 32.024M. The body saves 106.079M against the previous combination. The new discovery total is 66.167M **below** 0.1.5 on the same four-worker driver. Runway adds 41.103M instead. Suppressing the join while keeping cursor’s dense stores is an expensive control. Against a straightforward singleton loop, pairing saves only 12.306M first-pass instructions and costs 49.973M whole-process instructions. [Mechanism controls and all eight prototypes](WORK.md) · [separate table and body clocks](CURSOR.md) · [representation review](REVIEW.md).

On the actual 16-worker Wikidata D stream, cursor reduces discovery reads 26.6% and writes 22.8%. The whole process executes 5.26% fewer instructions. Its first-pass simulated D1 and last-cache fills fall 5.26% and 11.38%, while corresponding process fills change −0.48% and +2.61%. The extra literal initialization and rounded copies are real work. The [traffic account](TRAFFIC.md) separates logical bytes from simulated misses. The [VM](data/host.txt) exposes no architectural PMU.

## How far the changes got

The [initial forecast](FORECAST.md) priced a 15% cut to discovery and 14% to replay at 12.09 GB/s. The [final locked screen](SCREEN.md) predicted 0.91–0.94 times release wall time after development results weakened that forecast. Only runway D fell in that band at 16 workers on Wikidata. The [decision rule](RULE.md) required at least 10% more throughput in **both** layouts, with wall intervals below parity, CPU support, consistent neighbors, a modeled median of at least 12 and clean guards.

Measured gains below are reciprocal wall-time ratios. The intervals are paired 95% intervals on the 16-worker gain. The last column is the independently modeled median, anchored to existing 0.1.5 receipts. None of the GB/s figures is a new physical run.

| Wikidata stream | Layout | 10 | 16 [95%] | 20 | Modeled 16 GB/s |
|---|---|---:|---:|---:|---:|
| cursor | D | +6.71% | +5.95% [+0.21%, +12.03%] | +4.38% | 11.66 |
| cursor | J | +7.10% | +5.54% [+3.78%, +7.34%] | +7.61% | 11.42 |
| runway | D | +9.09% | +6.62% [+0.46%, +13.15%] | +4.24% | 11.40 |
| runway | J | +8.17% | +3.18% [−1.56%, +8.15%] | +6.51% | 11.77 |

At 16 the 10.655 GB/s baseline needs 2.823 ms off the dependency path. Replaying the schedule with measured service saved 1.653–2.387 ms at the median. With each arm’s observed replay speed the model would need 15–16% less discovery time. The actual reduction was 7.17–11.39%. Neither reverse order nor per-chunk scaling rescued the median. [Service, retirement and path sensitivities](PATH.md).

The VM had a four-CPU quota. D and J used matched library and caller layouts. The [mirrored screen](READBACK.md) kept 5,424 processes in 792 blocks across both files, all three contracts and 1, 4, 10, 16 and 20 workers. Silesia streaming at 16 gained 1.96–7.94%. One of 22 release-duplicate intervals excluded parity. No result was adjusted by the duplicate.

## Independent blockers

* Six cursor and eight runway cells were flagged for wall time. [Direct work and normalized code](SINGLES.md) match within each layout. One-worker Silesia fresh D and Wikidata CLI J still slowed down for both sources.
* Successful tapes and histories matched through 517 cuts. Public output, seeded errors, writer failures and emitted CLI prefixes matched. After a malformed dynamic block, both candidates admitted an 8,544,256-byte token buffer to an intermediate pool where release dropped it. The end-of-call trim is separate.
* Geometric mean peak RSS increased by at most 0.48%. The largest within-cell ratio of observed peaks was +4.21% for runway. Address-space pressure produced two aborts each for release and runway. No #98 code was used. [Exact checks and bounds](CHECKS.md).

Candidate work closed at the hour. The remaining diagnostics check the explanation and safety only. No merge, registration, queue edit or i9 execution.
