# Fixed-span copies on 0.1.4

[Decision before data](PLAN.md) · [earlier screens](COPIES.md) · [decoder-only source](https://github.com/lmmx/upigz/commit/d529610426e4a6118775b05aa6e3724a9680f25a) · [independent qualification rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8259588819)

## Which work matters

The [single-worker and storage analysis](../../docs/journal/2026-12-30-0-1-0-resource-costs.md) separates output first touch and direct decode. Its [independent audit](../../docs/journal/2026-12-30-c1-c2-c3-independent-audit.md) covers the single-worker route. The [coalescing qualification](../../docs/journal/2026-12-30-i9-qual-0.1.2/registration.md) finds no sync flushes in this Wikidata member. Reuse those results. Direct decode, serial output growth and write coalescing are outside the intervention. The [concurrent scheduling diagnosis](https://github.com/lmmx/upigz/pull/2#issuecomment-8259800934) identifies handoff under the lock. Count that service once and retime any combined build. A faster window resolver reduces the work available to hide.

After the [first formulation](COPIES.md), [cursor](evidence/cursor.jsonl) tried counting output at ring rewind instead of per symbol, plus explicit distance and length bounds from the tables. Packing up to three literals into one append cost more on the 4T point estimates and had no persuasive advantage. Drop it. Adding a second set of copies before checking length reduced decisions at the cost of extra stores. The 20T A/A ratio in this screen was 0.953 [0.922, 0.985]. Keep these data as exploration only.

The separate [width comparison](evidence/wide.jsonl) gave 20T wall ratios 0.948 D / 0.884 J for the 32-element loop and 0.893 D / 0.891 J for 64. At 10T the latter gave 0.919 / 0.918. The Silesia 20T stream point estimates slightly favored 32 (0.926 / 0.924 vs 0.954 / 0.937), Wikidata fresh favored 64 (0.862 / 0.947 vs 0.942 / 0.992). Choose 64 for independent confirmation given the primary task and balance across layouts. No claim of a significant 64 vs 32 difference.

## Costs in isolation and along the bounded stream

Mirrored base, candidate, candidate, base, five diagnostic rounds each, after the all-chunk output and CRC check. Each service is the sum of the ten-sample medians by chunk. [Readback](evidence/exposure.json) via `python3 exposure.py`. The point of the model is to distinguish the lock, ordered replay and critical first pass from total CPU.

| Service | Wikidata base → candidate, ms | Silesia base → candidate, ms | Wikidata 20T exposed saving, ms |
|---|---:|---:|---:|
| First pass | 225.81 → 201.02 | 275.65 → 270.69 | 1.69 (0.87–2.09) |
| Handoff | 4.04 → 1.66 | 10.51 → 2.86 | 0.64 (0.52–0.95) |
| Worker replay | 74.16 → 60.09 | 88.12 → 81.81 | 1.28 (0.73–1.75) |
| Striped replay | 78.57 → 60.97 | 89.04 → 75.95 | alternative to worker replay |

Use the worker replay ratio for either replay in the original [18 scenarios](price.py), and keep the unaccelerated residual cost in each. First pass and replay together project 2.99 ms exposed, the three changes together 3.59 ms (3.09–4.15), half the measured reductions 1.92 ms (1.60–2.19), one third 1.28 ms (1.06–1.65). The 1.853 ms target is plausible and sensitive to transfer. SMT, overcopy and scheduling on this particular Intel machine require a physical measurement. These ranges describe assumptions and cannot establish a 10 GB/s result.

## Ablations and confirmation

[Production-form ablation](evidence/attribution.jsonl), 12 mirrored pairs, ordinary build. Each compares with the published crate.

| Change | Wikidata stream 4T | Wikidata stream 20T (95% interval) |
|---|---:|---:|
| Only first-pass copy | 0.934 | 0.960 (0.922–1.000) |
| Only both replay copies | 0.946 | 0.936 (0.889–0.987) |
| No masked handoff | 0.881 | 0.921 (0.874–0.970) |
| Old first-pass bookkeeping and bounds | 0.875 | 0.902 (0.870–0.934) |
| All | 0.866 | 0.922 (0.864–0.984) |
| Same baseline executable twice | 0.962 | 1.028 (0.967–1.092) |

The two copy changes have independent support. This ablation cannot resolve the two smaller increments. The isolated handoff savings and the per-stripe count invariant justify the simpler implementation without claiming individual end-to-end wins. The final commit adds a compile-time margin assertion, strengthens a test and clarifies the comment. Extracted .text sections match the ablated production-form executable byte for byte for D and J. Full executable hashes differ, so the exact source received a separate confirmation.

[Exact d529610 confirmation](evidence/confirmation.jsonl), 24 mirrored pairs for each cell, independently rebuilt against the published crate. Each arm's complete bytes matched the raw corpus before timing. The ratio is candidate / baseline, smaller is better. Second and third numeric columns include process startup, input and teardown. Peak is the ratio of medians measured by wait4.

| Layout and threads | Public call (95% interval) | Process wall | Process CPU | Peak RSS | A/A public call (95% interval) |
|---|---:|---:|---:|---:|---:|
| D 20 | 0.903 (0.872–0.936) | 0.902 | 0.889 | 0.999 | 1.015 (0.989–1.042) |
| J 20 | 0.929 (0.898–0.961) | 0.940 | 0.928 | 1.000 | 1.021 (0.985–1.058) |
| D 10 | 0.901 (0.873–0.931) | 0.916 | 0.912 | 0.999 | 1.019 (0.991–1.048) |
| J 10 | 0.923 (0.885–0.963) | 0.938 | 0.923 | 0.998 | 0.982 (0.953–1.011) |

`python3 verify.py` checks sample counts, executable identities in the checks, seeded mirrored orders and every interval from the stored rows. 4 CPUs of quota on a virtual EPYC, 10/20T oversubscribed. These measurements support a short frozen physical test only.
