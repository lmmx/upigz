# Result: the 0.1.5 candidate against published 0.1.4 on the i9, first attempt

**VALID: FAIL (primary_no_loss) · 31 December 2026.** The [registration](registration.md)'s rule for this verdict is not to adopt, and
nothing was adopted on it. The policy's one re-run was [registered](rerun.md) apart, and is
[**VALID: PASS**](rerun-result.md).

**10 GB/s target: met beyond noise.** 10.630 GB/s [10.543, 10.718] on `wd-256`, streaming, 20 threads, from memory. The command,
which also reads the file, reached 6.375 GB/s there.

| gate | status | detail |
|---|---|---|
| `primary_stream_gain` | pass | 0.8772 [0.8690, 0.8856] of 0.1.4's time |
| `primary_no_loss` | **FAIL** | the command on 1 thread, 1.0062 [1.0003, 1.0120]. The other 12 cells pass |
| `secondary_bounded` | pass | the largest of the 13 gated Silesia estimates is 0.9999 |
| `memory_bound` | pass | the largest peak-memory ratio is 1.005 |

## The cell that failed

It took 0.6% longer, 1.1 ms in 183, and its interval leaves out 1 by 0.0003. The same program's streaming call on 1 thread took 0.9982
[0.9928, 1.0035], and the command built with aligned branches 0.9960 [0.9892, 1.0029].

The two `upigz` files that were timed are in the bundle. Disassembled, 628 of their 632 functions have the same instructions. The four
that differ are `replay`, `replay_to_sink`, `TokenDecoder::body` and `State::commit`, and decoding on one thread calls none of them.
Its two kernels, `DirectScratch::body` and `tables_opt`, are identical and start at the same offset in a cache line, but the checksum
routine and `Hasher::update` moved within theirs. Callgrind counts 1,786,774,015 instructions for 0.1.4 and 1,786,773,404 for the candidate
([review](proportionality-review.md)). So the change adds no work to this cell. Code placement or chance is left. That explains the cell, and doesn't alter the verdict.

## Provenance

