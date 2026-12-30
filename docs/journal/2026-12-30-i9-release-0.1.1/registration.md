# Release scaling v2 · upigz 0.1.1 on the i9-10900K

**30 December 2026 · one descriptive attempt.** How does the published 0.1.1 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.1 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.1 is [already released](../2026-12-30-v0.1.1-release.md), by Louis's exception.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists. Only these differ:

| | 0.1.0 | 0.1.1 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-0-v2` | `bench-i9-release-0-1-1-v2` |
| Archive | `upigz-0.1.0.crate`, SHA-256 `92b74f88…` | [`upigz-0.1.1.crate`](https://static.crates.io/crates/upigz/upigz-0.1.1.crate), SHA-256 `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e` |
| Its commit | `51a74924…` | `365763eb7b484ab7239fb00c65b6e6e394928451` |

Both recipes now call one shared body in `.just/bench.just`, which takes the version. The pins are in
[series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.1 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.1 has no curve. There is no second run to pass.
- **What it doesn't do:** it isn't a rerun of either 0.1.1 qualification, and can't change their verdicts. It compares each
  release with libdeflate in its own run. The paired comparison of 0.1.1 with 0.1.0 is
  [V1's receipt](../2026-12-30-i9-qual-0.1.1/result.md), not the gap between two curves.

## Cost

0.1.0's attempt took 16 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-1-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.1-v2.frozen` must pass.
