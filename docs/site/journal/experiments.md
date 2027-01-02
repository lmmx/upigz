---
description: "upigz's CI benchmark history (chained paired PR changes and runner-specific absolutes) plus physical i9-10900K qualification results and status."
hide:
  - navigation
  - toc
---

# Workstation experiments and CI history

This journal records research builds, individual commits and excluded workstation attempts.
For published crate measurements, see [release scaling](../benchmarks/history.md).

<div id="bench-history" data-src="../../assets/bench-history.json" markdown>
Loading the benchmark history…
</div>

## Reading the physical results

The page opens on **All results**: every verified i9-10900K measurement of one corpus under
one timing boundary, on one GB/s scale. The left panel shows each decoder by thread count, the
right panel the same results by experiment, oldest first.

- **Select an experiment** to bring it forward while the others fade. **Pin decoders** in the
  legend to compare any of them. The axes don't change, so what you see before and after
  can be compared by eye.
- **What shares a chart.** Only results with the same timing boundary, output pages and corpus
  file. **Streaming** times the call with reused scratch. **First decode** is a new process's
  first decode into fresh output. **Repeat decode** is fresh output in a process that has
  already decoded, which only #24 measured. For fresh output the clock stops when the call
  returns, or after the output is released. These are never drawn together.
- **What is joined.** A line is one decoder, at one chunk size, in one trial. Repeats are drawn
  over each other, never averaged. Nothing is joined across experiments, and no missing point is
  estimated. W5's one-thread control is drawn at one thread.
- **What decides.** Only a paired comparison within one trial does. A difference between two
  experiments is a guide. **VALID** describes the run, and a measured loss can be valid.
- **One experiment** shows a single run's arms with their paired time ratios and 95% intervals.
  Below 1 favours the candidate.
- **The attempt ledger**, under both, lists every attempt with its digest. Refused and invalid
  attempts have no plotted measurements.

## Physical i9 qualification status

