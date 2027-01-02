# Evening Antigravity programme — 1 January 2027

Handoffs prepared at 21:34 UTC, journalled at 22:58 UTC at Louis's request ("Keep it pushing"). Follow-up to the [morning A/B programme](README.md) and [afternoon readback](afternoon-readback-and-successors.md). The complementary two mibz2 investigations are recorded in its [evening journal](https://github.com/lmmx/mibz2/blob/master/docs/journal/2027-01-01-performance-research/evening-antigravity-programme.md). The four prior Antigravity sessions were reported finished; these are fresh handoffs, not verified live session status. Exact original prompts are preserved below. As of this entry, no new branch or result is attributed to either prompt.

## Context and decision

The accepted [0.1.9 qualification](https://github.com/lmmx/upigz/pull/119) uses the match-replay change, not the first pass: 114 exact output checks and all five gates passed. At 20 workers, standard Wikidata streaming was 11.189 → 11.807 GB/s, fresh 9.319 → 9.599, CLI 8.541 → 8.790; long wd-race streaming 13.066 → 13.840. The latter is a different corpus. 0.1.9 was merged at `05d03b44266b00f9ff3cc443a0b7b879f811a856` and [published on crates.io](https://crates.io/crates/upigz/0.1.9); published-crate History registration [#120](https://github.com/lmmx/upigz/pull/120) is merged. The qualification is not that later History measurement. Standard Wikidata needs approximately 1.61% less time from the qualified streaming result to reach 12 GB/s, not a reason to waive any guard.

Two lines remain deliberately separate:

| New Antigravity session | Why now | Scope and advancement |
|---|---|---|
| Pass-one useful work reduction | [#112](https://github.com/lmmx/upigz/pull/112) and [#114](https://github.com/lmmx/upigz/pull/114): branch misprediction is expensive but extra instructions defeated branchless variants; store stalls were too small to pay for another cursor rewrite. Replay's independently qualified win does not solve pass one. | Remove actual entropy/token front-end work; aim for standard Wikidata 12 GB/s while preserving the replay control, APIs, and low-worker gains. |
| Close the remaining CLI gap | 0.1.8's parallel input read halved the exposed standard Wikidata CLI gap from approximately 17 to 8 ms. Remaining input preparation, discovery, output and teardown costs need timing, not assumptions. | Aim for 10 GB/s standard Wikidata CLI, with safe regular file and streaming contracts. Earlier bounded-read experiment could report incorrect bytes as success, so do not revive it. |

The separately proposed Codex generalisation of low-concurrency scheduling is complementary: distinguish structural availability and useful overlap rather than extend a literal two-worker special case. Do not edit its scheduling or 0.1.9 replay and release work in these investigations. A handoff to a new session does not establish that it launched, claimed work, or registered a physical run.

## Working method

These are four complementary research handoffs, not four release commitments. Each investigates a measured cost rather than blindly tuning a parameter. Compare exact-source controls, preserve independent negative results and allow useful, composable smaller gains to survive even when the stretch target is not reached. Reassess after 60 minutes; after 90 minutes without a credible material next step, stop candidate development, publish the evidence and relinquish the investigation. Do not turn an arbitrary clock limit into abandonment of a promising mechanism. Do not consume the shared i9 queue without independent review of an exact candidate and frozen plan. Maintain correctness, memory, and breadth guards; no new unsafe.

For each readback, record exact branch and source SHA, baseline, frozen prediction, measured cost reduction and exposed end-to-end time, D/J and ordinary-build evidence where applicable, regressions and uncertainty, correctness and memory receipts, disposition (continue, independently review, or STOP), and the next falsifiable step. Do not promote a VM forecast to a physical result or a physical candidate to a released result.

## 1. Pass-one useful work reduction — exact prompt

```text
Investigate first-pass DEFLATE decoding from the exact latest published upigz, or from 0.1.8 while 0.1.9 is being shipped. Treat the qualifying replay change as a separate control. Our goal is to cross 12 GB/s on standard Wikidata, not the longer wd-race file.

Read the physical branch/stall study (#112/#114) and the negative branchless/compound-token and parallel-front results. Branch misses were expensive, but removing branches by adding many instructions lost; store stalls were too small to justify another cursor rewrite. Find actual useful-work reduction in the entropy/token front end: fewer dependent lookups, redundant table work or instructions per decoded token, rather than trading branches for more work. Price the candidates from measured operation frequencies and exposed caller time before editing.

Keep the replay kernel, low-worker scheduling research, and release branch untouched. Screen both code layouts and ordinary Cargo builds on multiple corpora, 1/2/4/10/16/20 workers, fresh and streaming, with exact output/error, memory and writer-recovery guards. Pursue iterative improvements even if the first gain alone falls short of 12 GB/s; checkpoint independently useful changes and quantify composability. Reassess at 60 minutes; stop after 90 minutes without a concrete material next lever. Independent review before any physical run. No new unsafe or unreviewed queue changes.
```

## 2. Close the remaining CLI gap — exact prompt

```text
Investigate the remaining CLI cost from exact published upigz 0.1.8 or later. The previous serial read was fixed: at 20 workers standard Wikidata now spends roughly 8 ms more in the CLI than in the memory-stream API, down from 17 ms. Find which of those remaining milliseconds are exposed input preparation, first touch, discovery barrier, output delivery or teardown, and target a materially smaller end-to-end gap.

Do not revive the prior bounded-read design that returned wrong bytes as success, or assume asynchronous I/O is free. Measure warm and genuinely cold input, regular files, stdin/FIFOs, output files and pipes; preserve exact errors, byte-prefix contracts, bounded memory and safe allocation under hard limits. Include Silesia, wd-256 and wd-race with matched API controls. Price at least two mechanisms before implementing; favour removing actual work or overlapping independent work without delaying the first output. Test correctness first, then paired D/J and generic builds at 1/2/4/10/20 workers. Leave decoder/replay and low-worker research untouched.

Aim for a credible path toward 10 GB/s CLI on standard Wikidata without sacrificing other APIs; advance smaller robust gains if independently valuable. Reassess at 60 minutes; stop after 90 minutes without a worthwhile falsifiable next step. Preserve evidence and exact-head handoff; do not disturb 0.1.9 release or queue physical work without review.
```

## Readback ledger

| Investigation | Exact branch / commit | Evidence | Disposition |
|---|---|---|---|
| Pass-one useful work reduction | `p1-direct-tokens`, `7f5e83e3` (#123) | [i9, against 0.1.9](../2027-01-02-i9-qual-0.1.10-both/result.md): streaming `wd-256` on 4 workers 0.977 of the time in the crate's own build and 0.883 in an ordinary one. 11.92 GB/s on 20, so 12 wasn't reached | Refused as it stands: at most 0.97 was asked in both builds. A gain in the ordinary build that a new registration could ask about |
| Close the remaining CLI gap | `research/cli-remaining-cost`, `fabd6edb` (#122), corrected as `9e218efd` (#124) | The same run: the command on `wd-256` 0.872 of the time on 20 workers, 10.24 GB/s, with 0.54 of the memory | Released as 0.1.10 |
