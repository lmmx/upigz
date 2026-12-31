# Published upigz 0.1.5 · i9 release scaling v2

**VALID · 31 December 2026.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8265109129) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.199 [1.195, 1.202] | 0.859 [0.855, 0.863] | 1.475 [1.471, 1.478] | 1.129 [1.125, 1.133] | 1.541 [1.538, 1.544] |
| 2 | 1.882 [1.874, 1.890] | 1.349 [1.342, 1.356] | 2.055 [2.049, 2.060] | 1.573 [1.568, 1.578] | 2.339 [2.334, 2.343] |
| 4 | 3.491 [3.485, 3.497] | 2.501 [2.492, 2.511] | 3.382 [3.378, 3.386] | 2.589 [2.581, 2.596] | 4.257 [4.253, 4.261] |
| 6 | 5.054 [5.037, 5.072] | 3.622 [3.602, 3.642] | 4.366 [4.357, 4.375] | 3.342 [3.332, 3.352] | 6.028 [6.023, 6.034] |
| 8 | 6.401 [6.368, 6.434] | 4.587 [4.560, 4.614] | 5.030 [5.010, 5.051] | 3.851 [3.833, 3.868] | 7.484 [7.455, 7.513] |
| 10 | 7.677 [7.612, 7.744] | 5.502 [5.450, 5.554] | 6.042 [6.008, 6.076] | 4.625 [4.598, 4.651] | 9.541 [9.501, 9.581] |
| 12 | 7.842 [7.809, 7.874] | 5.619 [5.586, 5.653] | 6.097 [6.077, 6.118] | 4.667 [4.647, 4.687] | 9.717 [9.694, 9.741] |
| 16 | 8.510 [8.474, 8.546] | 6.098 [6.069, 6.129] | 6.404 [6.388, 6.420] | 4.902 [4.885, 4.919] | 10.655 [10.640, 10.670] |
| 20 | 9.284 [9.247, 9.321] | 6.653 [6.618, 6.687] | 6.391 [6.370, 6.413] | 4.892 [4.872, 4.913] | 10.645 [10.618, 10.672] |

libdeflate itself ran at 1.395 [1.391, 1.400] GB/s for fresh output and 1.306 [1.303, 1.310] by its command. Streaming has no
matching libdeflate API.

- **Streaming passes 10 GB/s,** at 10.655 on 16 threads and 10.645 on 20. The [paired runs](../2026-12-31-i9-qual-0.1.5/rerun-result.md) gave 10.630 and 10.585 on 20.
- **Every curve is higher than 0.1.4's from 2 threads up:** streaming by 11 to 14%, the command by 7 to 12%, fresh output by 10 to 13%. The two versions' curves
  come from separate runs. The paired runs compare them side by side at 4, 10 and 20 threads, and fresh output at 2 as well.
- **One thread is level** with 0.1.4's run, within 0.5% in all three.
- **The command and streaming gain nothing from 16 to 20 threads.** Fresh output still gains 9%.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 0.998443 | 0.987366–1.009646 | Yes |
| CLI end-to-end | 1.000747 | 0.993755–1.007789 | Yes |
| Bounded streaming API | 0.997231 | 0.991128–1.003372 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `bc22f3622fc168cf8e7f092427e03078575892bc`. It
  started at 20:36:32 UTC and was submitted at 20:49:23.
- **The bundle** is `i9-release-0-1-5-v2/20261231T203633Z.tar.gz` on `evidence` at
  `509f83c0db0d60f2dc3ce58edef5df95eaf90d29`, 2,300,289 bytes. The post, the sidecar and the bytes agree on SHA-256
  `21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and 32
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 44–78 °C, the governor stayed at powersave, no throttle
  counter rose, there was no quota, and one-minute load ranged from 0.98 to 5.96.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
