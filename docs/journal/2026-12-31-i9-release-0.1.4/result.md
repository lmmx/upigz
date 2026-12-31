# Published upigz 0.1.4 · i9 release scaling v2

**VALID · 31 December 2026.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8259012129) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.193 [1.189, 1.197] | 0.853 [0.849, 0.857] | 1.470 [1.466, 1.474] | 1.120 [1.116, 1.124] | 1.533 [1.530, 1.537] |
| 2 | 1.686 [1.678, 1.693] | 1.206 [1.200, 1.212] | 1.831 [1.826, 1.837] | 1.395 [1.390, 1.400] | 2.046 [2.041, 2.050] |
| 4 | 3.118 [3.112, 3.123] | 2.230 [2.221, 2.239] | 3.060 [3.057, 3.064] | 2.332 [2.325, 2.338] | 3.741 [3.737, 3.744] |
| 6 | 4.554 [4.547, 4.560] | 3.258 [3.244, 3.271] | 4.018 [4.012, 4.024] | 3.061 [3.053, 3.069] | 5.327 [5.323, 5.332] |
| 8 | 5.787 [5.752, 5.823] | 4.140 [4.109, 4.172] | 4.698 [4.677, 4.720] | 3.579 [3.561, 3.597] | 6.718 [6.690, 6.745] |
| 10 | 6.940 [6.872, 7.009] | 4.965 [4.915, 5.015] | 5.567 [5.539, 5.595] | 4.241 [4.215, 4.268] | 8.395 [8.352, 8.438] |
| 12 | 6.927 [6.892, 6.962] | 4.955 [4.923, 4.988] | 5.536 [5.517, 5.555] | 4.217 [4.199, 4.236] | 8.499 [8.479, 8.518] |
| 16 | 7.702 [7.672, 7.732] | 5.510 [5.484, 5.536] | 5.883 [5.870, 5.896] | 4.482 [4.466, 4.497] | 9.314 [9.296, 9.332] |
| 20 | 8.464 [8.426, 8.503] | 6.055 [6.016, 6.095] | 5.858 [5.840, 5.875] | 4.463 [4.448, 4.478] | 9.354 [9.330, 9.379] |

libdeflate itself ran at 1.398 [1.393, 1.403] GB/s for fresh output and 1.313 [1.309, 1.316] by its command. Streaming has no
matching libdeflate API.

- **Streaming no longer loses speed past 10 threads.** 0.1.3's curve fell from 8.36 GB/s at 10 threads to 7.81 at 20. 0.1.4's rises from 8.40 to
  9.31 at 16 and 9.35 at 20. The two curves come from separate runs. The [paired receipt](../2026-12-31-i9-qual-0.1.4-v2/result.md) gave
  8.37 at 10 and 9.38 at 20.
- **The command follows it,** at 5.88 GB/s on 16 threads and 5.86 on 20, where 0.1.3's had 5.33 and 5.10.
- **Up to 10 threads** the two versions' curves are close: streaming is 0.6% lower to 3.3% higher, and the command 0.9 to 5.5% higher. The paired receipt has no
  2, 6 or 8 thread cells for these, so gaps there are between separate runs only.
- **The fresh curve is 0.1.3's,** within 0.7% at every point.
- **Memory isn't measured here.** The lower peak, which is most of what 0.1.4 changes, is in the paired receipt.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 0.984111 | 0.969369–0.999077 | Yes |
| CLI end-to-end | 0.995884 | 0.987826–1.004008 | Yes |
| Bounded streaming API | 0.999562 | 0.992745–1.006426 | Yes |

The fresh control is inside the limits, but its interval leaves out 1: two copies of one program differed by 1.6%. Read differences of that size
between fresh curves as noise.

- **The run:** the [registration](registration.md) and [review](review.md) apply at `6c75134e61914845b2ec67beafe997afaa8ad880`. It
  started at 15:50:07 UTC and was submitted at 16:03:37.
- **The bundle** is `i9-release-0-1-4-v2/20261231T155008Z.tar.gz` on `evidence` at
  `b38620ebf2d6312435fe17b1f7ac02f3ea9e723d`, 2,311,218 bytes. The post, the sidecar and the bytes agree on SHA-256
  `17b553ab5d25d7ac6bd84a34cc0e0be8dd5267318d41688b2f8740b0a5c25772`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and 32
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 45–75 °C, the governor stayed at powersave, no throttle
  counter rose, there was no quota, and one-minute load ranged from 0.48 to 4.75.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
