# Fresh placement experiment • 1 January 2027

Start 03:18:53 UTC. Reassess by 04:48:53. Research branch only. No workstation actions.
Use the published crate (SHA-256 31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197,
VCS 82faf6d60cc887c1d3dec695ffca30dd523f5ca1), identical src and lock. No changes to direct decode,
system allocator or ownership of the fresh Vec. Compare ordinary D and aligned J on pinned 1.99.1.
The two inputs and hashes are from bench/qual_0_1_5/protocol.py.

[History](https://github.com/lmmx/upigz/blob/36319fb/docs/journal/2026-12-31-i9-release-0.1.5/result.md):
268385295 bytes, fresh at 20 workers 28.909 ms, target 24.399 ms, stream at 20 workers 25.212 ms,
peak 25.189 ms at 16. Even matching the 20-worker stream leaves 0.813 ms. The gap is a net
difference across two pipelines, not a measurement of page fault time.
[Held](https://github.com/lmmx/upigz/blob/04b9c74/research/successor/README.md):
paired roots left first-pass work, layout and address-space concerns. No credit for that branch.
[#98](https://github.com/lmmx/upigz/blob/ae566e4/docs/journal/2027-01-01-thread-start-room/README.md):
runtime start can abort even on release. Its headroom heuristic and single-worker fallback are not
in this comparison. Check pressure separately. No allocator changes, pre-touched return, output
recycling, post-return work, weaker validation or speculative physical submission.

Measure fresh with diagnostic events and contrast explicit page touches inside replay with
ordinary cold replay. Attribute CRC within replay, not alongside it. Account for bounded live
work, order and worker reuse. Never count oversubscribed VM waits as i9 stalls. Price the
specific intervention before changing production code. Retain failed sources and all screens.
For confirmation use separate processes, exact bytes before timing, randomized mirrored pairs
and the same baseline binary twice as a noise control. Primary Wikidata fresh 20 and 16,
secondary Silesia. Require at least 5% time reduction at 20 in both layouts with paired 95%
intervals excluding parity, support at 16 and from CPU and release-inclusive time, credible
transfer, no material guard concern or unresolved new safety risk for a handoff. Check all
History worker counts on both corpora, fresh, stream and CLI including one worker. Report
negative results even where the machine cannot resolve a small difference. The i9 alone decides.
