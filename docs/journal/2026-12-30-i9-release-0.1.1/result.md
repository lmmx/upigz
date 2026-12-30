# Published upigz 0.1.1 · i9 release scaling v2

**VALID · 30 December 2026.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8231017512) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.165 [1.162, 1.168] | 0.829 [0.825, 0.832] | 1.473 [1.469, 1.477] | 1.133 [1.129, 1.137] | 1.544 [1.540, 1.547] |
| 2 | 1.951 [1.945, 1.956] | 1.388 [1.382, 1.393] | 1.778 [1.772, 1.783] | 1.367 [1.363, 1.372] | 2.003 [1.998, 2.007] |
| 4 | 2.869 [2.862, 2.876] | 2.041 [2.033, 2.049] | 2.997 [2.992, 3.001] | 2.305 [2.297, 2.314] | 3.717 [3.713, 3.721] |
| 6 | 2.844 [2.836, 2.853] | 2.023 [2.015, 2.032] | 3.884 [3.876, 3.893] | 2.988 [2.977, 2.999] | 5.262 [5.253, 5.271] |
| 8 | 2.809 [2.798, 2.820] | 1.998 [1.988, 2.009] | 4.446 [4.436, 4.457] | 3.421 [3.409, 3.432] | 6.485 [6.469, 6.502] |
| 10 | 2.977 [2.969, 2.986] | 2.118 [2.109, 2.127] | 5.468 [5.445, 5.491] | 4.206 [4.186, 4.226] | 8.345 [8.310, 8.381] |
| 12 | 2.953 [2.945, 2.961] | 2.101 [2.092, 2.109] | 5.175 [5.161, 5.190] | 3.981 [3.967, 3.995] | 7.833 [7.808, 7.859] |
| 16 | 2.888 [2.882, 2.895] | 2.055 [2.047, 2.062] | 5.307 [5.290, 5.324] | 4.082 [4.067, 4.098] | 8.281 [8.263, 8.300] |
| 20 | 2.735 [2.726, 2.743] | 1.945 [1.938, 1.953] | 5.051 [5.025, 5.077] | 3.885 [3.866, 3.905] | 7.788 [7.755, 7.820] |

libdeflate itself ran at 1.406 [1.401, 1.410] GB/s for fresh output and 1.300 [1.296, 1.304] by its command. Streaming has no
matching libdeflate API.

- **On one thread** the command is now faster than libdeflate's, at 1.133×. Returning a vector is still slower, at 0.829×. The two
  commands use memory differently: libdeflate's buffers the whole output.
- **Against 0.1.0's curves** every point is higher, fresh output at 20 threads included (2.735 against 2.728 GB/s). The two
  releases ran hours apart in separate attempts, so that is no paired comparison. It doesn't change V1's verdict or its one
  failing cell, which [the paired receipt](../2026-12-30-i9-qual-0.1.1/result.md) measured.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 0.999529 | 0.995877–1.003194 | Yes |
| CLI end-to-end | 0.995350 | 0.988618–1.002128 | Yes |
| Bounded streaming API | 0.999241 | 0.993052–1.005469 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `c38c30cc72b95aeabadc92863904755ad2499ef8`. It
  started at 18:28:23 UTC and was submitted at 18:42:51.
- **The bundle** is `i9-release-0-1-1-v2/20261230T182824Z.tar.gz` on `evidence` at
  `fe434c34d898497f75793ff87055554bd74c0327`, 2,260,799 bytes. The post, the sidecar and the bytes agree on SHA-256
  `d65dd7abd1abae6c2d3c30d5ba453e710858230ce65c293a5be04d63d15acdaf`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and 32
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 40–75 °C, the governor stayed at powersave, no throttle
  counter rose, there was no quota, and one-minute load ranged from 0.58 to 6.85.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
