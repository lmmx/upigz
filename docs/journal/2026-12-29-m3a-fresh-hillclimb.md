# Fresh M3a, local scheduling experiments, 29 December 2026

**Research only.** Keep R6 as the research candidate and prepare a
[held fresh-only proposal](2026-12-29-m3a-fresh-qualification.md).
On the separate local confirmation, pooled API times against qualified
M3a fell 16.2% on docs 10T, 12.1% on docs 20T and 10.2% on binary 20T.
Including output release gave much the same result. The machine was
noisy. Only 19 of 48 copy intervals fit in 5%. This VM cannot decide
any workstation gate, and the i9 has reversed VM results before.

The [valid i9 readback](https://github.com/lmmx/upigz/blob/edeb065b813196abce296573a4f944edbf3b7e1b/docs/journal/2026-12-28-i9-m3a-repaired-result.md)
stands. The same-chunk fresh guard lost on docs by 9.85% and 8.06% at 10
and 20 threads. Binary at 20 threads was 3.81% slower, inside its 5% limit.
Both streaming chunk tests and the streaming guard passed. Keep 256 KiB
for streaming one member of at least 6 MiB compressed from 10 threads up,
otherwise 1 MiB. No change to fresh chunks or adoption. The earlier i9
experiment was never repeated.

## Evidence and method

- [Initial checkpoint](https://github.com/lmmx/upigz/commit/fb898e19659262cd5211a8b9c82a7a3371572540)
  and [its records](https://github.com/lmmx/upigz/tree/a52899882311e73ee567b5f6029559557ad566fd/fb898e1)
  precede this work. The [previous investigation](2026-12-28-m3a-fresh-followup.md)
  checked #34 and corrected false-end suspension. Do not pool results
  from the earlier EPYC VM, this Xeon Platinum 8573C VM or the i9.
- [Plan](../../bench/fresh_climb/PLAN.md),
  [all rounds and decisions](../../bench/fresh_climb/LOG.md),
  [reproduction](../../bench/fresh_climb/README.md) and
  [local records with checksums](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence).
  Each iteration has a remote code checkpoint and raw records, including
  abandoned ideas. The ten exploratory comparisons total 23,768
  timed calls and 474 exact preflights. All twenty executable hashes
  matched their records and every pair met the branch-alignment check,
  both for the registered symbols and including the extra local aliases.
  These are local development notes. There was no team channel post or
  release. They carry no weight as physical evidence.
- Four vCPUs in the affinity mask, four-CPU quota. Same process image for
  all comparison arms in a layout, fresh process per call, padded input,
  equal caller arguments apart from the four-character arm and the
  registered cell, x86-64-v3, one codegen unit, fat LTO. Pin the compressed
  and decompressed files, verify against gzip, check SHA-256 and path on
  every preflight and whole-output hash and length on every sample.
  Shuffle mirrored orders and rotate the arms. Keep every row. No prespin.
- The corrected checkpoint and the qualified R192K decoder are separate
  controls. Only the second can answer the proposed repair-cost question.
  The local same-binary explorations also include earlier repaired decoders.
  Confirmation uses only the unmodified physical child at the selected
  commit, with the candidate, its copy and the qualified decoder.

## Why the changes address different costs

**Docs.** The corrected stop hint prevents premature suspension at an
implausible finish. Three guesses are still false. Serial chaining did
9.69 and 10.19 ms of work at 10T and 20T in the initial traces. R1
moved up to one recovery per straddled start into the worker's existing
decoder. The next boundary must be another actual guess. No speculative
continuation may target the sentinel. Even one call can run through a
large block. Error and recovery accounting follows only the accepted
chain, including when the continuation itself reaches BFINAL. The
first R1 trace moved the three recoveries to the workers at indices
1, 5 and 13. It also lengthened the slowest job. With the faster
search and overlap already enabled, R9 removed just this continuation.
API time rose by 14.6% on docs at 10T and 9.7% at 20T. The direction
held in both layouts and after release. Binary 20T was inconclusive
at 1.009 [0.976, 1.043].

**Binary.** No false-start recovery, and only 0.004 ms on the chain in
the initial 20T traces. The old search wave used a median four workers
for its 18 lookups before any of 19 token jobs could start. The 6.22 ms
search, 19.31 ms first pass and 8.90 ms replay made search and handoff
worth separating. Asking the caller to work and suppressing extra
launches (R2), overlapping the history with ordered replay (R4), sorting
replays (R5) and worker-side window preparation (R8) gave no consistent
advantage. In particular, a byte-only window is common here, but the
entire handoff was just 0.39 ms. No binary-specific condition was added.

**Shared cost.** R3 lets token jobs run as soon as their endpoints
exist. Workers atomically claim a search index and permission to decode.
Each search is initialized once, with no lock held across another search.
A worker asks for the right endpoint first and may fill either endpoint.
Missing guesses do not strand their successors. Search continues even
when the logical EOF or next-header hint suspends the pass. Ordered
compaction leaves a dense prefix of issued starts. Chaining can retry
the missing suffix once with stopping disabled. The original exact
allocation and separate parallel replay, valid-history check, ordered
CRC, ISIZE, horizon and stored fallback remain in force.

R6 screens all eight offsets of a byte for a potential non-final dynamic
header and sums precode weights by triples. Completeness means 128 units
of 1/128. The full header check is unchanged. Candidate positions remain
in increasing order. The [screen](../../research/m3a_repaired/src/screen.rs)
tests cover every 20-bit initial pattern, every triple, lengths through
19, padding, mixed and malformed blocks. The independent check on
actual search intervals got the same answer as the reference on all 86.
Streaming still uses the original lookup table and completes the search
before decoding. The shared traversal and finder interface changed.
No code from the separate pay-once study or its incomplete measurements
enters this decision.

**Interaction.** R7 compared all four combinations of separate or
overlapping waves and original or faster screening, on top of R1.
With overlap, screening yielded API ratios of 0.921, 0.909 and 0.914
on docs 10T, docs 20T and binary 20T. With screening, overlap gave
0.944, 0.954 and 0.947 respectively. Both directions replicated in D
and J. Copy interval width remained a concern. See the
[paired contrasts](https://github.com/lmmx/upigz/blob/3146dbd1303435310f9537242ce00faf8b7584eb/r7/interaction.json).
This separates mechanisms on the VM. The original i9 slowdown's cause
on binary is still unproven. Process CPU accounting for short-lived
workers cannot settle it.

**Mechanism check.** In ten separate D traces per file and thread
count, R6 showed intersecting search and token spans across workers
on 69/70 calls, including all three target cells. For R9 the count
was 70/70. With early recovery, docs serial chaining took about 0.007
and 0.008 ms, compared with 10.70 and 10.79 ms without it. Median
longest jobs also grew, to 35.18 and 51.81 ms from 27.63 and 38.16.
These are observed wall spans including descheduling, contention
and logging. They do not estimate time saved. The
[trace records and matched R9 prices](https://github.com/lmmx/upigz/tree/656008cedfa656ceff8c6fc64f6d21978caeb087/r9)
are archived together.

**Binary replication.** The four-thread diagnostic favored R9 at
0.967 [0.937, 0.998] relative to R6, despite zero actual recoveries.
R9b reversed their roles in a new build. R6 over R9 was 1.004
[0.971, 1.039] at 4T, 0.989 [0.959, 1.020] at 10T, and 1.003
[0.977, 1.030] at 20T. The apparent advantage did not replicate.
Against qualified on binary 20T the R6 API ratio was 0.899
[0.875, 0.923], with D at 0.914 and J at 0.884. Against fb898e1
it was 0.876. Only 2/12 individual copy intervals fit wholly in 5%.
Keep R6 for confirmation, without a binary or thread-count exception.

## Checks before confirmation

The selected source is [`d7a5afc`](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d),
crate tree `6eb2fae867d988a789d8b24e1c513c0de40215a6`. Between the
priced R6 and this tree, changes are confined to tests and the README.
The [first selection check](https://github.com/lmmx/upigz/tree/33cfd7a1b860cc991d55ca42681fc8571badb801/pretest)
passed both suites and found a new Clippy warning in a stored-block
test. The final test-only change uses the fixed-size array iterator.
The original #34 machinery digest, qualified control, stream module,
tables and token decoder still match.

[Both release suites and the byte checks](https://github.com/lmmx/upigz/tree/d7e34949657ca91a57b344d25cb3b638dd6ffec7/correctness)
passed on the selected revision. Ten unit tests and 15 integration
tests per suite. The plain release generator checked 318 valid and 667
invalid inputs, with 15 cases skipped by its plain-header filter. With
overflow checks and debug assertions, 170 valid and 324 invalid,
6 skipped. The original project smoke test checked 99 block starts.
All-target Clippy has the same 22 warnings as the corrected baseline.
A warning-free build is still outstanding.

Both decoders, both APIs, nine input files and three thread counts gave
108 exact whole outputs against gzip. Every candidate statistic matched
fb898e1 on the same path. Reuse of stream scratch followed 20, 4, 10
threads per input. The concatenation produced 1,027 members, stretches
and chunks with no recoveries on both APIs. No streaming timing was
collected.

The [independent decoder review](https://github.com/lmmx/upigz/blob/research/m3a-fresh-local-evidence/correctness/independent/SELECTED.md)
found no blocker for research correctness. The reviewer checked
both APIs per request against a separate zlib oracle. Both revisions
passed the same 1,752 multicore requests with identical summaries.
The review also covered 3,688 requests at the first selection including
a genuine denial of worker creation, plus 2,224 on isolated copies
simulating one- and three-worker limits. Fresh can work locally with
no worker. A multi-start stream can instead return an explicit
no-worker error. Such cases do not establish malformed-input rejection.
Focused probes reached errors in a worker extension, a later chain
continuation, discarded starts, cross-boundary history and stream
scratch reuse after writer faults.

This is bounded testing. The new schedule uses storage per interval
and one box per issued result. Adjacent workers can wait for the same
search. A predicted member can run longer than the initial horizon.
Inherited limits include extremely long literal runs and overflow of a
non-default caller-supplied `stored_after` above `u64::MAX / 8` on
64-bit hosts. Default uses 64 KiB. No qualification covers arbitrary
repair configurations or every possible schedule.

## Confirmation

All ratios divide candidate time by the indicated control. For each
metric the point and interval pool mirrored pairs across both layouts
in log space. D is ordinary and J is branch-aligned. Release includes
the timed drop after hashing. Copy compares candidate to its identical
copy. The in-band count is how many of the four copy intervals per cell
(both metrics, each layout) fit wholly within [0.95, 1.05]. The last
two columns divide the API 95th percentiles and medians of process peak
RSS, respectively. Summary files include absolute values and maxima.

These local intervals describe new data on a shared, oversubscribed Xeon.
They do not use the physical batch estimator. No workstation validity
or verdict follows, including when a point or bound is favorable. The
D and J rows need to agree in direction to support a strong target claim.

### Selected decoder over qualified M3a

[Raw confirmation and checks](https://github.com/lmmx/upigz/tree/5e87df174cb48306b142c20db28bfa313299bfc9/validate).
Seed 2991, 60 mirrored pairs per layout. All 72 preflights and
8,640 new timed process outputs checked. Each layout had 5,467
branches in the two registered crates, of which 676 in D and 9 in
J ended on or crossed the boundary.

| cell | API [95%] | D / J | with release [95%] | D / J | copy API | copy in band | p95 | RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| wd-256 4T | 0.977 [0.951, 1.004] | 0.971 / 0.983 | 0.977 [0.952, 1.002] | 0.970 / 0.983 | 0.981 | 2/4 | 0.97 | 0.999 |
| wd-256 10T | 0.986 [0.964, 1.009] | 0.971 / 1.001 | 0.987 [0.965, 1.009] | 0.971 / 1.003 | 0.983 | 2/4 | 0.91 | 0.999 |
| wd-256 20T | 0.986 [0.964, 1.009] | 0.983 / 0.989 | 0.989 [0.968, 1.010] | 0.986 / 0.992 | 1.001 | 4/4 | 1.05 | 1.000 |
| wd-64 4T | 0.973 [0.948, 0.999] | 0.977 / 0.969 | 0.974 [0.949, 1.000] | 0.976 / 0.972 | 0.999 | 4/4 | 1.00 | 0.973 |
| wd-64 10T | 0.983 [0.958, 1.009] | 0.990 / 0.976 | 0.989 [0.966, 1.013] | 0.993 / 0.984 | 1.006 | 3/4 | 1.01 | 0.971 |
| wd-64 20T | 0.964 [0.941, 0.987] | 0.955 / 0.973 | 0.965 [0.943, 0.988] | 0.958 / 0.972 | 0.996 | 2/4 | 0.92 | 0.974 |
| binary 10T | 0.918 [0.886, 0.952] | 0.927 / 0.910 | 0.921 [0.889, 0.954] | 0.929 / 0.913 | 1.023 | 0/4 | 0.95 | 0.965 |
| binary 20T | 0.898 [0.872, 0.925] | 0.878 / 0.919 | 0.901 [0.875, 0.928] | 0.881 / 0.922 | 1.006 | 2/4 | 0.87 | 0.973 |
| heldout-docs 10T | 0.838 [0.812, 0.864] | 0.862 / 0.814 | 0.840 [0.815, 0.867] | 0.864 / 0.817 | 0.985 | 0/4 | 0.82 | 0.965 |
| heldout-docs 20T | 0.879 [0.855, 0.904] | 0.862 / 0.897 | 0.882 [0.858, 0.907] | 0.865 / 0.900 | 1.015 | 0/4 | 0.92 | 0.969 |
| source 10T | 0.632 [0.606, 0.659] | 0.643 / 0.620 | 0.637 [0.611, 0.664] | 0.650 / 0.624 | 0.947 | 0/4 | 0.63 | 1.002 |
| source 20T | 0.614 [0.589, 0.640] | 0.610 / 0.618 | 0.617 [0.593, 0.643] | 0.616 / 0.619 | 0.998 | 0/4 | 0.64 | 1.006 |

The largest local pooled upper bound on Wikidata was 1.013 including
release. The worst secondary point in D or pooled results was 0.929.
No cell triggered the predetermined diagnostic with the extra corrected
decoder. No such process ran. For docs 10T and 20T and binary 20T,
median API times were 54.5 / 64.1, 58.0 / 67.1 and 32.0 / 35.8 ms for
candidate / qualified. All three p95 estimates moved in the same
direction. Median peak RSS ratios stayed below 1.007 in all cells.

There is substantial uncertainty even where aggregate estimates look
favorable. The wd-256 10T J points were just above one with upper
bounds 1.034 on both metrics. As a sensitivity check the reviewer
also compared the identical copy to control on this cell and found
pooled upper bounds of 1.032 and 1.031. That comparison does not
replace the scheduled one or change the local follow-up rule.
The wd-256 20T API p95 rose 5%, the wd-64 10T p95 including release
rose 6.5% and the binary 10T API maximum was 135 ms vs 75 ms.

Seven of 24 pooled copy intervals extended outside the 5% band.
Individual API copy points ranged from 0.940 to 1.043. In
particular source 10T looks different from itself even pooled,
0.947 [0.902, 0.995]. A single
layout-specific copy miss would invalidate a physical attempt under
the original A/A rule. These checks suggest
a local change large enough to justify a new question while leaving
small differences and precise effect sizes uncertain.

### Reserved files

These inputs were set aside before selection. The first table compares
the selected version to qualified. ELF uses level 9, logs use level 1,
and stored exercises the stored-block finder. Seed 2992, 24 pairs per
layout, 32 preflights and 1,536 timed calls. Counts matched on the
repaired arms. Stored had five recoveries and 11 kept chunks. There
were none on ELF and logs.

| cell | API [95%] | D / J | with release [95%] | D / J | copy API | copy in band | p95 | RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| heldout-elf-l9 20T | 0.915 [0.876, 0.956] | 0.895 / 0.936 | 0.918 [0.878, 0.960] | 0.896 / 0.941 | 1.019 | 0/4 | 0.93 | 0.991 |
| heldout-logs-l1 10T | 0.891 [0.855, 0.929] | 0.875 / 0.907 | 0.889 [0.854, 0.926] | 0.873 / 0.905 | 0.991 | 0/4 | 0.90 | 1.000 |
| heldout-logs-l1 20T | 0.959 [0.912, 1.009] | 0.957 / 0.962 | 0.962 [0.916, 1.010] | 0.960 / 0.964 | 1.051 | 0/4 | 1.05 | 0.994 |
| heldout-stored 20T | 0.183 [0.168, 0.200] | 0.186 / 0.180 | 0.183 [0.168, 0.200] | 0.186 / 0.180 | 1.029 | 0/4 | 0.23 | 0.934 |

Against the already corrected fb898e1, the pooled API ratios in the
same order were 0.897, 0.927, 0.949 and 0.515. The large stored
gap to qualified includes the earlier fallback repair. Do not give the
new scheduling change all the credit. No layout-specific copy interval
on these files fits wholly in the band. The logs 20T pooled copy even
reads 1.051 [1.006, 1.097]. Its candidate/qualified interval includes
one and its p95 point is adverse. The exact effect there is unclear.

For the 1,027-member case compare only to fb898e1. The old qualified
decoder searches a quadratic amount on this construction. Seed 2993,
12 pairs per layout, 12 exact preflights and 288 fresh processes.

| cell | API [95%] | D / J | with release [95%] | D / J | copy API | copy in band | p95 | RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| small 4T | 1.035 [0.952, 1.124] | 1.023 / 1.046 | 1.035 [0.953, 1.124] | 1.023 / 1.047 | 1.031 | 0/4 | 1.07 | 1.000 |
| small 20T | 1.010 [0.971, 1.051] | 1.025 / 0.996 | 1.010 [0.971, 1.051] | 1.027 / 0.994 | 0.986 | 0/4 | 0.97 | 1.000 |

The measured 4T and 20T API points are adverse by 3.5% and 1.0%.
Both intervals span one. At 4T the copy point itself moves 3.1%.
This retains the one-stretch-per-member behavior and gives no precise
bound on a small timing change. All [reserved input records](https://github.com/lmmx/upigz/tree/1dd0a125639c184459ca615798906c190205ffcb)
remain separate from selection and from the physical grid.

## Independent audit and decision

The [independent price audit](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence/selected-audit)
examined the frozen records through `1dd0a12`. Its separate calculation
reproduced the R7 interaction, R9 and R9b contrasts, full confirmation
and both reserved sets from 22,964 raw rows. It checked all 266
preflights in those six comparisons, schedules, identities, digests
and intervals, and found the same empty follow-up set at full precision.

Local confirmation supports evaluating the combined fresh decoder.
The physical question is whether it meets the original same-chunk
repair guard. There is no permission to repeat #34, extend the scope
to streaming or reuse the one-off repair margin without new approval.
The [held proposal](2026-12-29-m3a-fresh-qualification.md) retains the
full fresh guard, both metrics and all validity tests. Review of the
proposal and a dry machinery check cannot release it. No queue entry,
signal, workstation measurement, production choice or merge follows.
