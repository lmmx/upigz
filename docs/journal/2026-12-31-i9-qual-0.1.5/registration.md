# Registration: the 0.1.5 streaming-speed candidate against published 0.1.4 on the i9

**31 December 2026 · prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt.
The rules below were written before any candidate existed. The candidate is pinned in `bench/qual_0_1_5/pin.json`, and the
whole recipe is frozen in `bench/i9-qual-0.1.5.frozen`, before any timing.

## Question and decision

Is the candidate faster than published 0.1.4 through the ordinary bounded streaming API at 20 threads, with nothing else
made worse than the standing policy allows?

- **VALID: PASS:** adopt it, and release it as 0.1.5.
- **VALID: FAIL:** don't adopt it. The receipt and the failing cells are recorded as they are.
- **INVALID or REFUSED:** decides nothing, and no figure from it is quoted.

**The 10 GB/s target is reported beside the verdict and is not a gate.** It is the candidate's decoded GB/s (10^9 bytes) on
`wd-256`, `stream`, 20 threads:
- *met beyond noise:* the 95% interval's lower end is at least 10.0;
- *met by the mean, within noise:* only the geometric mean is;
- *not met:* neither is.

A candidate that passes the gates and misses the target is still a gain under the policy. It is released as what it is, and
the target stays open.

## Method: 0.1.4-v2's, unchanged

[That registration](../2026-12-31-i9-qual-0.1.4-v2/registration.md) is the method: both corpora and their digests, four
contracts, 34 cells, the schedule (32 mirrored pairs for `stream` and `cli`, 24 for `cli-jcc` and `fresh`), intervals, A/A control
at 10 threads in every step, both build layouts, driver, launcher, machine and health checks, and 68 byte-exact outputs
before any timing. The driver, launcher and CPU clock are that recipe's own files (`bench/qual_0_1_4_v2/`), and the interval code is the same. Only these differ, and where the runner looks for
already downloaded inputs, whose digests it checks either way:

| | 0.1.4-v2 | 0.1.5 |
|---|---|---|
| Baseline | published 0.1.3 | published 0.1.4: `upigz-0.1.4.crate`, SHA-256 `3cd7e839685e195d6ec2f31073d9511a1b0611f4f63b76ebf412e81fa5279107`, commit `60b9bd0daeb3bf150b7c112d695e2f9827177b10` |
| Gain gate | peak memory on `wd-256`, that candidate's claim | 20-thread streaming time on `wd-256`, this one's |
| Memory gate | at most 1.05 of the baseline, and lower on `silesia` | at most 1.10, the policy's limit, as for 0.1.2 and 0.1.3 |
| Order's seed | `qual-0.1.4-v2` | `qual-0.1.5` |

## Candidate

`d529610426e4a6118775b05aa6e3724a9680f25a`, `src` tree `e41cd979e57fbaff517f6beaa05e81945743b290`, with 0.1.4's `Cargo.toml` and
`Cargo.lock`. It changes how both decoding passes copy a match: forward in fixed groups of 16 symbols or 32 bytes, with one bounds
check for the whole span, where 0.1.4 chose between several cases. It also resolves a full window without a branch per symbol.
Scheduling, buffers, chunk sizes and the single-thread streaming path are untouched. No `unsafe`, no dependency.

What is known before the run is from shared 4-CPU cloud machines, and only chose the candidate. On `wd-256`, `stream`, 20 threads,
it took 0.845 [0.827, 0.863] of 0.1.4's time in the coordinator's check ([28 pairs](https://github.com/lmmx/upigz/pull/2#issuecomment-8260244247), with 0.1.4 against itself at 0.988) and 0.903
[0.872, 0.936] in [its author's](https://github.com/lmmx/upigz/pull/2#issuecomment-8260016365). The author's evidence, negative results and forecast are on `research/0-1-4-decode-budget`. Its
projection for the i9 at half those savings is just enough for 10 GB/s, and at a third it falls short.

## Gates

Times are candidate over baseline, so below 1 is faster.

1. **`primary_stream_gain`:** on `wd-256`, `stream`, 20 threads, the 95% interval's upper end is below 1.0.
2. **`primary_no_loss`** (unchanged): in all 13 ordinary-build `wd-256` cells, the interval's lower end is at most 1.0 and the
   estimate at most 1.03.
3. **`secondary_bounded`** (unchanged): in all 13 ordinary-build `silesia` cells, the estimate is at most 1.05.
4. **`memory_bound`:** in all 34 cells, median peak memory is at most 1.10 of the baseline's.

**Valid** only if every output is exact, the schedule is complete, the machine and health checks hold, and all eight A/A
intervals lie within [0.95, 1.05].

## Cost

0.1.4-v2 took 10 minutes from start to submission. Allow 15, with the recipe's 35-minute limit. The untimed check is
`just bench-i9-qual-0-1-5 1`.
