# Release scaling v2 · upigz 0.1.0 on the i9-10900K

**30 December 2026 · one new descriptive attempt.** How does the published crate scale
on wd-256, and how fast is it relative to one libdeflate 1.25 decoder where the clocks
and outputs match? A validated receipt supplies the first release curve. Failure or
inconclusive evidence leaves a gap. No production or adoption decision depends on this.

The [first registration](../2026-12-30-i9-release-0.1.0-registration.md) remains closed and
[its receipt](../2026-12-30-i9-release-0.1.0-result.md) remains **INVALID (A/A)**.
Its 10-worker control pairs inform the budget only. Every plotted observation, including
each reference, must come from this fresh run. The earlier qualification of M3a in #34,
prototype measurements and CI results belong to the research journal.

## Why this many samples

The first attempt had 16 pairs of rounds. Each pair used one shuffle and its reverse.
Within each round take the log of elapsed nanoseconds for the regular 10-worker arm
divided by its identical duplicate. Average the two logs in each pair. The bounded
streaming interval was 0.951208–1.055578. Its center was near parity, but its upper
endpoint exceeded 1.05. The receipt shows neither a thermal violation nor a byte error.
The reason for the spread is unknown.

| Contract | Mean log ratio | SD across 16 pairs | New pairs per arm | Measured rounds per arm |
|---|---:|---:|---:|---:|
| Fresh whole-output API | −0.00227894 | 0.01760435 | 56 | 112 |
| CLI end-to-end | −0.01287859 | 0.04525324 | 112 | 224 |
| Bounded streaming API | +0.00203296 | 0.09768963 | 224 | 448 |

Use a 1, 2, 4 allocation in increasing order of observed variability. A full grid in
every active contract keeps the same precision budget for its reference, duplicate
and worker counts. Four positions allow the lighter contracts to rotate, with fresh
output once per batch and CLI every other pair. More than half the measured launches
go to streaming. Repeating the entire three-contract grid 224 times would take
14,336 measured launches. The weighted schedule takes 8,176.

