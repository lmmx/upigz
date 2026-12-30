# Result: physical i9 qualification of the 0.1.2 candidate vs released 0.1.1

**30 December 2026 · Receipt for `bench-i9-qual-0-1-2` (RULES B4, C2, C5).**

## 1. Verdict

**`VALID: FAIL (sync_1t_gain)`.** One condition of the [registration](registration.md) failed. The verdict stands, and no gate is
changed. By the registration alone the candidate isn't released. Louis then released it by a
[one-time exception](../2026-12-30-v0.1.2-release.md), which is a separate decision.

| gate | status | detail |
|---|---|---|
| `sync_1t_gain` | **FAIL** | see the three conditions below |
| `primary_no_loss` | **PASS** | all 12 `wd-256` cells: no interval wholly above 1, worst point `1.0034` (`stream`, 4 threads) |
| `secondary_bounded` | **PASS** | all 12 `silesia` cells and both `sync-500k` 4-thread cells: worst point `1.0065` (limit 1.05) |
| `memory_bound` | **PASS** | all 28 cells: worst peak RSS ratio `1.011` (limit 1.10) |

`sync_1t_gain` has three conditions, all on `sync-500k` at one thread:

| condition | needed | measured | status |
|---|---|---|---|
| **`pipe` time ratio, upper bound** | **below 0.50 (2.0x)** | **`0.6453 [0.6398, 0.6508]`, 1.55x** | **FAIL** |
| `stream` time ratio, upper bound | below 0.80 | `0.7155 [0.7141, 0.7169]`, 1.40x | PASS |
| `decode_to` writes | 500,000 to at most 200 | 500,000 to 161 | PASS |

The VM had shown 3.85x into `pipe | cat`. On the i9 the same change gives 1.55x. The receipt doesn't say why. The two
drains also differ: the VM's is `cat`, and the recipe's is the launcher itself.

## 2. Provenance

