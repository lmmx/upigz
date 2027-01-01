# After upigz 0.1.5 — grouped replay and paired literal codes

**Research result, 1 January 2027. Defer physical qualification and release.** The best combined build saved 7.1% and 8.7% of Wikidata streaming call time at 16 workers in two VM layouts. A separate API screen saved 4.4% with an interval spanning parity. The model projects **11.12 GB/s** on the i9-10900K, well short of 12. No candidate was timed on the i9. A single-worker Silesia regression concern and a failure under address-space pressure remain open.

[Measured results](RESULTS.md) · [Work, waits and critical path](MODEL.md) · [Correctness](CHECKS.md) · [Pressure failures](PRESSURE.md) · [Reproduction](METHOD.md) · [Inactive physical proposal](REGISTRATION.md)

## What changed

* [Replay](../../src/decode/replay.rs#L240) uses one OR test on four existing command words. It proves that all four literal runs fit, excludes literal-only commands and bounds two working slices once. The commands still run in order. [Match copies](../../src/decode/replay.rs#L152) snapshot 64 elements when the **live** source is independent or the distance covers that group. Short self-references keep ordered expansion.
* [Parallel Huffman decoding](../../src/decode/tokens.rs#L192) factors the root by first-code width. A row shares the suffix selecting a possible second literal. One broadcast updates all eligible columns. It uses the same root capacity and token format. EOB, length/distance, exceptions and the slow tail retain their checks.
* No new unsafe code. The public API, default direct path, CLI, allocation policy, queueing, chunk choice and release settings are unchanged. Source equality alone does not guarantee single-thread timing or behavior under severe resource limits.

## What closed the gap

The [published curve](https://github.com/lmmx/upigz/blob/36319fbcd16c8531236ad18d2784dff86f743d81/docs/journal/2026-12-31-i9-release-0.1.5/result.md) puts 268,385,295 bytes at 25.189 ms at 16 workers. Twelve GB/s requires 22.365 ms, a saving of 2.823 ms or 11.21%.

| Stage change vs release | Predicted before combined build | Observed in isolated VM service |
|---|---:|---:|
| First pass | −10% | −2.04% |
| Worker replay including CRC | −15% | −13.41% |
| Corresponding modeled 16T wall saving | 2.292 ms | 1.056 ms |
| Corresponding modeled throughput | 11.72 GB/s | 11.12 GB/s |

The re-priced estimate closes **37.4% of the gap**, leaving 1.77 ms. Splitting the service sample by order gives 10.45 and 11.68 GB/s, a warning about precision. The 4-CPU VM oversubscribes at the requested higher worker counts. Its absolute speed and waits cannot stand in for the physical system.

Replay saves 130M simulated instructions including helpers. Paired codes eliminate 7.34M lookups but mostly remove predictable decisions. Setup, variable emission and refill leave the whole first pass **42M instructions higher** than release. Wider copies increase logical surplus by 327 MB on Wikidata. Simulated second-cache fills rise despite fewer D1 misses. With observed replay, the median modeled finish still needs about 14% less first-pass service vs 0.1.5. The [full account](MODEL.md) separates live bytes, surplus, cache proxies, measured waits and modeled dependencies.

## Breadth and stopping decision

[Decision before data](https://github.com/lmmx/upigz/pull/2#issuecomment-8268143818) · [single recheck rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8268496115)

The primary History confirmation has 16 mirrored pairs per cell and a repeated baseline. The ordinary and alternate layouts saved 7.3% and 8.2% at **10 workers**, with supporting CPU reductions. At **16 workers** their 95% call-ratio intervals are 0.899–0.961 and 0.868–0.960, with process CPU ratios 0.934 and 0.919. All eight duplicate intervals include one. Some are wide.

The separate contract screen covers both corpora, streaming, fresh, CLI and a CLI alignment control at 1/4/10/16/20 workers. All 80 exact-output checks passed. Process peak RSS ratios range from 0.995 to 1.007. The two Wikidata flags, 1T CLI and 16T fresh, cleared the sole predeclared follow-up. Both original rows remain in [the tables](RESULTS.md#guard-attribution). **Preservation of every contract has not been demonstrated.**

1. Silesia 1T fresh had a wall ratio of **1.144** (95% interval 0.905–1.446) and CPU ratio of 1.144. Three unusually long calls also consumed CPU. The unchanged direct kernel ran, and its normalized instructions and dynamic work agree. Its placement changed. The control CLI at 1T also rose 6.6%, and the 20T fresh interval excludes parity on the slow side. No secondary repeats or discarded observations.
2. The [untimed hard address-space check](PRESSURE.md) first saw two aborts on the candidate. A separate matched diagnosis reproduced worker-start failures on published 0.1.5 too. Six of 40 targeted baseline launches and eight of 40 candidate launches aborted. A child can fail allocating its alternate signal stack after a successful spawn. This establishes a shared hazard without establishing equal risk. Route it separately for a safety decision.

**Stop this line within the 90-minute budget.** The experiment met the primary VM signal requirement but failed the requirement for no material unresolved concern. The model's median is below the proposed 5% physical minimum. Another scheduling, alignment or copy-width sweep cannot resolve the evidence. A new design would need a credible way to avoid maintaining both outputs on the dependent first pass, with a priced fallback for Silesia and a proof of origin lifetime.

## Checkpoints

Each price below preceded its implementation. Rejected sources remain in history.

| Forecast | Implementation | Outcome |
|---|---|---|
| [4e1a98f](https://github.com/lmmx/upigz/blob/4e1a98f1007c5377e702a374169221ed22fae625/research/successor/PLAN.md) | [0e17032](https://github.com/lmmx/upigz/commit/0e170328c974479542b666f85dd38f9ae677ad6b) scalar root composition | [Reject](ROOT.md), 20% slower at 16T |
| [1ab64cc](https://github.com/lmmx/upigz/blob/1ab64cc5e369213b108626764c3984aa42a261fc/research/successor/PACKET.md) | [ab86649](https://github.com/lmmx/upigz/commit/ab8664947bdaa6f057454a55b092cd9c93a2ce71) snapshot and four commands | [No standalone slot](BROADCAST.md), 3.3% with a wide interval |
| [f24215e](https://github.com/lmmx/upigz/blob/f24215e67db9078ed53bcc0948cc89ea70e9c803/research/successor/BROADCAST.md) | [1c7f3cb](https://github.com/lmmx/upigz/commit/1c7f3cbe742f36d300d1e7041529a561eccceb24) factored join on grouped replay | Retain for review with both holds |
| [fc14295](https://github.com/lmmx/upigz/blob/fc14295fa0b412034de797d13e3f4e72d75664ef/research/successor/EMIT.md) | [5f8ba3d](https://github.com/lmmx/upigz/commit/5f8ba3d37ffe991a341973c477527701b96159bd) register accumulation | Reject and restore the combination, 1.54% incremental first-pass saving vs 5% minimum |

## Exact review and disposition

* Published 0.1.5 at `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`. Crate SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`. Checked VCS identity, sources and lockfile. Model and comparison tools at `36319fbcd16c8531236ad18d2784dff86f743d81`.
* Timed code at `1c7f3cbe742f36d300d1e7041529a561eccceb24`. [Review source](https://github.com/lmmx/upigz/commit/7e6f5214d44bc61c26e9f1a74f3c7d019be71d46) at `7e6f5214d44bc61c26e9f1a74f3c7d019be71d46`, `src` tree `0166e3a7bdfb5cfa9dcb6cf75829755a03f38d6a`. The review source corrects the proof, removes a redundant compile-time width and incorporates four private tests. Five executable layouts agree across all normalized load segments. [What was compared](METHOD.md) · [recorded identities](data/identity.json).
* Request one independent review of the delivered head, including live-prefix lifetime, packet and reservation bounds, overlapping root fields, tail refills, failure semantics and the method. No self-approval. The [frozen proposal](REGISTRATION.md) passed only an untimed dry check. The later pressure finding adds a second reason to defer. Leave the [competitor campaign](https://github.com/lmmx/upigz/pull/2#issuecomment-8267947489) and its signals alone. No queue entry, ready tag, adoption or release.
* Only if both concerns are resolved and the Coordinator independently admits the exact reviewed head with green checks would the one proposed run be appropriate after the existing campaign. Preserve the first outcome. A physical pass and the normal release process are required before shipping. Carry only reviewed source changes onto current master, never the historical queue from this release-based branch.

With both commit histories present, run `bash research/successor/audit.sh` from the repository root. This offline check verifies source pins and hashes, recomputes the analysis and scores, and tests the proposed protocol. It does not rerun the benchmarks.
