# Release scaling v2 · upigz 0.1.3 on the i9-10900K

**31 December 2026 · one descriptive attempt.** How does the published 0.1.3 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.3 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.3's release was [decided](../2026-12-31-v0.1.3-release.md) from its paired receipt.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.2's](../2026-12-30-i9-release-0.1.2/registration.md). Only these differ:

| | 0.1.2 | 0.1.3 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-2-v2` | `bench-i9-release-0-1-3-v2` |
| Archive | `upigz-0.1.2.crate`, SHA-256 `bbb89093…` | [`upigz-0.1.3.crate`](https://static.crates.io/crates/upigz/upigz-0.1.3.crate), SHA-256 `171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6` |
| Its commit | `6a04beea…` | `5da1c63d41af36b8a8ddac9334f08cb102606c7e` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.3 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.3 has no curve. There is no second run to pass.
- **What to expect:** fresh output well above 0.1.2's from 6 threads up, near the paired receipt's 7.0 GB/s at 10 threads and 8.5 at 20,
  and below 0.1.2's at 2. The command and streaming curves should lie near 0.1.2's. A gap between two curves is between separate runs.
- **What it doesn't do:** it isn't a rerun of 0.1.3's qualification, and can't change its verdict. The paired comparison of
  0.1.3 with 0.1.2 is [that receipt](../2026-12-30-i9-qual-0.1.3/result.md), not the gap between two curves.

## Cost

0.1.2's attempt took 15 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-3-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.3-v2.frozen` must pass.
