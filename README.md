# M3a fresh output, local research records

Local diagnostics on a quota-limited VM. These records are separate from the workstation evidence archive. No i9 qualification, approval or dispatch.

## Decision on 29 December 2026

Keep [R6 at d7a5afc](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d)
for research. [Results, method and limits](https://github.com/lmmx/upigz/blob/2e34f3b698b51b689b2b57a8cd5640e6f633b26a/docs/journal/2026-12-29-m3a-fresh-hillclimb.md)
and the [fresh-only proposal](https://github.com/lmmx/upigz/blob/2e34f3b698b51b689b2b57a8cd5640e6f633b26a/docs/journal/2026-12-29-m3a-fresh-qualification.md)
are pinned at the reviewed head `2e34f3b`. **HELD**. The existing i9
decisions stand, including the streaming chunk rule. The new proposal
keeps all 12 fresh guard panels, both metrics and all original gates.
It requires separate owner authority, review of any release head and
green checks before release.

[Local confirmation](validate) used fresh calls against qualified M3a.
Each row pools 60 mirrored pairs across the ordinary and aligned builds.
Values are candidate time divided by control time, with exploratory 95%
intervals. Release includes dropping the output after hashing.

| Cell | API | With release |
|---|---:|---:|
| heldout-docs 10T | 0.838 [0.812, 0.864] | 0.840 [0.815, 0.867] |
| heldout-docs 20T | 0.879 [0.855, 0.904] | 0.882 [0.858, 0.907] |
| binary 20T | 0.898 [0.872, 0.925] | 0.901 [0.875, 0.928] |

Only 19/48 copy intervals in confirmation fit the 5% band. Docs was a
tuning input. The [many-member check](small) against the earlier correction
has adverse but uncertain points at both thread counts. The [dry machinery
check](held-dry) is **INVALID (A/A)**, 0/8. Its sealed receipt replays
exactly. No local result establishes performance on the workstation.

### Where to verify the work

| Record | What to check |
|---|---|
| [Pre-measurement plan](https://github.com/lmmx/upigz/blob/bd7e0043e63a6ddcce99b7b074cfd288ee69799c/bench/fresh_climb/PLAN.md) and [round log](https://github.com/lmmx/upigz/blob/2e34f3b698b51b689b2b57a8cd5640e6f633b26a/bench/fresh_climb/LOG.md) | Ten exploratory comparisons, including rejected variants, 23,768 timed calls and 474 preflights |
| [R7](r7/contrasts.txt), [R9](r9) and [R9b](r9b) | Separate search cost from overlap, remove early continuation, reverse binary roles |
| [Correctness](correctness) and [independent decoder review](correctness/independent/SELECTED.md) | Both APIs, byte and statistics parity, malformed input, worker failure and limits |
| [Confirmation](validate), [reserved files](extra) and [small members](small) | 10,464 further timed calls and 116 preflights after selection |
| [Independent price audit](selected-audit/REVIEW.md) and [full tables](selected-audit/TABLES.md) | 22,964 timed calls and 266 preflights recomputed from six of the above comparisons |
| [Independent registration review](exact-review/REVIEW.md) and [scripts](exact-review/README.md) | Source, scoring, prior objections, budget, local dry receipt and rejection tests at 2e34f3b |

Audit counts overlap the measurements. The separate dry check, traces
and the earlier fb898e1 archive are excluded from the 34,232 timed calls.
Verify this record branch from its root with Bash and GNU coreutils.

```bash
set -euo pipefail
(cd fb898e1 && sha256sum -c SHA256SUMS)
for sums in *.sha256; do
  (cd "$(basename "$sums" .sha256)" && sha256sum -c "../$sums")
done
```

## Starting point

- [fb898e19659262cd5211a8b9c82a7a3371572540](https://github.com/lmmx/upigz/commit/fb898e19659262cd5211a8b9c82a7a3371572540) holds the initial false-end correction and report. Its archive includes raw prices, scripts and the explicitly invalid local dry check. The embedded head identifies the preceding dry-check commit. Verify the tarball against the adjacent SHA256SUMS and its contents against diagnostics/MANIFEST.sha256.

- Initial review and traces at fb898e1, including the independent decoder and methods checks, in [initial](initial). The instrumentation is in bench/fresh_climb at 55bec5e. Command from the source checkout with pinned toolchain, dependencies and inputs available:
  `taskset -c 0-3 python3 bench/fresh_climb/phases.py NEW_DIR fb898e1 18`.
  Each event is [label, job index, start ns, end ns, worker, size, detail]. Size is found jobs for finder/pass1 and output bytes for chunks. Detail is ring retained for p1job, command count for rjob, marker count for markers. The active counts refer to distinct workers that claimed work. Span is summed wall intervals divided by phase wall time, including scheduling delays. Marker census follows all phases. Do not use trace times for pricing.

## Matched exploratory rounds

The log and experiment code are in [bench/fresh_climb](https://github.com/lmmx/upigz/tree/research/m3a-fresh-followup/bench/fresh_climb). Each directory has inputs.json with git identities, layout hashes, affinity, compiler, flags, arms and order seed. D and J are separate builds with the identical arm set. Each arm runs once per half-pair in an individual process. The preflights include output SHA-256. Timed rows have an independent output hash and byte count, API, output release and peak RSS. The CPU field comes from process resource usage and is unreliable for short-lived workers. It is never used for selection or causal attribution.

Use (cd NAME && sha256sum -c ../NAME.sha256) to verify. To reproduce a summary from the source tree use python3 bench/fresh_climb/analyze.py /absolute/path/to/NAME at its harness commit on a copy. summary.json has pooled and layout-specific exploratory geometric ratios with two-sided 95% Student intervals across mirrored pairs. Stats are median, p95, maximum. Price reports candidate over each comparator and median RSS ratio. The sample sizes are for mechanism selection. These are not i9 evidence or qualifying intervals.

- [r1](r1) at [b0d56bc9701ba4ae1527586b299419a5b52c37e6](https://github.com/lmmx/upigz/commit/b0d56bc9701ba4ae1527586b299419a5b52c37e6) [checksums](r1.sha256).
- [r2](r2) at [a796166e96a1d35972fedf7ed8c5bf93c1fde2e2](https://github.com/lmmx/upigz/commit/a796166e96a1d35972fedf7ed8c5bf93c1fde2e2) [checksums](r2.sha256).
- [r3](r3) at [9512db03fc2601b0cb02e5a8f816dfc0c5684592](https://github.com/lmmx/upigz/commit/9512db03fc2601b0cb02e5a8f816dfc0c5684592) [checksums](r3.sha256).
- [r4](r4) at [86e2a9e202b78d4744d4ead30875c5548eb18deb](https://github.com/lmmx/upigz/commit/86e2a9e202b78d4744d4ead30875c5548eb18deb) [checksums](r4.sha256).
- [r5](r5) at [2c8042371486de5ab9d00c2e15d5689a67a0cc7d](https://github.com/lmmx/upigz/commit/2c8042371486de5ab9d00c2e15d5689a67a0cc7d) [checksums](r5.sha256).
- [r6](r6) at [d4c07dd01bb30a519fc29a7335cef94a02cb9931](https://github.com/lmmx/upigz/commit/d4c07dd01bb30a519fc29a7335cef94a02cb9931) [checksums](r6.sha256).
- [r7](r7) at [9a104a61a77763d6d7cae96f609b344c7ec7bed0](https://github.com/lmmx/upigz/commit/9a104a61a77763d6d7cae96f609b344c7ec7bed0) [checksums](r7.sha256).
- [r8](r8) at [de543727573689651e4162be9791fbaf0a142227](https://github.com/lmmx/upigz/commit/de543727573689651e4162be9791fbaf0a142227) [checksums](r8.sha256).
- [r9](r9) at [9c6d4ec3d649fdc18e0a014a4c3a8142f31b526f](https://github.com/lmmx/upigz/commit/9c6d4ec3d649fdc18e0a014a4c3a8142f31b526f) [checksums](r9.sha256).
- [r9b](r9b) at [b6ef9ff42fe2456abc32b31414916062788bc654](https://github.com/lmmx/upigz/commit/b6ef9ff42fe2456abc32b31414916062788bc654) [checksums](r9b.sha256).

- [pretest](pretest) First selection checks on 5769a8e, including the extra test-only lint. Twenty exploratory layouts checked. [Checksums](pretest.sha256).

- [correctness](correctness) Selected d7a5afc release, checked and reference decodes, including the [independent decoder review](correctness/independent/SELECTED.md). [Checksums](correctness.sha256).

## New confirmation and reserved files

- [validate](validate) at [d7a5afcce620a784a946c14179aed18adc0e7c2d](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d) [checksums](validate.sha256).
- [extra](extra) at [d7a5afcce620a784a946c14179aed18adc0e7c2d](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d) [checksums](extra.sha256).
- [small](small) at [d7a5afcce620a784a946c14179aed18adc0e7c2d](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d) [checksums](small.sha256).

- [selected-audit](selected-audit) Independent audit of the prices through 1dd0a12. See [limits and disposition](selected-audit/REVIEW.md) and [tables](selected-audit/TABLES.md). [Checksums](selected-audit.sha256).

- [held-dry](held-dry) Local dry check of [the held proposal](https://github.com/lmmx/upigz/commit/2e34f3b698b51b689b2b57a8cd5640e6f633b26a), INVALID (A/A). No physical attempt. [Checksums](held-dry.sha256).

- [exact-review](exact-review) Independent [method and receipt review](exact-review/REVIEW.md) of 2e34f3b. HELD. No release authority. [Checksums](exact-review.sha256).
