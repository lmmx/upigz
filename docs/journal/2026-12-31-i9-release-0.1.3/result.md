# Published upigz 0.1.3 · i9 release scaling v2

**VALID · 31 December 2026.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8239882153) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.198 [1.194, 1.201] | 0.859 [0.855, 0.862] | 1.457 [1.453, 1.461] | 1.113 [1.109, 1.118] | 1.542 [1.539, 1.545] |
| 2 | 1.686 [1.679, 1.693] | 1.209 [1.203, 1.214] | 1.770 [1.765, 1.775] | 1.353 [1.348, 1.358] | 2.001 [1.997, 2.005] |
| 4 | 3.119 [3.113, 3.124] | 2.236 [2.227, 2.244] | 2.992 [2.988, 2.996] | 2.287 [2.279, 2.296] | 3.716 [3.712, 3.720] |
| 6 | 4.531 [4.522, 4.540] | 3.248 [3.236, 3.260] | 3.887 [3.880, 3.894] | 2.972 [2.961, 2.982] | 5.271 [5.265, 5.277] |
| 8 | 5.803 [5.777, 5.830] | 4.160 [4.134, 4.187] | 4.453 [4.443, 4.463] | 3.404 [3.391, 3.417] | 6.505 [6.492, 6.518] |
| 10 | 6.984 [6.934, 7.034] | 5.007 [4.968, 5.046] | 5.469 [5.446, 5.493] | 4.181 [4.160, 4.202] | 8.363 [8.327, 8.399] |
| 12 | 6.955 [6.930, 6.980] | 4.986 [4.964, 5.008] | 5.214 [5.199, 5.229] | 3.986 [3.968, 4.003] | 7.825 [7.804, 7.846] |
| 16 | 7.684 [7.655, 7.713] | 5.509 [5.480, 5.538] | 5.328 [5.311, 5.346] | 4.073 [4.055, 4.092] | 8.288 [8.266, 8.310] |
| 20 | 8.475 [8.453, 8.498] | 6.076 [6.048, 6.104] | 5.097 [5.075, 5.119] | 3.896 [3.877, 3.916] | 7.805 [7.769, 7.842] |

libdeflate itself ran at 1.395 [1.390, 1.400] GB/s for fresh output and 1.308 [1.304, 1.312] by its command. Streaming has no
matching libdeflate API.

- **Fresh output now scales with the threads.** 0.1.2's curve was flat from 4 threads, between 2.74 and 2.98 GB/s. 0.1.3's reaches 6.98 at 10
  and 8.48 at 20. The two curves come from separate runs. The [paired receipt](../2026-12-30-i9-qual-0.1.3/result.md) gave 7.04 and 8.47.
- **At 2 threads it is slower,** 1.69 GB/s against 0.1.2's 1.95, as the paired receipt found (15% longer). That receipt's verdict
  stands at VALID: FAIL (primary_no_loss, secondary_bounded).
- **The command and streaming curves are 0.1.2's,** within 1.0% at every point. Their code didn't change.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 1.004510 | 0.995178–1.013930 | Yes |
| CLI end-to-end | 0.997723 | 0.991206–1.004283 | Yes |
| Bounded streaming API | 1.000797 | 0.995042–1.006584 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `d48545cddd940aae970b865d893a214b80562062`. It
  started at 00:40:49 UTC and was submitted at 00:54:41.
- **The bundle** is `i9-release-0-1-3-v2/20261231T004050Z.tar.gz` on `evidence` at
  `7caf8fdae972ddad2309e6661a2bf494870c964a`, 2,279,741 bytes. The post, the sidecar and the bytes agree on SHA-256
  `dc470791a2ea29e0680a4ed11aa61c5d688fa1a942f5356654ba0656133aecbd`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and 32
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 39–74 °C, the governor stayed at powersave, no throttle
  counter rose, there was no quota, and one-minute load ranged from 0.67 to 4.71.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
