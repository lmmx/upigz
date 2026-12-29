# Cost and decision review for fresh contiguous output

**No workstation time is requested or authorized.** The live question
for the owner is whether one successor should move to separate atomic
qualification for contiguous fresh output. The integration candidate
would be the exact decoder at dcee5fd. Benchmarking reused output,
streaming, downstream hashing or indexing would answer other questions.
Any partial or invalid attempt yields no timing decision. Retain it.
A STOP or LOSS ends this proposal. A HOLD leaves it in research. Only
an ADVANCE for both clocks warrants considering a new qualification.
All routes need byte parity and per-member integrity regardless of score.

## Evidence for each condition

The following [plan](../data/decision/plan-v5.json) and
[planning costs](../data/decision/power-v5.json) belong to draft 5.
These figures use the historical W3 design prior at 269128ff. They
include projected children and warmups, excluding the contingency for
quiet waits, preparation and publication. The candidate telemetry comes
from the separate [local screen](../data/chosen/raw.jsonl). Controls
dispatch through [W3 and W5](../../w5_candidate/src/lib.rs#L438) and
the [unchanged original](../../fresh_output_pay_once/src/pay_once.rs).

| Panels | Projected minutes | Evidence and purpose |
|---|---:|---|
| p01/03/06/08 | 27.60 | Wikidata 256 and 64 at 10/20T versus W3 1 MiB. [Geometry](../src/pay_once.rs#L1252) sets 192/160 KiB. Observed 204/245 and 52/62 chunks. Includes worker start, real allocation, parallel CRC and release. |
| p02/04/07/09 | 27.60 | Same two sizes and counts against rebuilt PO. Changes to [commit](../src/pay_once.rs#L1090) and live histories lower work at matched cuts. PO's direct split varies on actual calls. Measure the whole policy separately. |
| p10/11 | 11.60 | W3 256 KiB on wd-64 changes worker granularity and live buffer cost. A full-size comparison cannot answer it. |
| p00/05 | 15.99 | At 4T both sizes have 512 KiB effective cuts, 76/19 chunks. Tests the same constructor outside the high-expansion cap. |
| p12–14 | 20.32 | Binary 4/10/20T uses 256 KiB cuts, 19/18/19 chunks. Pressure from many slots, little output per slot and varying false starts could offset fewer stores. Binary 20T has the highest prior variation. |
| p15/16 | 11.96 | Heldout-docs 4/10T, 30/54 chunks. The lower expansion changes token density. Conditional misses rise in the 10T process model. |
| p17 | 4.92 | Source 4T, 64 KiB cuts, five chunks. The finder gate trades early wait for avoiding a collapsed parallel route. |
| p18–20 | 22.30 | Five and fourteen chunks at 2T expose the serial front and the cost of a large initial slice. The W5 split controls differ from the additional W3 comparator on wd-64. |
| p21/22 | 12.71 | [Tiny leading member](../src/pay_once.rs#L2010) with another full member at 4/10T exercises prefix peeling, fresh history and re-entry into the same scheduler, 19/52 chunks. |
| p23–25 | 18.31 | [Separate member slices](../src/pay_once.rs#L507), ten ordinary or 128 BGZF members. Zero token slots. These compare the inherited direct multi-member path with W3 or W5 direct 1T. They cannot establish a gain from the symbolic ring. |

D and J probe branch layout, with independent copies as noise controls.
The source-location tests changed branch placement. Primary sizes test
both startup and sustained work. API and drop-inclusive clocks separate
return latency from the cost of freeing many pages. The local immediate
drop diagnostic answers a related question with no consumer in between.

## Why review the budget

The [policy](../../../docs/team/PERFORMANCE-POLICY.md) calls for decision,
mechanism and alternatives before spending more than 30 workstation
minutes. The VM cannot stand in for 10 physical cores or 20 logical
threads. Simulation reproduces work, but serializes thread interleavings.
CI lacks this within-round layout and identical-copy design. The previous
attempt was invalid. Its samples supply no timing information.

Static proofs and byte checks remain useful for every route. The
[cut and process evidence](../data/chosen/report.md) contradicts an
inference from instruction count to native speed. A primary-only
screen can stop a bad proposal, but cannot support advancement under
a rule that must assess transfer. A cheaper full-coverage alternative
deserves evaluation before trying to spend the entire projected cost.

## Draft 5 challenge

[Raw planning counts](../data/decision/risk.json) are reproducible with
`python3 -I qualification/risk.py`. These are artificial effects.
No samples or individual outcomes from an interrupted run enter this
program. Each design draws the same 8,000 normal experiments, each
with 24 independent batches. Each arm's log noise has 2% shared
variance within a batch and the remainder averages over its rounds.
Candidate-copy and candidate-control log differences share the candidate
and have correlation 0.5. The two metrics have correlation 0.95 in the
main scenario and 0.5 in a sensitivity scenario. Panels and layouts are
independent. Repeated files, slow drift, correlated layouts and different
noise can move these values. The two metrics model log contrasts, not
physical process clocks. Every cut point is checked against the existing
Student scorer. A/B counts only include passing A/A trials.

| Design | Minutes | A/A pass out of 8,000 | Both clocks advance if primaries improve 5% and transfers are flat, conditional on A/A |
|---|---:|---:|---:|
| Draft 5 | 173.30 | 7,488 | 3,047 / 7,488 |
| All transfer rounds halved | 123.96 | 5,141 | 2,161 / 5,141 |
| Primary comparisons only | 66.79 | 7,634 | 7,634 / 7,634, with no transfer coverage |

On the full grid, unchanged transfers trigger a nominal loss on at
least one metric in **4,441 / 7,488** passing trials. At metric
correlation 0.5 this is 5,246 / 7,309. Ten primary gains on both clocks
never occur under the complete null here, even though at least one
nominal primary gain occurs in 27.5% of passing trials. Testing every
transfer independently as a veto makes the draft poor at distinguishing
noise from a real regression. A stricter family threshold alone can
miss a material regression. The joint rule needs an upper bound too.

## Criteria for the next prospective check

Compare the existing rounds and two lower-cost variants at a fresh
seed. In the variants, halve only the transfer panels whose planned
per-arm log SD is at most 0.06 or at most 0.07. Keep the 24 balanced
units and all panels, warmups, both layouts, copy checks and primary
thresholds. Six rounds visit each position once. The reverse cycle
belongs to the adjacent unit. Test 8,000 trials per design at metric
correlations 0.5 and 0.95 with 2% shared variance. Check the full
16-transfer family over D and pooled ratios for two metrics.

* Use a one-sided 5% Bonferroni family for transfer loss. Keep every
  nominal loss visible. Require the upper end of each ordinary
  two-sided 95% D and pooled interval below 1.05 to allow advancement.
  An uncertain guard with gains and no formal loss means HOLD.
* Require at least 90% A/A passage. Among passing trials, allow at
  most 5% family loss flags when all transfers are neutral and require
  at least 80% joint advancement with 5% primary gains and neutral
  transfers. Report smaller gains and smaller regressions separately.
* Require at least 95% withholding of ADVANCE with one transfer
  5% slower on D alone or on both layouts of a single metric. Check
  every transfer. One true unacceptable transfer must suffice.
* Prefer the lowest projected cost meeting all three criteria on both
  correlation probes. Otherwise keep HOLD. These thresholds select a
  design for review. They supply no authority or outcome on the i9.