- **Candidate:** `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9`, `src` tree `a3da15389e3e740d55dfa013bc7b61f97b122f81`, at the
  frozen head `1d0bcfb7242b281088a7e608651eaf704c99ce47` (#66).
- **Baseline:** the published `upigz-0.1.1.crate`, SHA-256
  `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e`, from `365763eb7b484ab7239fb00c65b6e6e394928451`.
- **Receipt:** `i9-qual-0-1-2/20261230T195801Z.tar.gz` on `evidence` at `c587e97dec7fb4949d712da236363337513edc4d`,
  3,732,092 bytes, SHA-256 `99d7b9b7ed33a20d8da13f8fb55c9530342c5cc8d4514edee66057004df3fbc1`. Submitted in
  [this comment](https://github.com/lmmx/upigz/pull/2#issuecomment-8233299073): started 19:58:00 UTC, posted 20:12:22.
- **Checked again from the archive:** its digest; 14 of 14 `SHA256SUMS` lines; the head, pins and machine in `identity.json`;
  56 of 56 output digests; all 4,209 health records (39 to 76 °C, no new throttling, one governor, no quota); and the
  frozen `protocol.score()` on all 4,208 rows of `samples.jsonl`, warmups and controls included, which gave
  `report.json` exactly.

All eight A/A controls lie inside `[0.95, 1.05]`:

| step | threads | A/A ratio [95% CI] |
|---|---:|---|
| `wd-256:stream` | 10 | `0.9894 [0.9761, 1.0029]` |
| `wd-256:fresh` | 10 | `1.0011 [0.9954, 1.0068]` |
| `wd-256:cli` | 10 | `1.0051 [0.9913, 1.0192]` |
| `silesia:stream` | 10 | `1.0023 [0.9907, 1.0140]` |
| `silesia:fresh` | 10 | `1.0032 [0.9963, 1.0101]` |
| `silesia:cli` | 10 | `1.0032 [0.9932, 1.0134]` |
| `sync-500k:stream` | 1 | `0.9999 [0.9978, 1.0020]` |
| `sync-500k:pipe` | 1 | `1.0025 [0.9939, 1.0111]` |

## 3. All 28 cells

The ratio is the candidate's time over 0.1.1's: below 1 is faster.

| cell | threads | 0.1.1 GB/s | candidate GB/s | time ratio [95% CI] | speedup | median peak RSS, MiB | RSS ratio |
|---|---:|---:|---:|---|---:|---|---:|
| `wd-256:stream` | 1 | 1.539 | 1.544 | `0.9962 [0.9908, 1.0015]` | `1.004x` | `40.3 -> 40.3` | `1.000` |
| `wd-256:stream` | 4 | 3.727 | 3.715 | `1.0034 [0.9992, 1.0076]` | `0.997x` | `79.8 -> 80.3` | `1.006` |
| `wd-256:stream` | 10 | 8.406 | 8.394 | `1.0015 [0.9913, 1.0118]` | `0.999x` | `69.5 -> 69.5` | `1.000` |
| `wd-256:stream` | 20 | 7.738 | 7.804 | `0.9915 [0.9767, 1.0067]` | `1.009x` | `99.4 -> 99.5` | `1.002` |
| `wd-256:fresh` | 1 | 1.174 | 1.176 | `0.9977 [0.9924, 1.0030]` | `1.002x` | `296.1 -> 296.1` | `1.000` |
| `wd-256:fresh` | 4 | 2.877 | 2.872 | `1.0019 [0.9972, 1.0067]` | `0.998x` | `352.3 -> 352.3` | `1.000` |
| `wd-256:fresh` | 10 | 2.991 | 2.998 | `0.9975 [0.9920, 1.0030]` | `1.002x` | `329.5 -> 329.7` | `1.000` |
| `wd-256:fresh` | 20 | 2.755 | 2.767 | `0.9956 [0.9874, 1.0038]` | `1.004x` | `355.5 -> 355.6` | `1.000` |
| `wd-256:cli` | 1 | 1.467 | 1.467 | `1.0000 [0.9950, 1.0050]` | `1.000x` | `40.3 -> 40.3` | `1.000` |
| `wd-256:cli` | 4 | 2.991 | 2.989 | `1.0006 [0.9963, 1.0049]` | `0.999x` | `80.3 -> 79.8` | `0.994` |
| `wd-256:cli` | 10 | 5.431 | 5.479 | `0.9912 [0.9827, 0.9998]` | `1.009x` | `69.2 -> 69.2` | `1.000` |
| `wd-256:cli` | 20 | 5.022 | 5.045 | `0.9954 [0.9856, 1.0052]` | `1.005x` | `99.5 -> 99.4` | `0.998` |
| `silesia:stream` | 1 | 1.004 | 1.002 | `1.0021 [0.9983, 1.0058]` | `0.998x` | `67.2 -> 67.2` | `1.000` |
| `silesia:stream` | 4 | 2.180 | 2.183 | `0.9983 [0.9951, 1.0016]` | `1.002x` | `122.0 -> 121.7` | `0.998` |
| `silesia:stream` | 10 | 3.923 | 3.898 | `1.0065 [0.9891, 1.0241]` | `0.994x` | `106.9 -> 108.1` | `1.011` |
| `silesia:stream` | 20 | 4.206 | 4.231 | `0.9941 [0.9863, 1.0020]` | `1.006x` | `131.2 -> 131.2` | `1.000` |
| `silesia:fresh` | 1 | 0.828 | 0.823 | `1.0061 [1.0001, 1.0121]` | `0.994x` | `269.2 -> 269.2` | `1.000` |
| `silesia:fresh` | 4 | 2.095 | 2.101 | `0.9969 [0.9940, 0.9997]` | `1.003x` | `327.1 -> 327.1` | `1.000` |
| `silesia:fresh` | 10 | 2.409 | 2.414 | `0.9979 [0.9888, 1.0071]` | `1.002x` | `312.2 -> 312.2` | `1.000` |
| `silesia:fresh` | 20 | 2.271 | 2.274 | `0.9986 [0.9918, 1.0054]` | `1.001x` | `334.9 -> 335.0` | `1.000` |
| `silesia:cli` | 1 | 0.904 | 0.901 | `1.0028 [0.9981, 1.0075]` | `0.997x` | `67.2 -> 67.2` | `1.000` |
| `silesia:cli` | 4 | 1.691 | 1.690 | `1.0003 [0.9973, 1.0032]` | `1.000x` | `121.4 -> 121.4` | `1.000` |
| `silesia:cli` | 10 | 2.582 | 2.582 | `1.0000 [0.9876, 1.0125]` | `1.000x` | `107.3 -> 106.7` | `0.994` |
| `silesia:cli` | 20 | 2.646 | 2.638 | `1.0028 [0.9971, 1.0086]` | `0.997x` | `130.9 -> 131.2` | `1.002` |
| `sync-500k:stream` | 1 | 0.025 | 0.034 | `0.7155 [0.7141, 0.7169]` | `1.398x` | `9.7 -> 9.7` | `1.000` |
| `sync-500k:stream` | 4 | 0.033 | 0.033 | `1.0016 [0.9998, 1.0034]` | `0.998x` | `42.5 -> 42.5` | `1.000` |
| `sync-500k:pipe` | 1 | 0.021 | 0.033 | `0.6453 [0.6398, 0.6508]` | `1.550x` | `9.7 -> 9.7` | `1.000` |
| `sync-500k:pipe` | 4 | 0.032 | 0.032 | `1.0008 [0.9965, 1.0051]` | `0.999x` | `42.5 -> 42.5` | `0.999` |

One `silesia` interval lies wholly above 1: `fresh` at one thread, `1.0061 [1.0001, 1.0121]`. The secondary gate allows
it (its limit is a point of 1.05), and the source of that route didn't change.
