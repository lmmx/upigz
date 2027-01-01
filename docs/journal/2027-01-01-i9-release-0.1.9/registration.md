# Release scaling v2 · upigz 0.1.9 on the i9-10900K

**1 January 2027 · one descriptive attempt.** How does the published 0.1.9 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.9 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.9's release was [decided](../2027-01-01-v0.1.9-release.md) from its paired receipt.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.8's](../2027-01-01-i9-release-0.1.8/registration.md). Only these differ:

| | 0.1.8 | 0.1.9 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-8-v2` | `bench-i9-release-0-1-9-v2` |
| Archive | `upigz-0.1.8.crate`, SHA-256 `9c9cbf9a…` | [`upigz-0.1.9.crate`](https://static.crates.io/crates/upigz/upigz-0.1.9.crate), SHA-256 `7c2d120fe761a190aa54ffffb86516c267434ddf172b4bf163ab86268b0be1ce` |
| Its commit | `771b9492…` | `05d03b44266b00f9ff3cc443a0b7b879f811a856` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.9 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.9 has no curve. There is no second run to pass.
- **What to expect,** from the paired receipt's wd-256 cells in the crate's own build: from 2 threads up, 0.1.9 takes 3 to 5% less time than
  0.1.8 streaming, 1 to 4% less for whole output and 3 to 6% less in the command. One thread doesn't run the changed code, and should be level. Separate
  runs have differed by about 1% where nothing changed, so a gain of 1 to 2% may not show. A gap between two curves is between separate runs.
- **What it doesn't do:** it isn't a rerun of 0.1.9's qualification, and can't change its verdict. The paired comparison of
  0.1.9 with 0.1.8 is [that receipt](../2027-01-01-i9-qual-0.1.9/result.md), not the gap between two curves.

## Cost

0.1.8's attempt took 12 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-9-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.9-v2.frozen` must pass.
