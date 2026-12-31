# Result: the 0.1.5 candidate's one re-run on the i9

**VALID: PASS on all four gates · 31 December 2026.** [The re-run's rule](rerun.md) says what follows: the loss did not show again, the candidate is
adopted, and it is released as 0.1.5. No exception was needed. The [first attempt](result.md) stays **VALID: FAIL (primary_no_loss)**.

**10 GB/s target: met beyond noise again.** 10.585 GB/s [10.506, 10.665] on `wd-256`, streaming, 20 threads, from memory. The command, which also
reads the file, reached 6.345 GB/s there.

## Both runs together

Times are the candidate's over 0.1.4's. The last column is every pair of both runs under the scorer's own interval method. It was worked out for this
page and isn't part of either verdict.

| `wd-256` cell | first attempt | re-run | both |
|---|---|---|---|
| **command, 1 thread (the flagged cell)** | **1.0062 [1.0003, 1.0120]** | **1.0006 [0.9951, 1.0061]** | **1.0034 [0.9996, 1.0072]** |
| streaming, 10 threads | 0.8731 [0.8555, 0.8911] | 0.8710 [0.8515, 0.8909] | 0.8721 [0.8605, 0.8838] |
| streaming, 20 threads | 0.8772 [0.8690, 0.8856] | 0.8864 [0.8782, 0.8946] | 0.8818 [0.8760, 0.8876] |

So the flagged cell has no loss beyond noise over 64 pairs of runs. A cost of up to 0.7% isn't ruled out.

## Provenance

- **Bundle:** `i9-qual-0-1-5/20261231T183427Z.tar.gz` on `evidence` at `093c6dd4060f833d9cd312fd464e4a6b7091ac9a`, 5,613,433 bytes, SHA-256
  `e532f7f206844b16ca2b8538697f934717db0c7b183a06c00347a48c76a285db`, [posted](https://github.com/lmmx/upigz/pull/2#issuecomment-8262595864) at 18:44 UTC.
- **Head:** `93b7bd72664d5cea92e48c000855d65183cd3566`. It differs from the first attempt's by `rerun.md` alone.
- **Read again from the archive:** the digest and its sidecar, 16 of 16 manifest entries, the pins and machine, 68 of 68 exact outputs, 4,301 health records
  (41 to 88 °C, no new throttle), and the frozen scorer, which gives `report.json` exactly from the 4,300 rows. All eight controls pass.

| A/A control, 10 threads | ratio [95% CI] |
|---|---|
| `wd-256:stream` | 1.0087 [0.9824, 1.0357] |
| `silesia:stream` | 0.9949 [0.9820, 1.0081] |
| `wd-256:cli` | 0.9965 [0.9830, 1.0102] |
| `silesia:cli` | 0.9993 [0.9894, 1.0093] |
| `wd-256:cli-jcc` | 0.9987 [0.9764, 1.0215] |
| `silesia:cli-jcc` | 1.0019 [0.9838, 1.0205] |
| `wd-256:fresh` | 0.9958 [0.9714, 1.0209] |
| `silesia:fresh` | 0.9848 [0.9672, 1.0026] |

## All 34 cells

Time is candidate over 0.1.4, so below 1 is faster. Memory is median peak resident memory, compressed file included.

| cell | threads | 0.1.4, GB/s | candidate, GB/s | time ratio [95% CI] | CPU ratio | CPUs busy | peak memory, MiB | memory ratio |
|---|---:|---:|---:|---|---:|---|---|---:|
| `wd-256:stream` | 1 | 1.534 | 1.534 | 1.0001 [0.9940, 1.0063] | 1.0001 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:stream` | 4 | 3.751 | 4.264 | 0.8798 [0.8761, 0.8836] | 0.8753 | 3.81 -> 3.79 | 65.0 -> 65.2 | 1.002 |
| `wd-256:stream` | 10 | 8.335 | 9.569 | 0.8710 [0.8515, 0.8909] | 0.8718 | 9.36 -> 9.37 | 59.4 -> 59.4 | 1.000 |
| `wd-256:stream` | 20 | 9.382 | 10.585 | 0.8864 [0.8782, 0.8946] | 0.8774 | 15.84 -> 15.68 | 67.9 -> 67.8 | 0.999 |
| `silesia:stream` | 1 | 1.007 | 1.005 | 1.0012 [0.9957, 1.0067] | 1.0012 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:stream` | 4 | 2.201 | 2.325 | 0.9466 [0.9435, 0.9497] | 0.9496 | 3.80 -> 3.81 | 101.5 -> 101.5 | 1.001 |
| `silesia:stream` | 10 | 3.957 | 4.234 | 0.9346 [0.9222, 0.9472] | 0.9523 | 9.08 -> 9.25 | 94.2 -> 94.0 | 0.999 |
| `silesia:stream` | 20 | 4.220 | 4.709 | 0.8960 [0.8915, 0.9006] | 0.9494 | 14.71 -> 15.59 | 105.3 -> 105.3 | 1.000 |
| `wd-256:cli` | 1 | 1.467 | 1.467 | 1.0006 [0.9951, 1.0061] | 1.0005 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:cli` | 4 | 3.044 | 3.391 | 0.8974 [0.8949, 0.9000] | 0.8790 | 3.27 -> 3.20 | 64.8 -> 64.8 | 1.000 |
| `wd-256:cli` | 10 | 5.509 | 6.040 | 0.9121 [0.8976, 0.9269] | 0.8759 | 6.51 -> 6.25 | 59.2 -> 59.2 | 1.000 |
| `wd-256:cli` | 20 | 5.754 | 6.345 | 0.9068 [0.9000, 0.9136] | 0.8801 | 10.04 -> 9.75 | 67.8 -> 67.9 | 1.001 |
| `silesia:cli` | 1 | 0.906 | 0.907 | 0.9989 [0.9928, 1.0050] | 0.9989 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:cli` | 4 | 1.717 | 1.799 | 0.9543 [0.9515, 0.9570] | 0.9482 | 3.19 -> 3.17 | 101.3 -> 101.4 | 1.001 |
| `silesia:cli` | 10 | 2.612 | 2.755 | 0.9481 [0.9396, 0.9567] | 0.9478 | 6.35 -> 6.35 | 94.0 -> 93.9 | 0.999 |
| `silesia:cli` | 20 | 2.700 | 2.899 | 0.9314 [0.9249, 0.9379] | 0.9488 | 9.77 -> 9.95 | 105.2 -> 105.1 | 1.000 |
| `wd-256:cli-jcc` | 1 | 1.465 | 1.470 | 0.9968 [0.9911, 1.0025] | 0.9968 | 1.00 -> 1.00 | 40.3 -> 40.3 | 1.000 |
| `wd-256:cli-jcc` | 4 | 3.014 | 3.379 | 0.8919 [0.8887, 0.8950] | 0.8748 | 3.27 -> 3.20 | 64.8 -> 64.9 | 1.001 |
| `wd-256:cli-jcc` | 10 | 5.503 | 6.032 | 0.9122 [0.8972, 0.9274] | 0.8723 | 6.54 -> 6.25 | 59.2 -> 59.4 | 1.003 |
| `wd-256:cli-jcc` | 20 | 5.782 | 6.278 | 0.9209 [0.9125, 0.9293] | 0.8771 | 10.28 -> 9.79 | 67.9 -> 67.9 | 0.999 |
| `silesia:cli-jcc` | 1 | 0.900 | 0.902 | 0.9971 [0.9926, 1.0017] | 0.9971 | 1.00 -> 1.00 | 67.2 -> 67.2 | 1.000 |
| `silesia:cli-jcc` | 4 | 1.690 | 1.782 | 0.9484 [0.9462, 0.9506] | 0.9409 | 3.19 -> 3.17 | 101.4 -> 101.5 | 1.001 |
| `silesia:cli-jcc` | 10 | 2.604 | 2.726 | 0.9551 [0.9411, 0.9692] | 0.9484 | 6.42 -> 6.38 | 94.1 -> 93.9 | 0.998 |
| `silesia:cli-jcc` | 20 | 2.674 | 2.875 | 0.9300 [0.9221, 0.9380] | 0.9432 | 9.89 -> 10.03 | 105.2 -> 105.2 | 1.000 |
| `wd-256:fresh` | 1 | 1.204 | 1.212 | 0.9930 [0.9850, 1.0012] | 0.9931 | 1.00 -> 1.00 | 296.1 -> 296.1 | 1.000 |
| `wd-256:fresh` | 2 | 1.695 | 1.904 | 0.8904 [0.8816, 0.8993] | 0.8892 | 1.98 -> 1.98 | 301.7 -> 301.7 | 1.000 |
| `wd-256:fresh` | 4 | 3.146 | 3.522 | 0.8931 [0.8887, 0.8974] | 0.8951 | 3.82 -> 3.83 | 305.5 -> 305.6 | 1.001 |
| `wd-256:fresh` | 10 | 6.896 | 7.677 | 0.8982 [0.8745, 0.9226] | 0.9004 | 9.33 -> 9.35 | 303.9 -> 303.8 | 0.999 |
| `wd-256:fresh` | 20 | 8.500 | 9.235 | 0.9204 [0.9107, 0.9302] | 0.9194 | 17.73 -> 17.71 | 310.5 -> 310.3 | 0.999 |
| `silesia:fresh` | 1 | 0.837 | 0.836 | 1.0017 [0.9942, 1.0092] | 1.0017 | 1.00 -> 1.00 | 269.2 -> 269.2 | 1.000 |
| `silesia:fresh` | 2 | 1.097 | 1.153 | 0.9513 [0.9438, 0.9588] | 0.9513 | 1.97 -> 1.97 | 277.2 -> 277.0 | 0.999 |
| `silesia:fresh` | 4 | 2.003 | 2.100 | 0.9539 [0.9503, 0.9576] | 0.9546 | 3.81 -> 3.81 | 283.4 -> 283.6 | 1.001 |
| `silesia:fresh` | 10 | 3.619 | 3.816 | 0.9485 [0.9362, 0.9611] | 0.9614 | 9.04 -> 9.17 | 280.2 -> 279.8 | 0.999 |
| `silesia:fresh` | 20 | 4.222 | 4.646 | 0.9088 [0.9032, 0.9144] | 0.9480 | 16.50 -> 17.21 | 288.3 -> 288.2 | 1.000 |
