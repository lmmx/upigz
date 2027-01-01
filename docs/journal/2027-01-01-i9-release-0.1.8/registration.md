# Release scaling v2 · upigz 0.1.8 on the i9-10900K

**1 January 2027 · one descriptive attempt.** How does the published 0.1.8 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.8 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.8's release was [decided](../2027-01-01-v0.1.8-release.md) from its paired receipt.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.7's](../2027-01-01-i9-release-0.1.7/registration.md). Only these differ:

| | 0.1.7 | 0.1.8 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-7-v2` | `bench-i9-release-0-1-8-v2` |
| Archive | `upigz-0.1.7.crate`, SHA-256 `3f65d91f…` | [`upigz-0.1.8.crate`](https://static.crates.io/crates/upigz/upigz-0.1.8.crate), SHA-256 `9c9cbf9a81ad4578015e7ad456f9527aa665a775c60b1cf68b3e3ac2d156bf27` |
| Its commit | `90a6b95e…` | `771b949255c78062b9922a73ab70ab5a2f4e5115` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.8 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.8 has no curve. There is no second run to pass.
- **What to expect,** from the paired receipt's wd-256 cells: the command takes 18, 10, 21, 22 and 24% less time than 0.1.7's on 2, 4, 10, 16 and 20 threads. On 2 threads, streaming takes 13% less and whole output 17%.
  On 20, streaming runs 19 workers and takes 5% less, so its point there should meet the one at 19. Elsewhere the curves should be close to 0.1.7's. A gap
  between two curves is between separate runs.
- **What it doesn't do:** it isn't a rerun of 0.1.8's qualification, and can't change its verdict. The paired comparison of
  0.1.8 with 0.1.7 is [that receipt](../2027-01-01-i9-qual-0.1.8/result.md), not the gap between two curves.

## Cost

0.1.3's attempt took 14 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-8-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.8-v2.frozen` must pass.
