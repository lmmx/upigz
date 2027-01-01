# Can a single compressed bit cursor replace the refill recurrence?

10:44 UTC. [The tree split](data/split-model.json) is competitive in Wikidata first-pass time (185.17 ms vs 183.34 packed and 207.99 release) and saves 228M Silesia first-pass instructions vs packed, but Wikidata rises to 1.912G. The re-priced model reaches only 11.77. Carry forward the per-tree distinction as a guard, not that loop.

Independent [block clocks](data/clocks.log), medians in ms of six calls (python3 clock_report.py data/clocks.log). Each triple is header and ordinary table preparation, optional classification and join, and decode body. The baseline middle column contains an empty clock reading per block, indicating timer overhead. These clocks change code placement and should not be substituted for the uninstrumented comparison.

| Input | Arm | Tables | Extra setup | Body |
|---|---|---:|---:|---:|
| Wikidata | release | 15.39 | 0.18 | 194.50 |
| Wikidata | previous group | 15.20 | 5.76 | 167.22 |
| Wikidata | split | 15.28 | 5.06 | 167.87 |
| Silesia | release | 8.46 | 0.08 | 264.86 |
| Silesia | previous group | 8.45 | 1.63 | 261.25 |
| Silesia | split | 8.37 | 0.13 | 252.61 |

Even free pairing therefore leaves most of the necessary reduction to the body. The reload after a turn combines a partial word and a shifted, overlapping input word. It carries bit count, byte position and suffix through the copy. Try reloading from the current byte at its intra-byte offset, retaining the lookahead entry from before reload. Count consumed bits modulo 64. A turn starts with at least 57 available. Rebase before distance only when needed, and convert back to the checked reader without consuming any prefetched code on exit. Preserve the original validated tail, input runway and failure semantics. Keep the dense/sparse decision. Charge a load-to-use dependence against shaving roughly 6–10 reload and spill instructions on ~13M turns. Aim for 5–7% faster discovery than split on Wikidata. [Assume](data/cursor-forecast.json) service ratios 0.85, 0.866, 0.85 against release. Reject if the new dependence eats the saving. Compare same cuts with split and release. No selection by a single wall result.
