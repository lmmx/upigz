# Published upigz 0.1.2 · i9 release scaling v2

**VALID · 30 December 2026.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8235032402) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.164 [1.161, 1.168] | 0.827 [0.824, 0.830] | 1.471 [1.467, 1.475] | 1.130 [1.126, 1.134] | 1.543 [1.539, 1.546] |
| 2 | 1.953 [1.948, 1.958] | 1.387 [1.381, 1.393] | 1.778 [1.773, 1.783] | 1.366 [1.361, 1.371] | 2.008 [2.004, 2.013] |
| 4 | 2.871 [2.866, 2.877] | 2.039 [2.031, 2.048] | 3.001 [2.996, 3.006] | 2.305 [2.298, 2.312] | 3.725 [3.720, 3.729] |
| 6 | 2.840 [2.830, 2.849] | 2.017 [2.007, 2.027] | 3.885 [3.877, 3.894] | 2.984 [2.974, 2.994] | 5.279 [5.267, 5.292] |
| 8 | 2.811 [2.797, 2.825] | 1.996 [1.985, 2.008] | 4.450 [4.440, 4.460] | 3.418 [3.406, 3.429] | 6.521 [6.511, 6.532] |
| 10 | 2.980 [2.973, 2.988] | 2.117 [2.107, 2.126] | 5.491 [5.469, 5.514] | 4.218 [4.199, 4.236] | 8.391 [8.358, 8.425] |
| 12 | 2.959 [2.952, 2.966] | 2.102 [2.094, 2.109] | 5.174 [5.158, 5.191] | 3.974 [3.957, 3.991] | 7.839 [7.819, 7.859] |
| 16 | 2.890 [2.882, 2.898] | 2.053 [2.045, 2.060] | 5.324 [5.308, 5.340] | 4.089 [4.073, 4.104] | 8.271 [8.252, 8.290] |
| 20 | 2.742 [2.736, 2.749] | 1.948 [1.940, 1.956] | 5.074 [5.052, 5.097] | 3.897 [3.877, 3.917] | 7.787 [7.754, 7.821] |

libdeflate itself ran at 1.408 [1.403, 1.413] GB/s for fresh output and 1.302 [1.298, 1.306] by its command. Streaming has no
matching libdeflate API.

- **They are 0.1.1's curves,** as the registration expected: every point is within 0.6% of 0.1.1's. The two releases ran
  hours apart in separate attempts, so that is no paired comparison.
- **They don't show what 0.1.2 fixes.** wd-256 has no flushes. The gain on a file flushed after every line, 1.40× streaming and 1.55×
  into a pipe on one thread, is in [the paired receipt](../2026-12-30-i9-qual-0.1.2/result.md), whose verdict stands at
  VALID: FAIL (sync_1t_gain).

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 1.001117 | 0.996982–1.005269 | Yes |
| CLI end-to-end | 0.994809 | 0.988711–1.000944 | Yes |
| Bounded streaming API | 0.993115 | 0.986861–0.999409 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `2eefaca242742b226f6a6745f517e99cecaf2bfa`. It
  started at 21:06:36 UTC and was submitted at 21:21:05.
- **The bundle** is `i9-release-0-1-2-v2/20261230T210637Z.tar.gz` on `evidence` at
  `3060519545182980115b4d1309b8a4ff48ba8243`, 2,260,607 bytes. The post, the sidecar and the bytes agree on SHA-256
  `1455384b8845503e80ba6f5219fb37236d1e870cf049fefefa6c9e90f3e8198c`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and 32
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 42–77 °C, the governor stayed at powersave, no throttle
  counter rose, there was no quota, and one-minute load ranged from 0.66 to 4.94.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
