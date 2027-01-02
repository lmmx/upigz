# Published upigz 0.1.10 · i9 release scaling v2

**VALID · 2 January 2027.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8299861003) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.409 [1.405, 1.414] | 1.007 [1.002, 1.011] | 1.791 [1.785, 1.797] | 1.360 [1.355, 1.366] | 1.908 [1.903, 1.912] |
| 2 | 2.345 [2.334, 2.356] | 1.675 [1.666, 1.684] | 2.677 [2.667, 2.686] | 2.034 [2.025, 2.042] | 2.854 [2.847, 2.861] |
| 4 | 3.690 [3.681, 3.700] | 2.636 [2.624, 2.648] | 4.281 [4.275, 4.287] | 3.252 [3.243, 3.262] | 4.546 [4.542, 4.549] |
| 6 | 5.334 [5.319, 5.348] | 3.810 [3.795, 3.825] | 5.834 [5.818, 5.850] | 4.432 [4.417, 4.447] | 6.427 [6.418, 6.435] |
| 8 | 6.751 [6.705, 6.797] | 4.822 [4.787, 4.858] | 6.843 [6.817, 6.869] | 5.198 [5.176, 5.221] | 7.939 [7.906, 7.972] |
| 10 | 8.001 [7.919, 8.084] | 5.716 [5.655, 5.776] | 9.487 [9.429, 9.545] | 7.207 [7.158, 7.257] | 10.126 [10.082, 10.170] |
| 12 | 8.138 [8.101, 8.174] | 5.813 [5.779, 5.847] | 9.308 [9.283, 9.333] | 7.071 [7.048, 7.094] | 10.345 [10.324, 10.367] |
| 16 | 8.706 [8.660, 8.753] | 6.219 [6.183, 6.256] | 9.906 [9.881, 9.930] | 7.525 [7.498, 7.552] | 11.303 [11.285, 11.321] |
| 20 | 9.623 [9.577, 9.669] | 6.874 [6.832, 6.916] | 10.225 [10.200, 10.251] | 7.768 [7.739, 7.798] | 11.818 [11.794, 11.842] |

libdeflate itself ran at 1.400 [1.395, 1.405] GB/s for fresh output and 1.316 [1.312, 1.320] by its command. Streaming has no
matching libdeflate API.

- **The command moved about as the registration said it would.** Against 0.1.9's run it is 1.068 times as fast on 4 threads, 1.194 on 10, 1.146 on 16 and 1.151 on 20, where
  the paired run gave 1.065, 1.167, 1.145 and 1.147. On 6, 8 and 12, which that run didn't time, it is 1.071, 1.083 and 1.147.
- **Everything else is level,** as expected: streaming, whole output, and the command on 1 and 2 threads are all within 0.7% of 0.1.9's.
- **The command is a little slower on 12 threads than on 10,** 9.31 GB/s against 9.49. 0.1.9's wasn't.
- **These are two separate runs.** The [paired run](../2027-01-02-i9-qual-0.1.10-both/result.md) compares the versions side by side.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 1.006954 | 0.992886–1.021222 | Yes |
| CLI end-to-end | 1.001139 | 0.992627–1.009724 | Yes |
| Bounded streaming API | 0.996607 | 0.990066–1.003191 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `04bfad560737058f0d5e0855ef69764a3d41e9b6`. It
  started at 05:20:34 UTC and was submitted at 05:32:02.
- **The bundle** is `i9-release-0-1-10-v2/20270102T052035Z.tar.gz` on `evidence` at
  `dcf9d60e35281e47400ade87b861aabc9c52cf57`, 2,543,371 bytes. The post, the sidecar and the bytes agree on SHA-256
  `871d446d7d394d970df717807df7760c883c0752734d89d1d0d3806b3125c376`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 48–77 °C, no throttle counter rose, and one-minute load ranged from 2.36 to 6.15.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
