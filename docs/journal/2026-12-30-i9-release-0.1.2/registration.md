# Release scaling v2 · upigz 0.1.2 on the i9-10900K

**30 December 2026 · one descriptive attempt.** How does the published 0.1.2 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.2 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.2 is [already released](../2026-12-30-v0.1.2-release.md), by Louis's exception.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.1's](../2026-12-30-i9-release-0.1.1/registration.md). Only these differ:

| | 0.1.1 | 0.1.2 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-1-v2` | `bench-i9-release-0-1-2-v2` |
| Archive | `upigz-0.1.1.crate`, SHA-256 `256af49a…` | [`upigz-0.1.2.crate`](https://static.crates.io/crates/upigz/upigz-0.1.2.crate), SHA-256 `bbb89093f2d754b8bfb4c93c6edb026eb547b109fd279595808b1b0db0e8c724` |
| Its commit | `365763eb…` | `6a04beea1f449cc4c9b8ff2bdb35a0b3fd17716a` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.2 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.2 has no curve. There is no second run to pass.
- **What to expect:** curves like 0.1.1's. wd-256 has no flushes, so it doesn't exercise what 0.1.2 changed. A
  difference between the two curves is between separate runs, and isn't evidence of a change.
- **What it doesn't do:** it isn't a rerun of 0.1.2's qualification, and can't change its verdict. The paired comparison of
  0.1.2 with 0.1.1 is [that receipt](../2026-12-30-i9-qual-0.1.2/result.md), not the gap between two curves.

## Cost

0.1.1's attempt took 15 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-2-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.2-v2.frozen` must pass.