The i9-10900K workstation (10 physical cores / 20 threads, dual-channel DDR4) decides rankings
and defaults under [the research charter](https://github.com/lmmx/upigz/blob/master/docs/team/research-charter/README.md).
The early attempts are recorded on
[`evidence`](https://github.com/lmmx/upigz/tree/evidence):

| attempt | date | outcome | evidence commit | bundle SHA-256 | summary |
|---|---|---|---|---|---|
| `i9-race/20261122T160855Z` | 2026-11-22 | **`REFUSED`** | [`66172b7e`](https://github.com/lmmx/upigz/tree/66172b7e6474f88fcaad254f0eb663a89d81fdcb/i9-race) | `12902a786ad8428f960b7a53af7f4f7c2dfe2b14e15b8fe2ecc0b2f0af1a5162` | Safe build failed before timing: `csrc/isal_shim.c` required `isa-l/igzip_lib.h`. Zero timed rounds. ([registration](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-11-22-i9-race-registration.md)) |
| `i9-qual/20261227T002842Z` | 2026-12-27 | **`INVALID`** | [`3a53669a`](https://github.com/lmmx/upigz/tree/3a53669aa42ea799c36e15e253e53deb7fa20e55/i9-qual) | `679d950ef4713801564b0e90049f2f16ad1d2fe7ff77f938e1dba657bb0660dc` | `INVALID_AA_NOISE_GATE` on both tracks (6/16 streaming and 14/64 fresh A/A cells failed; 545/545 adversarial checks passed). First screen verdict stands. ([PR #24](https://github.com/lmmx/upigz/pull/24)) |
| `i9-qual-overnight/20261227T013206Z` | 2026-12-27 | **`VALID_PASS`** | [`832366c2`](https://github.com/lmmx/upigz/tree/832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba/i9-qual-overnight) | `4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907` | Both tracks `VALID_PASS`; 80/80 A/A in `[0.987, 1.012]`; 545/545 exact; M3a variability persists in 8/48 cells; single build / shared process. ([result journal](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-27-i9-qual-overnight-result.md), [registration](https://github.com/lmmx/upigz/blob/1813c282e3ef6024529561edcab508c4bd121704/docs/journal/2026-12-27-i9-qual-overnight-registration.md)) |

Key limitations of the overnight `VALID_PASS` run (`m3a_lin_composed` at `ce34024c` vs
`m0_branchless_composed`, safe `#![forbid(unsafe_code)]`, 36 epochs, max 62 °C, 0 throttles,
outside load 0.22 mean / 0.41 max):

- **Variability persists in 8 of 48 cells** (8 early, 8 all, 4 late): fresh `wd-64` at 10 and
  20 threads has a slow decode roughly 1 time in 5 (`p95` 24–27% above median; drops to 5.3%
  with one CPU per core and 5.8%/3.1% with quarter-size chunks). Streaming `wd-64` (4T/10T/20T)
  and `binary` (10T) are mostly warm-up.
- **Single code layout, shared process:** all six arms ran from one binary build inside one
  process, so this run does not test code-layout sensitivity or fresh-process isolation.
- **Clock blind spot on `source` at 4 threads:** the `powersave` governor left cores near
  4.68–4.80 GHz in stretches of epochs 13–28 of the fresh track, slowing every arm alike up to
  5.6×. Paired ratios hold (`0.875` streaming, `0.929`–`0.946` fresh), while absolute `source` 4T
  GB/s (`0.22`–`0.35`) is understated.
- **Allocation & reference caveats:** `madv_hugepage` exceeds the registered 1.5× rule in
  `source 4T` and `wd-256 20T`. M1 (not part of the rule) is faster than M3a on streaming
  `wd-64` at 10T/20T and fresh `madv_hugepage` `wd-256` at 10T/20T, and ties on streaming `wd-256`
  at 20T (`6.28` vs `6.29` GB/s).

### Two-layout qualifications

Each sample ran in a fresh process. The charts use the scorer's pooled measurements
from the ordinary and 32-byte-aligned layouts. The build verifies each archive against
its SHA-256 sidecar, the journal digest and the registered commit, then checks every file
in the run manifest. The Git build also checks the evidence commit.

- [**#30 · M3a**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-27-i9-physical-result.md)
  passed all five timing tests in two layouts. It accepts some invalid codes and is slow on
  many small members. Both issues limit adoption.
- [**#33 · W6**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-27-i9-w6-result.md)
  returned a valid run. Streaming, single and guard lost. The stored-block decision was invalid
  because an A/A interval exceeded the noise limit. Nothing qualified for adoption.
- [**#34 · Repaired M3a**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-28-i9-m3a-repaired-result.md)
  passed both streaming chunk decisions and the same-size streaming guard. On `wd-256` at
  10 threads, 256 KiB chunks reached **8.61 GB/s** against M3a's **6.62 GB/s** with 1 MiB
  chunks. The scorer flagged this cell as variable. The paired time ratio was 0.769
  (95% interval 0.767–0.772). The **fresh-output guard was a LOSS**. With equal chunks,
  fresh calls on `heldout-docs` took 9.9% longer at 10 threads and 8.1% longer at 20,
  exceeding the 5% limit. The [release decision](../benchmarks/history.md#research-behind-010)
  later adopted the streaming route. This run measured a research build.

### 0.1.1's candidates

Two candidates for 0.1.1 were each measured once against the published 0.1.0, on `wd-256` and Silesia.
Both runs were valid, and both **failed** the registered rule. Those verdicts stand.

- [**#56 · V1**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-qual-0.1.1/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/fd0cd0f2632a16aeed6a28d04948a88bcfcd5324/i9-qual-0-1-1/20261230T162918Z.tar.gz))
  was **VALID: FAIL (primary_no_loss)**. One thread was 1.13 to 1.63 times as fast. One cell of 24 failed: fresh
  output on `wd-256` at 20 threads took 0.61% longer (time ratio 1.0061, 95% interval 1.0007–1.0115).
  Louis accepted that one loss, and V1 is [released as 0.1.1](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-v0.1.1-release.md).
- [**#56 · V2**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-qual-0.1.1-v2/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/b94c1fb8226a76136ddd75323bf2101c38664d50/i9-qual-0-1-1-v2/20261230T170849Z.tar.gz))
  added targeted thread wakeups and was **VALID: FAIL (primary_no_loss, secondary_bounded)**. At 10 threads, fresh
  output took 7.5% longer on `wd-256` and 8.5% longer on Silesia. It is rejected.

### 0.1.2's candidate

- [**#66 · Joined writes**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-qual-0.1.2/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/c587e97dec7fb4949d712da236363337513edc4d/i9-qual-0-1-2/20261230T195801Z.tar.gz))
  was **VALID: FAIL (sync_1t_gain)** against the published 0.1.1. On a file flushed after every line, one thread was 1.40
  times as fast streaming and 1.55 times into a pipe, where the rule asked for 2. Every other condition
  passed, and `wd-256` and Silesia moved by 1% at most. The verdict stands. Louis accepted the smaller gain, and it is
  [released as 0.1.2](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-v0.1.2-release.md).

### 0.1.3's candidate

- [**#72 · Direct fresh output**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-qual-0.1.3/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/3b45099f05dd8a1f5d8caf58853aa9e0b170d9df/i9-qual-0-1-3/20261230T235809Z.tar.gz))
  was **VALID: FAIL (primary_no_loss, secondary_bounded)** against the published 0.1.2. Whole output on `wd-256` was 2.35 times
  as fast on 10 threads and 3.08 times on 20. On 2 threads it took 15% longer, and on Silesia 8% longer, because 0.1.2 ran one thread
  more than it was asked for. The verdict stands. The trade was judged worth making, and it is
  [released as 0.1.3](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-v0.1.3-release.md).

### 0.1.4's candidates

- [**#81 · Streaming live storage (Attempt 1)**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.4/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/2b0ed8e5d95cf7d9b45e5bd1a0ca64be55ff0a7a/i9-qual-0-1-4/20261231T110949Z.tar.gz))
  was **VALID: FAIL (primary_no_loss, secondary_bounded)** against the published 0.1.3. Peak streaming RSS fell 18.5–33.1%
  on `wd-256` (69.5 to 56.3 MiB on 10 threads, 99.7 to 66.7 MiB on 20) and 16.5–21.0% on Silesia, matching the frozen forecast to
  4.17% median error; 20-thread streaming on `wd-256` jumped +20.3% (7.69 to 9.25 GB/s) and 4 threads gained +8.1%. At 10 threads,
  serial spawn locking and 11th-thread replay contention cost 7.5% on `wd-256` streaming, 8.9% on Silesia streaming and 4.5% on
  `wd-256` fresh. The verdict stands and Attempt 1 is not adopted.
- [**#81 · Streaming live storage v2 (10T scheduling fix)**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.4-v2/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/f71ba55526835e1e98a9fe28ee115ce2287d95d4/i9-qual-0-1-4-v2/20261231T125124Z.tar.gz))
  was **VALID: PASS** against the published 0.1.3 across all four unchanged gates. Removing the spawn-loop mutex lock, switching to
  work-stealing `HeadReplay`, and sizing decoupled pools (`out_cap` 2/5/6, `tok_cap` 5/14/24) removed the 10-thread loss: streaming
  there is level with 0.1.3 (8.30 and 8.37 GB/s on `wd-256`, 3.92 and 3.96 on Silesia). `wd-256` is faster at 4 threads (+1.1%) and at 20
  (7.70 to 9.38 GB/s, +21.9%), while cutting streaming peak RSS by 14.9–31.7% on `wd-256` (69.5 to 59.4 MiB at 10T, 99.5 to 68.0 MiB at 20T; 0.38% median forecast
  error) and preserving 0.1.3's fresh-output performance. It is
  [released as 0.1.4](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-v0.1.4-release.md).

### 0.1.5's candidate

- [**#93 · Cheaper copying of repeated text (first attempt)**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.5/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/4511411893d3c8ed9e5bf76482ba6068354a39b8/i9-qual-0-1-5/20261231T171113Z.tar.gz))
  was **VALID: FAIL (primary_no_loss)** against the published 0.1.4. Streaming `wd-256` on 20 threads went from 9.33 to 10.63 GB/s, but the command on
  1 thread took 0.6% longer, 1.0062 [1.0003, 1.0120]. The verdict stands.
- [**#93 · The one re-run**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.5/rerun-result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/093c6dd4060f833d9cd312fd464e4a6b7091ac9a/i9-qual-0-1-5/20261231T183427Z.tar.gz))
  of the same recipe and candidate was **VALID: PASS** on all four gates. Its rule was written before its data. The command on 1 thread was level, 1.0006 [0.9951, 1.0061], and
  streaming on 20 threads went from 9.38 to 10.585 GB/s. It is
  [released as 0.1.5](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-v0.1.5-release.md).

### 0.1.6's candidate

- [**#100 · A faster decoder for one thread, with the thread-start repair (#98)**](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.6/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/e3093975932c5e73562e1edb594fb43751b6974a/i9-qual-0-1-6/20270101T122727Z.tar.gz))
  was **VALID: PASS** on all four gates against the published 0.1.5. On one thread, streaming `wd-256` went from 1.55 to 1.92 GB/s and the command from 1.48 to
  1.79. On 4 to 20 threads every estimate was within 1%. The decoder without the repair was judged too, and **failed** the no-loss gate on 4 threads,
  1.0089 [1.0045, 1.0133]. It is [released as 0.1.6](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-v0.1.6-release.md).

### 0.1.7's candidate

- [**#108 · Match copies that stay fast in any build, and a faster block finder**](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.7/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/8be17fa5d8172684064a37e7107bfe2b49f4d4e6/i9-qual-0-1-7/20270101T153641Z.tar.gz))
  was **VALID: PASS** on all four gates against the published 0.1.6. This was the first valid run to time an ordinary Cargo program that depends on upigz. On 20 threads that program streams
  `wd-256` at 9.28 GB/s, from 7.31, and Silesia at 4.66, from 3.27. In upigz's own build, Silesia takes 4 to 13% less time on 4 threads or more. One thread is level.
  [A first run](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.7/attempt-2.md) was **INVALID** on one A/A control, had too few pairs for that build's variation, and decides nothing.
  It is [released as 0.1.7](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-v0.1.7-release.md).

### 0.1.8's candidate

- [**#107, with #106 and #110 · A faster command, two threads and default**](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.8/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/08cf941acb23feeae2287541bb5f7b238dfeb369/i9-qual-0-1-8/20270101T174931Z.tar.gz))
  was **VALID: PASS** on every gate against the published 0.1.7, and each of the three changes showed its own gain. On 20 threads the command decodes `wd-256` at 8.32 GB/s, from 6.36, and Silesia at 4.21, from 3.19,
  because its file is read on the decoding threads. Exactly 2 threads take 13 to 20% less time. Streaming on 20 threads takes 2 to 6% less, with one decoding thread fewer. One thread is level.
  It is [released as 0.1.8](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-v0.1.8-release.md).

### 0.1.9's candidate

- [**#119 · Faster match replay**](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.9/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/e99c67a3afa4ef2b7bf06dd5e866ad0043bd3268/i9-qual-0-1-9/20270101T210137Z.tar.gz))
  was **VALID: PASS** on all five gates against the published 0.1.8. The bytes before a repeat are copied 32 at a time, where the number of them was checked before. On 2 threads or more, `wd-256` and Silesia take 1 to 6% less time.
  On 20 threads `wd-256` streams at 11.81 GB/s, from 11.19, and 1.34 GB of Wikidata at 13.84, from 13.07. An ordinary Cargo program gains 2 to 4%. One thread is level.
  It is [released as 0.1.9](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-v0.1.9-release.md).

### 0.1.10's candidate

- [**#124 · Reading a long file as it is decoded, and one-lookup match lengths**](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-02-i9-qual-0.1.10-both/result.md)
  ([bundle](https://github.com/lmmx/upigz/blob/1194cd57c546385e42d18fae2cab031223cc7d2a/i9-qual-0-1-10-both/20270102T032108Z.tar.gz))
  was **VALID: PASS, ONE CHANGE** against the published 0.1.9. The command's new way of reading passed every gate by itself: 6 to 19% less time on 4 threads or more, in about half the memory or less. On 20 threads it decodes `wd-256` at 10.24 GB/s, from 8.92.
  The match lengths missed the gain they had to show in the crate's own build, 2.3% where 3% was asked, so the two together failed. They gain 7 to 12% on `wd-256` in an ordinary Cargo program.
  The reading change is [released as 0.1.10](https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-02-v0.1.10-release.md).
- **Its first attempt** was **INVALID**: two identical copies of 0.1.9 differed too much on one file. It decided nothing, and neither did an earlier run of #123 alone, for the same reason.

### Later invalid attempts

The following attempts produced no figures to plot. Some stopped early. Others finished
but missed a registered quality check.

- [**#37 · Pay-once fresh output**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-28-i9-pay-once-result.md)
  was **INVALID (MACHINERY)**. The workstation hung after 61 of 167 batches. The cause is
  unknown and the partial timings give no verdict.
- [**#32 · W5's surviving routes**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-29-i9-w5-result.md)
  was **INVALID (MACHINERY)**. The run was cut off after 146 of 176 batches, before it could
  record an outcome. The cause is unknown, and the archive doesn't show whether the workstation
  hung. There is no verdict on `direct`, `split` or `bypass`.
- [**#39 · Decoder-free calibration**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-29-i9-independent-result.md)
  was **INVALID (quality)**. Nine stability and observer checks failed. The protocol
  withholds the contrasts and releases no calibration.
- [**#41 · Competitor study**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-29-i9-decoder-study-result.md)
  was **INVALID** before its first decode, through a fault in the recipe. The workstation's
  default Python lacks `os.memfd_create`, which the study needs to capture output. Nothing was
  timed and no stability check was reached, so there is no i9 comparison with rapidgzip or
  any other decoder.
- [**#44 · Repaired M3a's fresh output with R6**](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-29-m3a-fresh-result.md)
  was **INVALID (A/A)**. All 83 batches ran and every output was exact, but the decoder didn't
  agree closely enough with an identical copy of itself. Five of 48 intervals went outside 0.95
  to 1.05, on `binary` and `heldout-docs` at 10 threads. R6 isn't qualified for fresh output,
  and #34's verdicts stand.
- [**#51 · Published upigz 0.1.0**](https://github.com/lmmx/upigz/blob/53dbce15c37177a24c1c3ec4a28898288412a24a/docs/journal/2026-12-30-i9-release-0.1.0-result.md)
  was **INVALID (A/A)**. All 32 output checks passed. Across 32 measured rounds, the
  95% interval comparing two identical 10-worker streaming configurations reached
  1.05558, above the 1.05 limit. The rule excludes every measurement in the run.
  The [workstation receipt](https://github.com/lmmx/upigz/pull/2#issuecomment-8217324575)
  preserves the attempt. The 0.1.0 curves in [History](../benchmarks/history.md) come
  entirely from [a separate, validated run](https://github.com/lmmx/upigz/blob/13f1b277c9b32cda3fc925fbfe107fa513530b17/docs/journal/2026-12-30-i9-release-0.1.0-v2/result.md).

## CI history

CI measures CLI end-to-end performance of the safe default build on GitHub Actions. Chaining assumes each paired
relative change carries across runners. A missing decoder link starts a new segment.

- **Chained CI changes**: each merged pull request's paired benchmark (its head against
  its base, both safe default builds, 10 shuffled rounds on one GitHub runner,
  [`bench/links.py`](https://github.com/lmmx/upigz/blob/master/bench/links.py)). The top panel
  multiplies those paired changes over time (relative `%`, or anchored to one runner model's
  newest master record in `Absolute` mode); the bottom panel shows each merge's own paired change
  and 95% interval. Merges that left the decoder unchanged are hollow A/A pairs and add nothing.
  Merges before PR benchmarking existed are backfilled against their first parent.
- **Absolute by runner**: master's recorded MB/s, CPU seconds, wall seconds and peak RSS. GitHub's
  runners vary in CPU model, so each runner model is plotted on its own axis — never joined or
  mixed with another runner model, another
  [bench meaning major](https://github.com/lmmx/upigz/blob/master/bench/CHANGELOG.md), or
  another corpus SHA-256.

### CI workload, builds, and timing boundaries

- **Workload.** One gzip member: the first 256 MiB of the dated Wikidata JSON dump of
  16 November 2026 (`wd-256.json.gz`), whole lines, compressed with `gzip -6 -n` (40 MB,
  decoded SHA-256 `5de4eebf4865…`). Every arm's output is checked against that SHA-256 before
  timing.
- **Build.** CI benchmarks build `cargo build --release` — the **safe default build**, without
  `--features unchecked`.
- **Requested vs active workers, and streaming vs fresh output.** At 2 and 4 requested threads,
  `upigz zcat` runs `par::stream` with `T` worker threads plus 1 coordinator/writer thread
  (`cap = T + 2` chunks in flight, compressed file read upfront, CRC-32 and ISIZE checked). At
  1 requested thread, merges `#10`–`#20` ran `par::stream` (~132 MB peak RSS on EPYC 9V74);
  PR `#21` (`2913d1e`) switched 1-thread `zcat` to a fresh whole-output buffer
  (`fast::Decoder::run::<u8>` into `vec![0; want_len + 128 KiB]`, ~553 MB peak RSS on
  EPYC 7763, `-15.4%` wall time and `+318%` peak RSS in that paired link).
- **Notable safe-build change.** PR `#16` (`37713bd`) moved the `unchecked` kernel to parity with
  libdeflate on the research host, but regressed the **safe default CI build** on `wd-256` by
  about `+4.5%` wall at 1 thread and `+6.2%` wall at 4 threads in the backfilled paired links.
- **0.1.0's decoder.** From 0.1.0 the benchmark runs `upigz -p T`, the repaired M3a decoder, which
  streams at every thread count. Commits before it ran the first prototype's `zcat`, so the pull
  request that brought it in is a change of decoder, not a tuning of one.

Analytical W3/W5 cost-model forecasts and cloud VM dry runs prepared on `research/*` branches are
planning and harness-verification artifacts, not benchmark results.

## Raw records

- CI results and paired links: [`bench-results`](https://github.com/lmmx/upigz/tree/bench-results)
  (`records.jsonl`, `links.jsonl`, `runs/<commit>.json`, `raw/<commit>.jsonl`).
- Workstation bundles: [`evidence`](https://github.com/lmmx/upigz/tree/evidence).
- Overnight result journal: [`docs/journal/2026-12-27-i9-qual-overnight-result.md`](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-27-i9-qual-overnight-result.md).
- Cloud research-host baselines and journals: [Prototype races](prototype.md).
- Latest CI comparison against other decoders: [CI evidence](../benchmarks/ci.md).