- **Bundle:** `i9-qual-0-1-5/20261231T171113Z.tar.gz` on `evidence` at `4511411893d3c8ed9e5bf76482ba6068354a39b8`, 5,614,052 bytes, SHA-256
  `e5a9833639a5276ec800d5075c95d4dcc11d784fe94c4b60be71e144b0b6b228`, [posted](https://github.com/lmmx/upigz/pull/2#issuecomment-8260787670) at 17:21 UTC.
- **Head:** `6e6fa5ef8153a17510926176ffb036bb8eee908c`. Candidate `d529610426e4a6118775b05aa6e3724a9680f25a`, `src` tree `e41cd979e57fbaff517f6beaa05e81945743b290`.
- **Read again from the archive:** the digest and its sidecar, 16 of 16 manifest entries, the pins and machine, 68 of 68 exact outputs, 4,301
  health records (42 to 75 °C, no new throttle), and the frozen scorer, which gives `report.json` exactly from the 4,300 rows.

| A/A control, 10 threads | ratio [95% CI] |
|---|---|
| `wd-256:stream` | 1.0138 [0.9976, 1.0303] |
| `silesia:stream` | 1.0016 [0.9896, 1.0138] |
| `wd-256:cli` | 1.0125 [0.9997, 1.0253] |
| `silesia:cli` | 1.0094 [0.9997, 1.0193] |
| `wd-256:cli-jcc` | 0.9973 [0.9788, 1.0161] |
| `silesia:cli-jcc` | 1.0122 [0.9998, 1.0247] |
| `wd-256:fresh` | 1.0084 [0.9784, 1.0394] |
| `silesia:fresh` | 1.0040 [0.9877, 1.0205] |

## All 34 cells

Time is candidate over 0.1.4, so below 1 is faster. Memory is median peak resident memory, compressed file included.

| cell | threads | 0.1.4, GB/s | candidate, GB/s | time ratio [95% CI] | CPU ratio | CPUs busy | peak memory, MiB | memory ratio |
|---|---:|---:|---:|---|---:|---|---|---:|
| `wd-256:stream` | 1 | 1.538 | 1.541 | 0.9982 [0.9928, 1.0035] | 0.9982 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:stream` | 4 | 3.745 | 4.270 | 0.8770 [0.8744, 0.8797] | 0.8743 | 3.80 -> 3.79 | 65.0 -> 65.2 | 1.002 |
| `wd-256:stream` | 10 | 8.326 | 9.536 | 0.8731 [0.8555, 0.8911] | 0.8717 | 9.37 -> 9.35 | 59.4 -> 59.4 | 0.999 |
| `wd-256:stream` | 20 | 9.325 | 10.630 | 0.8772 [0.8690, 0.8856] | 0.8797 | 15.69 -> 15.74 | 68.0 -> 67.9 | 0.999 |
| `silesia:stream` | 1 | 1.005 | 1.006 | 0.9993 [0.9948, 1.0039] | 0.9993 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:stream` | 4 | 2.200 | 2.327 | 0.9456 [0.9436, 0.9477] | 0.9490 | 3.80 -> 3.81 | 101.5 -> 101.6 | 1.000 |
| `silesia:stream` | 10 | 3.947 | 4.219 | 0.9356 [0.9232, 0.9481] | 0.9534 | 9.06 -> 9.24 | 94.2 -> 94.1 | 0.999 |
| `silesia:stream` | 20 | 4.209 | 4.721 | 0.8915 [0.8854, 0.8976] | 0.9482 | 14.67 -> 15.61 | 105.3 -> 105.1 | 0.997 |
| `wd-256:cli` | 1 | 1.473 | 1.464 | 1.0062 [1.0003, 1.0120] | 1.0062 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:cli` | 4 | 3.041 | 3.398 | 0.8951 [0.8926, 0.8976] | 0.8781 | 3.26 -> 3.20 | 64.8 -> 64.8 | 1.000 |
| `wd-256:cli` | 10 | 5.506 | 6.065 | 0.9079 [0.8955, 0.9204] | 0.8731 | 6.50 -> 6.25 | 59.4 -> 59.2 | 0.998 |
| `wd-256:cli` | 20 | 5.787 | 6.375 | 0.9077 [0.9013, 0.9143] | 0.8805 | 10.12 -> 9.81 | 67.9 -> 67.7 | 0.998 |
| `silesia:cli` | 1 | 0.907 | 0.909 | 0.9979 [0.9926, 1.0033] | 0.9978 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:cli` | 4 | 1.718 | 1.797 | 0.9560 [0.9531, 0.9590] | 0.9508 | 3.18 -> 3.17 | 101.3 -> 101.4 | 1.001 |
| `silesia:cli` | 10 | 2.611 | 2.750 | 0.9496 [0.9426, 0.9566] | 0.9481 | 6.36 -> 6.35 | 94.0 -> 93.9 | 0.999 |
| `silesia:cli` | 20 | 2.712 | 2.910 | 0.9318 [0.9272, 0.9365] | 0.9455 | 9.83 -> 9.97 | 105.2 -> 105.1 | 0.999 |
| `wd-256:cli-jcc` | 1 | 1.466 | 1.472 | 0.9960 [0.9892, 1.0029] | 0.9960 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:cli-jcc` | 4 | 3.020 | 3.385 | 0.8923 [0.8896, 0.8949] | 0.8730 | 3.27 -> 3.20 | 64.8 -> 64.8 | 1.000 |
| `wd-256:cli-jcc` | 10 | 5.478 | 6.039 | 0.9071 [0.8915, 0.9231] | 0.8702 | 6.52 -> 6.25 | 59.4 -> 59.4 | 1.000 |
| `wd-256:cli-jcc` | 20 | 5.799 | 6.315 | 0.9183 [0.9102, 0.9266] | 0.8788 | 10.31 -> 9.87 | 67.8 -> 67.9 | 1.001 |
| `silesia:cli-jcc` | 1 | 0.902 | 0.901 | 1.0003 [0.9949, 1.0057] | 1.0002 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:cli-jcc` | 4 | 1.689 | 1.784 | 0.9463 [0.9430, 0.9495] | 0.9411 | 3.19 -> 3.17 | 101.4 -> 101.5 | 1.001 |
| `silesia:cli-jcc` | 10 | 2.594 | 2.744 | 0.9451 [0.9347, 0.9557] | 0.9413 | 6.41 -> 6.38 | 94.0 -> 94.0 | 0.999 |
| `silesia:cli-jcc` | 20 | 2.686 | 2.883 | 0.9319 [0.9249, 0.9391] | 0.9440 | 9.94 -> 10.07 | 105.3 -> 105.1 | 0.999 |
| `wd-256:fresh` | 1 | 1.205 | 1.211 | 0.9947 [0.9864, 1.0031] | 0.9947 | 1.00 -> 1.00 | 296.1 -> 296.1 | 1.000 |
| `wd-256:fresh` | 2 | 1.699 | 1.901 | 0.8939 [0.8846, 0.9032] | 0.8914 | 1.98 -> 1.97 | 301.7 -> 301.7 | 1.000 |
| `wd-256:fresh` | 4 | 3.144 | 3.523 | 0.8924 [0.8870, 0.8979] | 0.8966 | 3.82 -> 3.83 | 305.5 -> 306.9 | 1.005 |
| `wd-256:fresh` | 10 | 6.847 | 7.700 | 0.8893 [0.8651, 0.9142] | 0.8964 | 9.28 -> 9.36 | 303.9 -> 303.8 | 0.999 |
| `wd-256:fresh` | 20 | 8.485 | 9.235 | 0.9188 [0.9076, 0.9302] | 0.9206 | 17.65 -> 17.68 | 310.5 -> 310.3 | 0.999 |
| `silesia:fresh` | 1 | 0.838 | 0.838 | 0.9999 [0.9930, 1.0068] | 0.9999 | 1.00 -> 1.00 | 269.2 -> 269.2 | 1.000 |
| `silesia:fresh` | 2 | 1.094 | 1.155 | 0.9469 [0.9406, 0.9534] | 0.9478 | 1.97 -> 1.97 | 277.2 -> 276.7 | 0.998 |
| `silesia:fresh` | 4 | 2.001 | 2.102 | 0.9518 [0.9487, 0.9549] | 0.9536 | 3.80 -> 3.81 | 283.3 -> 283.5 | 1.001 |
| `silesia:fresh` | 10 | 3.612 | 3.828 | 0.9437 [0.9323, 0.9553] | 0.9560 | 9.04 -> 9.16 | 280.0 -> 279.8 | 0.999 |
| `silesia:fresh` | 20 | 4.226 | 4.640 | 0.9108 [0.9042, 0.9174] | 0.9469 | 16.52 -> 17.18 | 288.3 -> 288.1 | 0.999 |
