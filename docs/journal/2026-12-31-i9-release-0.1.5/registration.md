# Release scaling v2 · upigz 0.1.5 on the i9-10900K

**31 December 2026 · one descriptive attempt.** How does the published 0.1.5 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.5 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.5's release was [decided](../2026-12-31-v0.1.5-release.md) from its paired receipt.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.4's](../2026-12-31-i9-release-0.1.4/registration.md). Only these differ:

| | 0.1.4 | 0.1.5 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-4-v2` | `bench-i9-release-0-1-5-v2` |
| Archive | `upigz-0.1.4.crate`, SHA-256 `3cd7e839…` | [`upigz-0.1.5.crate`](https://static.crates.io/crates/upigz/upigz-0.1.5.crate), SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197` |
| Its commit | `60b9bd0d…` | `82faf6d60cc887c1d3dec695ffca30dd523f5ca1` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.5 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.5 has no curve. There is no second run to pass.
- **What to expect:** streaming near the paired receipts' 4.3 GB/s at 4 threads, 9.5 at 10 and 10.6 at 20. The command at 20 threads near 6.4, and the
  fresh curve above 0.1.4's on 2 or more threads. A gap between two curves is between separate runs.
- **What it doesn't do:** it isn't a rerun of 0.1.5's qualification, and can't change its verdict. The paired comparison of
  0.1.5 with 0.1.4 is [that receipt](../2026-12-31-i9-qual-0.1.5/rerun-result.md), not the gap between two curves.

## Cost

0.1.3's attempt took 14 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-5-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.5-v2.frozen` must pass.
