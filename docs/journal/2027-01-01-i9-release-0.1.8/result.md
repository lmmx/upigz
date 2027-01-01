# Published upigz 0.1.8 · i9 release scaling v2

**VALID · 1 January 2027.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8289060590) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.410 [1.405, 1.414] | 1.009 [1.004, 1.014] | 1.771 [1.766, 1.777] | 1.350 [1.345, 1.355] | 1.909 [1.904, 1.913] |
| 2 | 2.280 [2.271, 2.290] | 1.632 [1.623, 1.641] | 2.539 [2.531, 2.547] | 1.935 [1.929, 1.942] | 2.712 [2.705, 2.719] |
| 4 | 3.535 [3.525, 3.545] | 2.530 [2.518, 2.543] | 3.819 [3.814, 3.825] | 2.911 [2.903, 2.919] | 4.310 [4.306, 4.315] |
| 6 | 5.109 [5.099, 5.119] | 3.657 [3.640, 3.674] | 5.194 [5.175, 5.213] | 3.958 [3.940, 3.977] | 6.099 [6.090, 6.107] |
| 8 | 6.454 [6.422, 6.487] | 4.620 [4.588, 4.653] | 6.063 [6.006, 6.120] | 4.621 [4.578, 4.664] | 7.590 [7.568, 7.612] |
| 10 | 7.786 [7.711, 7.863] | 5.573 [5.510, 5.638] | 7.570 [7.489, 7.653] | 5.770 [5.707, 5.833] | 9.629 [9.587, 9.672] |
| 12 | 7.879 [7.838, 7.920] | 5.640 [5.602, 5.677] | 7.757 [7.675, 7.840] | 5.912 [5.844, 5.981] | 9.862 [9.843, 9.880] |
| 16 | 8.564 [8.521, 8.608] | 6.130 [6.088, 6.173] | 8.249 [8.164, 8.335] | 6.287 [6.218, 6.357] | 10.724 [10.709, 10.740] |
| 20 | 9.325 [9.271, 9.378] | 6.674 [6.629, 6.720] | 8.527 [8.438, 8.616] | 6.499 [6.430, 6.568] | 11.206 [11.184, 11.228] |

libdeflate itself ran at 1.397 [1.391, 1.403] GB/s for fresh output and 1.312 [1.308, 1.316] by its command. Streaming has no
matching libdeflate API.

- **The curves moved where the registration said they would.** Against 0.1.7's run, the command is 1.12 to 1.33 times as fast from 2 threads
  up, 2 threads 1.15 times streaming and 1.20 times for whole output, and streaming on 20 threads 1.05 times. Every other point is within 1% of 0.1.7's.
- **The command no longer stops gaining at 16 threads.** 0.1.7's fell from 6.451 GB/s on 16 to 6.415 on 20. 0.1.8's goes from 8.249 to 8.527.
- **6, 8 and 12 threads,** which the paired run didn't time, gain 1.18, 1.19 and 1.26 times in the command.
- **These are two separate runs.** The [paired run](../2027-01-01-i9-qual-0.1.8/result.md) compares the versions side by side. Its command on 20 threads took 0.7647 of the time, which is 1.31 times as fast.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 0.998796 | 0.986216–1.011537 | Yes |
| CLI end-to-end | 1.004891 | 0.989110–1.020924 | Yes |
| Bounded streaming API | 0.998753 | 0.992349–1.005198 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `61faa5e7fd0f7c57e195298fd277bdb6d23b7daa`. It
  started at 19:15:23 UTC and was submitted at 19:27:05.
- **The bundle** is `i9-release-0-1-8-v2/20270101T191523Z.tar.gz` on `evidence` at
  `3795d3fdb727bcd5623eee5afb4141cca0309140`, 2,452,573 bytes. The post, the sidecar and the bytes agree on SHA-256
  `0fc9054e987548e994ac0f09246bbc39a2ccb4a1bdf9ed630abb2013585387c5`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 50–76 °C, no throttle counter rose, and one-minute load ranged from 2.26 to 6.69.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
