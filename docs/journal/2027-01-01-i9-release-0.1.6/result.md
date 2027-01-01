# Published upigz 0.1.6 · i9 release scaling v2

**VALID · 1 January 2027.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8282650532) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.405 [1.401, 1.410] | 1.006 [1.002, 1.010] | 1.786 [1.780, 1.792] | 1.362 [1.356, 1.367] | 1.905 [1.901, 1.910] |
| 2 | 1.880 [1.872, 1.888] | 1.345 [1.339, 1.352] | 2.057 [2.050, 2.063] | 1.568 [1.561, 1.574] | 2.339 [2.333, 2.345] |
| 4 | 3.498 [3.490, 3.505] | 2.503 [2.494, 2.513] | 3.381 [3.377, 3.385] | 2.577 [2.569, 2.585] | 4.255 [4.251, 4.259] |
| 6 | 5.053 [5.043, 5.063] | 3.617 [3.601, 3.632] | 4.383 [4.376, 4.391] | 3.341 [3.331, 3.352] | 6.028 [6.023, 6.034] |
| 8 | 6.406 [6.378, 6.434] | 4.585 [4.559, 4.610] | 5.039 [5.018, 5.060] | 3.841 [3.822, 3.860] | 7.466 [7.435, 7.496] |
| 10 | 7.640 [7.572, 7.710] | 5.468 [5.413, 5.524] | 6.020 [5.988, 6.052] | 4.589 [4.563, 4.615] | 9.504 [9.467, 9.541] |
| 12 | 7.814 [7.776, 7.851] | 5.592 [5.557, 5.628] | 6.112 [6.096, 6.128] | 4.659 [4.643, 4.675] | 9.714 [9.691, 9.737] |
| 16 | 8.503 [8.467, 8.538] | 6.085 [6.052, 6.119] | 6.433 [6.420, 6.446] | 4.904 [4.887, 4.920] | 10.636 [10.621, 10.651] |
| 20 | 9.290 [9.252, 9.328] | 6.649 [6.612, 6.686] | 6.381 [6.360, 6.403] | 4.864 [4.845, 4.884] | 10.639 [10.610, 10.667] |

libdeflate itself ran at 1.397 [1.392, 1.402] GB/s for fresh output and 1.312 [1.308, 1.316] by its command. Streaming has no
matching libdeflate API.

- **One thread is where it gains:** 24% over 0.1.5's run streaming, 21% for the command and 17% for fresh output. The [paired run](../2027-01-01-i9-qual-0.1.6/result.md),
  which compares them side by side, gives 24, 21 and 17%.
- **From 2 threads up, every point is within 0.5% of 0.1.5's.** The two versions' curves come from separate runs.
- **Fresh output on one thread is level with libdeflate 1.25,** 0.6% [0.2, 1.0] ahead. The paired run used the newer libdeflate 1.27, which was 1.5% faster than upigz.
- **A second thread adds less than before,** because one thread is now faster and two are not: 1.15 times for the command and 1.23 for streaming.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 1.000715 | 0.986989–1.014632 | Yes |
| CLI end-to-end | 1.000521 | 0.993283–1.007812 | Yes |
| Bounded streaming API | 0.993712 | 0.988059–0.999396 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `328ab1574930053aa63c4f2eb4ec47792f9f47b3`. It
  started at 13:49:25 UTC and was submitted at 14:01:42.
- **The bundle** is `i9-release-0-1-6-v2/20270101T134925Z.tar.gz` on `evidence` at
  `5d2ff9404fe250526d937b41abd95f74c2096ab7`, 2,334,121 bytes. The post, the sidecar and the bytes agree on SHA-256
  `01d68a65ec964256cf7336699ca8470ca97efe9db4571f351d4dba82dd5ea8ad`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 41–73 °C, no throttle counter rose, and one-minute load ranged from 0.64 to 6.22.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