The [budget calculation](budget.py) reads only the control contrasts from the
[digest-pinned archive](https://github.com/lmmx/upigz/pull/2#issuecomment-8217324575).
Reproduce it from the repository root with Python 3.12 and the evidence branch fetched.

```sh
git fetch origin evidence
uv run --no-project -p 3.12 --with numpy==2.3.5 --with scipy==1.17.0 python docs/journal/2026-12-30-i9-release-0.1.0-v2/budget.py
```

For planning, assume independent normal log ratios across mirror pairs in each contract.
Keep each observed signed mean and multiply its sample SD by 1.5. This exceeds the
one-sided 95% normal-model upper SD multiplier of 1.43731 for 16 observations.
For each candidate sample size n, margin d from the mean to either log limit and
stressed SD s, the risk of missing that limit is the noncentral t CDF at
t(0.975, df) with noncentrality d√n/s. Count both sides and both interval widths
defined below, counting identical widths once. Subtract their summed failure risks
across contracts from one for a conservative joint bound under this model.

Pick the first whole four-batch cycle with at least 99% joint planning probability.
At 48 batches the bound is 98.069%, at 52 it is 98.882%, and at **56 it is 99.355%**.
The nominal streaming half-width at the stressed SD is about 2% on the ratio scale.
As a sensitivity check, draw circular windows of four consecutive pilot pairs, aligned
across all three contracts, one window per batch. Preserve signed means and inflate
the empirical spread to 1.5 times the sample SD. With PCG64 seed 123456, 49,967 of
50,000 simulated schedules meet the rule. The small pilot cannot establish stationarity,
independence or future precision. Neither planning exercise changes the actual gate.

## Fixed inputs and boundaries

- [Published archive](https://static.crates.io/crates/upigz/upigz-0.1.0.crate), SHA-256
  `92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e`.
  Require clean VCS `51a749245555a530501068bec645f311b0f9a322` and the packaged
  Cargo.lock. Build unmodified outside the checkout with Rust 1.99.1, release defaults,
  x86-64-v3, fat LTO and one codegen unit. Link the standalone caller to that rlib.
- [libdeflate 1.25](https://codeload.github.com/ebiggers/libdeflate/tar.gz/refs/tags/v1.25),
  SHA-256 `d11473c1ad4c57d874695e8026865e38b47116bbcb872bfc622ec8f37a86017d`.
  Statically link the upstream library with GCC -O2 -DNDEBUG -march=x86-64-v3.
  Record compiler versions, actual CMake invocations and binary hashes. One decoder,
  one thread, one complete gzip member, no parallel processes or sliced input.
- Same cached [wd-256.json.gz](https://github.com/lmmx/upigz/blob/9a76bfdeeed84de68fa05a8dd64de30a084acd74/wd-256.json.gz)
  throughout. Wikidata, 16 November 2026, 256 MiB cut to full lines, `gzip -6 -n`.
  Verify 40,095,641 compressed bytes and SHA-256
  `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13`,
  then 268,385,295 decoded bytes and SHA-256
  `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`.
  Compare each arm byte for byte against independent gzip output before any warmup.
  CRC-32 and ISIZE checks stay enabled during decoding.
- Linux louis-3xs, physical i9-10900K, one socket, 10 cores with SMT, CPUs 0–19,
  no CPU quota, OS scheduling. Run alone under the workstation lock. Decoder
  environment limited to LC_ALL=C. Use automatic chunking and the default allocator.
  Request 1, 2, 4, 6, 8, 10, 12, 16 and 20 upigz workers. The caller also handles
  output and the actual worker count may be smaller.

Each observation uses a new process and monotonic elapsed time. These are three
different user costs, each with a separate chart.

1. **Fresh whole-output API** measures the first `Decoder::decode` returning a new Vec
   versus exact-size malloc plus `libdeflate_gzip_decompress_ex` with full consumption.
   Both pay allocation, first touch, decoding and validation. Input and decoder are ready
   before timing. Exclude release of output and teardown. C knows the size in advance,
   Rust reserves from ISIZE.
2. **CLI end-to-end** measures parent wall from launch through exit with a cached
   named input and stdout on /dev/null. Compare `upigz -p T FILE` with
   `libdeflate-gzip -dc FILE`. Include startup, input, decoding, checks, writes and
   teardown. upigz streams and libdeflate buffers the output. Neither persists a file.
3. **Bounded streaming API** measures the first `Decoder::decode_to` through return
   with prepared input and decoder and locked stdout on /dev/null. Include scratch
   allocation and ordered writes with at most T+2 chunks in flight. Exclude final
   external flush and teardown. libdeflate has no matching writer API. Report only
   upigz decoded GB/s here.

## Schedule, scoring and decision

Warm each of the 32 arms once in round zero and exclude it from scoring. Then run
56 consecutive batches of four mirrored blocks each. For zero-based batch b and
slot j, streaming always runs, fresh output runs when (j − b) mod 4 is 0, CLI runs
when it is 1 or 3. For every active contract include all nine worker counts and
a separately positioned duplicate of 10 workers, plus one libdeflate observation
for each matched contract. Sort all active arms together by the SHA-256 key in
[protocol.py](../../../bench/scaling/protocol.py) and reverse the order exactly in
the next round. No optional stopping, padding control samples, trimming or pooling.
Require all 8,208 rows in order and 8,209 health records including the initial one.

Report geometric means of decoded bytes/ns (decimal GB/s) and, where matched,
same-round libdeflate ns divided by upigz ns. Higher is faster. For A/A use regular
10-worker ns divided by duplicate ns. For all these quantities, take natural logs,
average the two rounds per mirrored block, then use the overall mean of block values.
Compute both half-widths as t(0.975, n−1) times the sample SD divided by √n, first
on the block values and then on the 56 consecutive batch means within that contract.
Use the **larger** half-width, then exponentiate the mean and endpoints. This retains
the block interval as a floor and accounts for local clustering within batches.
These are pointwise 95% t intervals with a conservative width guard. Longer dependence
can still affect coverage. There is no ranking or production significance test.

**Reject the whole attempt** if any control interval extends outside **[0.95, 1.05]**
before rounding. Require source and machine identity, exact bytes, unchanged input,
correct execution, complete order and telemetry, positive durations under 60 seconds,
stable governor, unchanged throttle counters, no quota, reported per-CPU frequencies and
sampled temperatures below 90 °C. Preserve every refusal, timeout, invalid or incomplete
attempt and report no performance figures from it. No second run to pass. Inspect load,
clocks and the archived build before publication. An unverifiable receipt stays unplotted.

## Cost and handoff

The [previous workstation log](https://github.com/lmmx/upigz/pull/2#issuecomment-8217324834)
covers 179 s for 1,056 launches including warmup. Scaling that wall time including setup
to 8,208 gives roughly 23 minutes. Allow 30 minutes in the queue, with a 40-minute
recipe timeout including build and verification. Package setup and the mix of contracts
can change this estimate. Byte checks and static inspection cannot measure the effects
of allocation, process startup or ordered writes. CI uses a different machine, and
the earlier receipt failed its precision rule. Shorter balanced schedules miss the
planning target. A pass publishes all three tracks, a failure or inconclusive run
publishes only its journal disposition. This is the cost decision under §4a.

At the reviewed commit, verify `sha256sum -c bench/i9-release-0.1.0-v2.frozen`.
The untimed check is `just bench-i9-release-0-1-0-v2 1` with Python 3.12+, Rust 1.99.1,
GCC, CMake, make, Git, GNU coreutils and cmp. The coordinator verifies independent
review, posts the pre-data decision on #2, checks CI and prior evidence, then sets
`ready/bench-i9-release-0-1-0-v2` via Run signal. Confirm that exact remote SHA and
absence of HOLD before adding the row on master. Only Louis starts the physical queue.
If uploading fails, resubmit the same bundle only.

Verify the #2 submission, immutable evidence revision, sidecar, SHA-256, exact reviewed
head, identity and manifest. Replay every raw point and control before attaching the
receipt to [series.json](../../../bench/scaling/series.json). A later published version
needs its own source pin, registration and receipt under this same v2 contract and grid.
Each version carries its own one-thread reference.
