# Published upigz 0.1.7 · i9 release scaling v2

**VALID · 1 January 2027.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8287886907) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.407 [1.402, 1.412] | 1.009 [1.005, 1.013] | 1.785 [1.780, 1.790] | 1.362 [1.357, 1.367] | 1.908 [1.904, 1.912] |
| 2 | 1.896 [1.888, 1.903] | 1.360 [1.353, 1.366] | 2.085 [2.079, 2.091] | 1.591 [1.586, 1.596] | 2.358 [2.353, 2.363] |
| 4 | 3.522 [3.514, 3.530] | 2.526 [2.515, 2.537] | 3.418 [3.414, 3.422] | 2.609 [2.602, 2.615] | 4.286 [4.282, 4.290] |
| 6 | 5.088 [5.079, 5.097] | 3.649 [3.636, 3.663] | 4.418 [4.412, 4.425] | 3.372 [3.362, 3.382] | 6.066 [6.056, 6.076] |
| 8 | 6.429 [6.395, 6.464] | 4.612 [4.581, 4.642] | 5.092 [5.071, 5.112] | 3.886 [3.868, 3.904] | 7.535 [7.509, 7.560] |
| 10 | 7.762 [7.692, 7.833] | 5.568 [5.519, 5.617] | 6.102 [6.071, 6.133] | 4.657 [4.632, 4.682] | 9.587 [9.545, 9.629] |
| 12 | 7.898 [7.863, 7.934] | 5.665 [5.633, 5.697] | 6.155 [6.137, 6.173] | 4.697 [4.680, 4.715] | 9.833 [9.815, 9.852] |
| 16 | 8.501 [8.462, 8.540] | 6.098 [6.066, 6.129] | 6.451 [6.432, 6.470] | 4.923 [4.907, 4.939] | 10.709 [10.691, 10.727] |
| 20 | 9.325 [9.299, 9.350] | 6.688 [6.659, 6.718] | 6.415 [6.396, 6.435] | 4.896 [4.877, 4.915] | 10.695 [10.667, 10.722] |

libdeflate itself ran at 1.394 [1.389, 1.399] GB/s for fresh output and 1.310 [1.307, 1.314] by its command. Streaming has no
matching libdeflate API.

- **The curves lie close to 0.1.6's, as registered.** The 27 points run from 0.1% below its run to 1.6% above. The two versions' curves come from separate runs. The
  [paired run](../2027-01-01-i9-qual-0.1.7/result.md), which compares them side by side, has `wd-256` up to 2% faster.
- **0.1.7's main gain isn't here.** This recipe builds the crate with its own settings. An ordinary Cargo program that depends on upigz takes 15 to 30% less time on 4 to 20 threads, in the paired run.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 1.001432 | 0.988136–1.014907 | Yes |
| CLI end-to-end | 0.998474 | 0.991691–1.005303 | Yes |
| Bounded streaming API | 0.997708 | 0.991540–1.003913 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `05ee04331a17437a423ae2168136331d13120ae5`. It
  started at 18:13:53 UTC and was submitted at 18:26:08.
- **The bundle** is `i9-release-0-1-7-v2/20270101T181353Z.tar.gz` on `evidence` at
  `9b6bc58d3822bf2e5a3b6606379046da53d22956`, 2,332,458 bytes. The post, the sidecar and the bytes agree on SHA-256
  `a9777524c535aa5c08a959826f19fbfcdd9ec25665bd7835dc2340dc278c1e2f`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 48–72 °C, no throttle counter rose, and one-minute load ranged from 1.84 to 4.88.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
