# Performance research programme — 1 January 2027

This programme distinguishes **A. improvements to the library** from **B. improvements to the model that selects and prices those changes**. It follows a year-end breakthrough in parallel streaming, without assuming that more iterations of the same mechanism will produce another breakthrough.

## Starting position

- Published 0.1.5 includes the fixed-group match-copy kernel. The [release history](https://lmmx.github.io/upigz/benchmarks/history/) peaks at 10.655 GB/s streaming (16 workers), 9.284 GB/s fresh whole output (20), and 6.404 GB/s CLI (16) on Wikidata. The next short-file streaming target is 12 GB/s; the separate fresh-output target is 11 GB/s.
- [0.1.5 physical qualification](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.5/rerun-result.md) at 10 workers: stream 9.569 GB/s, 9.374 occupied processors, 59.375 MiB RSS; fresh 7.677 GB/s, 9.355 occupied processors, 303.75 MiB RSS; CLI 6.040 GB/s, 6.249 occupied processors. At 20 workers, streaming uses 15.68 occupied logical processors. Occupied CPU time includes on-core stalls; it is not productive arithmetic.
- The complete [competitor comparison](https://lmmx.github.io/upigz/benchmarks/alternatives/) shows Wikidata leads at 2–20 workers, especially 12.96 GB/s on the longer 1.34 GB file at 19 workers. This is not a new code result and not the short-file 12 GB/s target. Silesia CLI does not clearly lead; one-worker results are 7–19% behind the strongest rivals across contracts.
- [Direct-decoder research](https://github.com/lmmx/upigz/tree/8010a06f316e0f77e3f6c04eae04d3ae2899ada1/research/direct_decode) addresses the one-worker weakness: 14–33% higher VM throughput, 21–24% fewer executed instructions on two files, near-identical peak RSS and 22,896 identical malformed-input error strings. This is an unqualified candidate; preserve its exact source while preparing the physical trial. The competitor run is finished.
- [#98](https://github.com/lmmx/upigz/pull/98) addresses thread-start abort under address-space limits, including accounting for concurrent decoders. The earlier repair reduced 200 aborts in 3,000 launches to zero; fallback may be slower under tight limits. Exact-head review and normal-speed qualification remain distinct from the direct-decoder gain.
- [Grouped successor](https://github.com/lmmx/upigz/tree/04b9c748844755eecd8cfa618b90923755ff3eda) forecasts 11.12 GB/s, with unresolved guards; it is deferred, not an i9 result. [Fresh placement research](https://github.com/lmmx/upigz/commit/aacfef69db7a2ed057cbeb17c7cd97411a522bc2) stopped at 90 minutes. Huge pages did not earn the forecast gain and raised peak memory from 308 to 564 MiB, with reproducible constrained concatenated-input failures. Do not repeat that intervention.

## New A/B entries

| ID | Entry | Question |
|---|---|---|
| A1 | [Fresh allocation and first write](a1-fresh-first-touch.md) | Can the extra owned-output cost be removed safely? |
| A2 | [Portable release performance](a2-portable-build.md) | Does the generic build leave material, portable performance on the table? |
| B1 | [Physical stage instrumentation](b1-hardware-observations.md) | How much useful work, hardware wait and exposed delivery cost is there? |
| B2 | [Predictive timing](b2-timing-model.md) | Can prospective timing predictions beat simple baselines across unfamiliar workloads? |

Complementary scopes already proposed: parallel first-pass/token-discovery work reduction toward 12 GB/s; Silesia CLI delivery cost; high-thread throughput rollover and load/topology balance; follow-up low-worker leadership from the isolated direct-decoder candidate. Check existing scopes and evidence before taking related work; do not overlap the reviewed candidate or crash-fix branch. No session launch or code result is implied by a proposed scope.

## Evidence and stopping rule

Start from the exact published release, pin the source and build configuration, and keep each inquiry on its own branch. Record counted work separately from timing measurements, forecasts and unknowns. Freeze predictions before implementation or held-out timing. Use matched default/JCC32 layouts, exact output/error parity, writer recovery, constrained-memory and portability controls as applicable. Preserve negative results and frozen verdicts. Reassess at approximately 60 minutes; stop by 90 minutes if no substantial falsifiable mechanism remains. A measurement-infrastructure project can finish with a tested checkpoint and precise physical handoff, without waiting for the workstation.

A VM screen is not a physical gain, an accurate RAM prediction does not validate a wall-time model, and neither implies a release. Independent review, registration and normal qualification are required. Coordinate with the shared workstation and do not interrupt active runs or delay already qualified releases. Routine work needs no repeated owner sign-off; correctness and evidence integrity are non-waivable. Judge performance trade-offs proportionately, preserving the original verdict.

## Readback for subsequent entries

Append dated records keyed by inquiry ID: branch/head and baseline, contract/corpus/workers/build, priced mechanism and frozen forecast, observed wall/CPU/RSS and confidence intervals, output/error evidence, decision and remaining blocker. Keep old predictions and outcomes intact. Cross-reference shared mechanisms only where supported by evidence; distinguish an independently measurable opportunity from a dependency on a pending candidate.

### 1 January 2027: library side

[The review of the candidates for after 0.1.6](library-candidates-review.md) sets their order, and holds the readbacks of the complementary studies. In short: [A1](a1-fresh-first-touch.md#readback-1-january-2027-stop) is stopped. [A2](a2-portable-build.md#readback-1-january-2027-take-for-017) and the block finder's branchless check go first, for 0.1.7. The low-worker and scaling branches need moving onto 0.1.6's source. The command's bounded file input writes wrong output on some valid files, and stops at its present head.

### 1 January 2027: two workers

[Two workers, after 0.1.6](low-worker.md): the low-worker hybrid, rewritten on 0.1.6, takes 13 to 17% less time on 2 workers on a cloud machine, and its loss on 64 KiB members is gone. It waits for review, and for the i9 after 0.1.7.

### 1 January 2027: high-worker scaling

[The rest of AB2 on 0.1.6](high-worker-scaling.md): neither half is taken forward. Its largest gain, at as many workers as processors, comes from running one streaming worker fewer, which the i9 had already timed at 4 to 6% on Wikidata. That is a few lines, and is offered to 0.1.7.

### 1 January 2027: the command's input

[The command's input, read on several threads](cli-input.md) replaces the bounded file input, which stays stopped. The decoder is unchanged and is given the same bytes. On 4 workers the command takes 0.883 of 0.1.6's time on Wikidata and 0.906 on Silesia, on a cloud machine. [The review](cli-input-review.md) reproduced that and asked for one repair, which is made. It waits for the i9, after 0.1.7.

### 1 January 2027: one i9 run for the three

[The registration](../2027-01-01-i9-qual-0.1.8/registration.md) puts pull requests 106, 107 and 110 on 0.1.7's source and times them together, with each one's own effect and what ships if one fails. It is frozen on published 0.1.7.

### 1 January 2027: the one-worker decoder, released in 0.1.6

- **From** `8010a06f` on 0.1.5. Our review found that it slowed files of 64 KiB members to 1.28 to 1.40 of 0.1.5's time. `c7cdf3a` repaired that before any i9 run. It was released with #98, from `8e0b991e`.
- **i9, against 0.1.5** ([VALID: PASS](../2027-01-01-i9-qual-0.1.6/result.md)): one worker on `wd-256` takes 0.8073 of the time streaming, 0.8532 for whole output and 0.8275 for the command. 4 to 20 workers
  are within 1%, and peak memory is unchanged. The decoder without #98 failed the no-loss gate on 4 workers, 1.0089 [1.0045, 1.0133].
- **Against the cloud machine's figures:** those gave about 0.82 to 0.87 on `wd-256` and Silesia. The i9's six cells are 0.79 to 0.85, so the gain carried over.
- **The one-worker weakness** named above is closed for streaming and the command. libdeflate 1.27 is still 0.8 to 1.5% faster into a new buffer.
- **Left open:** members or flushed blocks under about 4 KB, which pay for the larger table, and two workers, which are now only 1.15 to 1.34 times as fast as one.

### 1 January 2027: A2 and the block finder, released in 0.1.7

- **From** `c5cd82de` (A2, the portable build) and the block finder half of `8665c737`, on released 0.1.6. Candidate `58d14178`, released from `90a6b95e`.
- **i9, against 0.1.6** ([VALID: PASS](../2027-01-01-i9-qual-0.1.7/result.md), the second run; the first was invalid): an ordinary Cargo program on 4 to 20 workers takes 0.79 to 0.85 of the time on `wd-256` and 0.70 to 0.77 on Silesia. In the
  crate's own build Silesia takes 0.87 to 0.96 and `wd-256` 0.98 to 1.00. One worker is level, and peak memory is unchanged.
- **Against A2's cloud figures:** those gave 1.28 to 1.48 times the speed at 2 to 4 workers. On 4, the i9 gives 1.18 to 1.34.
- **A2's HOLD,** one command cell on Silesia 7.3% slower with the same machine code, didn't appear: no interval in the 50 cells lies wholly above 1.
- **Left open:** the ordinary build is still slower than the crate's own, 9.28 GB/s against 10.70 streaming `wd-256` on 20 workers. They differ in target and in optimisation across crates, and nothing has separated the two.

### 1 January 2027: the threaded read, two workers and one streaming worker fewer, released in 0.1.8

- **From** PRs 107, 110 and 106, on released 0.1.7. Released from `771b9492`.
- **i9, against 0.1.7** ([VALID: PASS](../2027-01-01-i9-qual-0.1.8/result.md), the first run): the command takes 0.76 to 0.79 of the time on 10 to 20 workers and 0.88 to 0.90 on 4. Two workers take 0.80 to 0.87. Streaming on
  20 takes 0.95 on `wd-256`. One worker is level.
- **Against the forecasts:** every one held. Each change was timed by itself in the same run, so a failure of one wouldn't have held up the others.
- **The rejected bounded read** and this one start from the same diagnosis, that the command waited for its whole file. This one still holds the whole file before it decodes, so the output and the errors are the same by construction.
- **Left open:** on 20 workers the command still takes 8 ms longer than streaming from memory on `wd-256`, 32.3 ms against 24.0. Fresh output of `wd-256` on more than two workers hasn't moved since 0.1.5.

### 1 January 2027: faster match replay, on 0.1.8

- **From** R1 (`75d97a66`, `research/016-compound-tokens`), 0.1.6's replay with a bounded loop, moved onto released 0.1.8 (`771b9492`).
- **[Result](match-replay.md), on a cloud machine with 4 workers:** streaming `wd-256` takes 0.876 [0.845, 0.907] of the time in the crate's own build and 0.962 [0.925, 1.000] in an ordinary
  Cargo program. The forecast was 0.95 for both. It meets its rule, narrowly in the second. No cell on 1 to 20 workers shows a loss.
- **[The review](match-replay-review.md)** found a 6 to 7% loss on files of long literal runs. A guard at the two calls removes it.
- **i9, against 0.1.8** ([VALID: PASS](../2027-01-01-i9-qual-0.1.9/result.md)): streaming `wd-256` on 4 workers takes 0.9517 of the time in the crate's own build and 0.9687 in an ordinary program. 2 to 20 workers take 1 to 6% less in every cell of `wd-256` and Silesia. All 24 forecasts lie in their ranges. Released as 0.1.9.
- **Against the cloud machines:** they gave 0.876 and 0.933 in the crate's own build, so both overstated it. The price from the i9's own account, 0.947, was closer.
- **Left out:** C8, which adds staging in the first pass, isn't ported.

### 1 January 2027: afternoon handoff

[Afternoon readback and successor decisions](./afternoon-readback-and-successors.md): results, review corrections, release priorities, and the next independent experiments. This dated snapshot supplements rather than replaces the earlier entries.

### 1 January 2027: 0.1.7 frozen and queued

A2 and the branchless check are `58d14178`, on exactly published 0.1.6's source. An independent review found no defect in it. [The registration](https://github.com/lmmx/upigz/blob/5aa765fd92c96c42c798d1a219a7e51dcfcf0896/docs/journal/2027-01-01-i9-qual-0.1.7/registration.md) was frozen at `5aa765fd` before any i9 timing, and times an ordinary Cargo program that depends on the library beside the crate's own build. Forecast for that program: 15 to 30% less time above one worker. One streaming worker fewer at 20 (PR 106) was reviewed at `e08bd201`, PROCEED, and is left for the release after.

### 2 January 2027: direct-length Pass-1 token decoding (`p1i`), on 0.1.9

- **From** `7f5e83e3` on `p1-direct-tokens`, changing only `src/decode/tokens.rs` and removing 22 unused lines in `src/decode/tables.rs` (zero `unsafe`; `replay.rs`, `direct.rs`, `lead.rs`, `stream.rs`, and `fresh.rs` untouched), against published `0.1.9` (`05d03b44`) with published `0.1.8` (`771b9492`) as a separate replay control.
- **[Result](pass1-direct-tokens.md) and [raw data](../../../research/pass1_tokens/README.md), on a 4-vCPU cloud host:** Callgrind `Ir` on `wd-256` 4T `stream` drops by −282.5M in `d` (−15.2% Pass-1, `__memset` eliminated) and −423.7M in `g` (−23.6% `body_fast`). Paired 4T screen (`p1i / v019`, n=144): 0.9292 [0.9093, 0.9495] wall (`d` 0.9140, `g` 0.8963, `j` 0.9794). Full 2–20T composability matrix (n=180): `p1i / v019` = 0.9399 [0.9256, 0.9544] wall, 0.9296 CPU, 1.0002 peak RSS; composes cleanly with `0.1.9`'s replay change (`p1i / v018` = 0.9119, multiplicative interaction 0.963–1.011 across 2–20T; 1T `direct.rs` control 0.9954).
- **Preserved negative results:** compound `lit+lit`/`lit+len` Pass-1 tables (`p1c`, `p1d`, `p1j`), 4 KiB chunk resize (`p1b`/`p1e` `rep stosb`), 3 KiB stack copy buffer (`p1f`), `len <= 32` ring copy (`p1g`), 4-literal unroll (`p1h`), `u8` zero-marker ring, and wider `DB`.
- **Guards and review:** 79/79 tests (`cargo test --locked` and `--profile checked`), 6-corpus SHA-256 parity, 2,000 damaged inputs (0 diffs), `RLIMIT_AS` 60–1500 MiB (100% parity), 36/36 writer recovery, and independent adversarial code review (PASS).
- **Next:** physical i9 qualification registered in [`2027-01-02-i9-qual-0.1.10/registration.md`](../2027-01-02-i9-qual-0.1.10/registration.md) against published `0.1.9` in both `d` and `g` across 1–20 workers with in-block `0.1.8` / `p1_018` replay composability.
