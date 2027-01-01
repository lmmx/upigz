# Release scaling v2 · upigz 0.1.7 on the i9-10900K

**1 January 2027 · one descriptive attempt.** How does the published 0.1.7 scale on wd-256, and how fast is it relative
to one libdeflate 1.25 decoder where the clocks and outputs match? A validated receipt gives 0.1.7 its curves in
[History](https://lmmx.github.io/upigz/benchmarks/history/). A failure leaves a gap there. No adoption or production
decision depends on it: 0.1.7's release was [decided](../2027-01-01-v0.1.7-release.md) from its paired receipt.

## The method is 0.1.0's, unchanged

[The v2 registration](../2026-12-30-i9-release-0.1.0-v2/registration.md) is the whole method: its inputs, clocks, arms,
thread grid, schedule, intervals, validity rule and handling of failures. `bench/scaling/protocol.py`, `run.py`, `build.sh`
and both drivers are byte for byte what its freeze lists, and the recipe's shared body is
[0.1.6's](../2027-01-01-i9-release-0.1.6/registration.md). Only these differ:

| | 0.1.6 | 0.1.7 |
|---|---|---|
| Recipe | `bench-i9-release-0-1-6-v2` | `bench-i9-release-0-1-7-v2` |
| Archive | `upigz-0.1.6.crate`, SHA-256 `df442cc0…` | [`upigz-0.1.7.crate`](https://static.crates.io/crates/upigz/upigz-0.1.7.crate), SHA-256 `3f65d91f9153d855f511a5815313ffa35073bc19e4bee96565d9af0cdc966032` |
| Its commit | `8e0b991e…` | `90a6b95eb83d0e5fb7a8ff5d7433deb61f80329e` |

The pins are in [series.json](../../../bench/scaling/series.json).

## Rule and decision

- **Valid** only if every output is exact, the schedule is complete, the machine checks hold and all three 10-worker control
  intervals lie within **[0.95, 1.05]** before rounding. Then the receipt is attached to 0.1.7 in `series.json`, and all three
  measurements are published, slower cells included.
- **Otherwise** the attempt is kept, no figure from it is published, and 0.1.7 has no curve. There is no second run to pass.
- **What to expect:** the recipe builds the crate with its own settings, so the curves should be close to 0.1.6's: the paired receipt
  has wd-256 up to 2% faster, and 1 thread level at about 1.91 GB/s streaming. The gain for an ordinary Cargo build doesn't show here. A gap
  between two curves is between separate runs.
- **What it doesn't do:** it isn't a rerun of 0.1.7's qualification, and can't change its verdict. The paired comparison of
  0.1.7 with 0.1.6 is [that receipt](../2027-01-01-i9-qual-0.1.7/result.md), not the gap between two curves.

## Cost

0.1.3's attempt took 14 minutes from start to submission. Allow 30, with the recipe's 40-minute limit. The untimed check
is `just bench-i9-release-0-1-7-v2 1`. At the reviewed commit, `sha256sum -c bench/i9-release-0.1.7-v2.frozen` must pass.
