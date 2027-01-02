# Published upigz 0.1.9 · i9 release scaling v2

**VALID · 1 January 2027.** The [one registered attempt](https://github.com/lmmx/upigz/pull/2#issuecomment-8294248039) passed all
three control gates, so all three of its measurements are in [History](https://lmmx.github.io/upigz/benchmarks/history/).

## The curves

Decoded GB/s, and throughput relative to one thread of libdeflate 1.25 in the same rounds. Geometric means with pointwise 95%
intervals.

| Threads | Fresh, GB/s | Fresh, relative | CLI, GB/s | CLI, relative | Streaming, GB/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 1.409 [1.404, 1.414] | 1.008 [1.003, 1.013] | 1.783 [1.778, 1.788] | 1.359 [1.354, 1.364] | 1.902 [1.898, 1.907] |
| 2 | 2.337 [2.328, 2.347] | 1.672 [1.664, 1.680] | 2.665 [2.656, 2.673] | 2.031 [2.023, 2.039] | 2.853 [2.846, 2.860] |
| 4 | 3.679 [3.670, 3.687] | 2.632 [2.621, 2.642] | 4.010 [4.004, 4.016] | 3.057 [3.049, 3.065] | 4.547 [4.543, 4.551] |
| 6 | 5.335 [5.325, 5.344] | 3.816 [3.801, 3.831] | 5.445 [5.423, 5.468] | 4.151 [4.132, 4.170] | 6.429 [6.421, 6.436] |
| 8 | 6.761 [6.733, 6.788] | 4.836 [4.810, 4.863] | 6.320 [6.264, 6.378] | 4.818 [4.773, 4.863] | 7.991 [7.968, 8.015] |
| 10 | 8.047 [7.962, 8.132] | 5.756 [5.690, 5.823] | 7.943 [7.854, 8.033] | 6.055 [5.986, 6.125] | 10.093 [10.051, 10.136] |
| 12 | 8.151 [8.119, 8.183] | 5.831 [5.798, 5.863] | 8.112 [8.039, 8.187] | 6.184 [6.127, 6.242] | 10.365 [10.344, 10.386] |
| 16 | 8.678 [8.636, 8.720] | 6.208 [6.174, 6.241] | 8.648 [8.571, 8.725] | 6.592 [6.533, 6.651] | 11.310 [11.291, 11.329] |
| 20 | 9.630 [9.594, 9.666] | 6.888 [6.854, 6.923] | 8.884 [8.794, 8.974] | 6.772 [6.701, 6.844] | 11.848 [11.829, 11.866] |

libdeflate itself ran at 1.398 [1.393, 1.403] GB/s for fresh output and 1.312 [1.308, 1.316] by its command. Streaming has no
matching libdeflate API.

- **The curves moved about as the registration said they would.** Against 0.1.8's run, from 2 threads up, streaming is 1.048 to 1.057 times as fast, the command 1.042 to 1.050 and whole output 1.013 to 1.047.
  One thread is within 1% of 0.1.8's in all three.
- **Two are above the range given.** Streaming on 20 threads is 1.057 times as fast, where 5% less time is 1.053, and whole output on 6 and 8 threads is 1.044 and 1.047, where 4% less is 1.042. The paired run didn't time 6 or 8.
- **Whole output gains least on 16 threads,** 1.3%, as in the paired run.
- **These are two separate runs.** The [paired run](../2027-01-01-i9-qual-0.1.9/result.md) compares the versions side by side. Its streaming on 20 threads took 0.9477 of the time, which is 1.055 times as fast.

## Precision and validation

| 10-worker A/A control | Elapsed time ratio | 95% interval | Inside 0.95–1.05 |
|---|---:|---:|---|
| Fresh whole-output API | 0.992820 | 0.977912–1.007956 | Yes |
| CLI end-to-end | 1.003680 | 0.986261–1.021406 | Yes |
| Bounded streaming API | 1.000377 | 0.994483–1.006306 | Yes |

- **The run:** the [registration](registration.md) and [review](review.md) apply at `bc6a58ec9000511825764d208348ebdc23139827`. It
  started at 23:53:26 UTC and was submitted at 00:04:59 on 2 January.
- **The bundle** is `i9-release-0-1-9-v2/20270101T235326Z.tar.gz` on `evidence` at
  `da3e04c9cca02007e68d321a48b377a283fb2aa6`, 2,458,028 bytes. The post, the sidecar and the bytes agree on SHA-256
  `724603983bf6f54857ba8b7fd8f3b9e18c7d814a726dffe5ad9f09766c9d8747`.
- **The site's reader** (`docs/scripts/release_scaling.py`) checked its manifest, source, machine, inputs, build flags and
  output digests, and recomputed the report exactly from the 8,208 raw rows.
- **The machine:** all 8,209 health records passed. Sampled temperatures were 41–73 °C, no throttle counter rose, and one-minute load ranged from 0.79 to 6.80.

The site's build replays this receipt each time, from [series.json](../../../bench/scaling/series.json).
