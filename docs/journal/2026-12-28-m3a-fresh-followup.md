# A false finish during fresh decoding • 28 December 2026

**Keep the scheduling correction in research. Hold qualification.** It eliminates a
specific second wave and keeps the small-member bound. This VM still has a substantial
gap to the qualified decoder. The separate binary/20T cost has no demonstrated fix.

## Evidence boundary

I checked the [readback and proposed patch](https://github.com/lmmx/upigz/tree/edeb065b813196abce296573a4f944edbf3b7e1b/docs/journal/2026-12-28-i9-m3a-repaired-result)
against #34 at d669270d4873a3ba7db249c6c55794c9358200c3. I verified the archived
`i9-m3a/20261228T083714Z.tar.gz` at ffc25ed83aec3ddd7ed8aa650c88646e71bf08d8
(SHA-256 `73099cb45e3d38d540443b452b9f6579f5b419cab36f1afbc7ef5e2200801a0c`),
all run checksums and the embedded commit pins. The readback's independent recheck
on 21,888 samples reproduced cells.csv byte for byte, largest discrepancy from the
report 8.9e-16. All 88 A/A intervals fit. No new qualification data were collected.

The VALID result stands. Both streaming chunk decisions and the streaming guard
passed. When adopted, streaming uses **256 KiB at 10 or more threads for a single
member of at least 6 MiB compressed**, otherwise 1 MiB. Fresh chunks stay unchanged.
The fresh LOSS stands, including docs API ratios 1.0985 and 1.0806 at 10T and 20T.
No streaming code, production path, frozen machinery, queue or historical result changed.

## Patch review and correction

A speculative start can run a well-formed final block inside another block's data.
At #34, that is enough to stop issuing work. Chaining then discards the false start,
and the first needed empty slot forces a second pass over the remaining starts.
This is a scheduling defect. It cannot make a speculative trailer authoritative.

The proposed patch gets the policy right but looks for three bytes in the padded slice
even when only one or two logical bytes remain. Zero padding masks this. Its cast
and addition also assume the position fits. A matching prefix proves neither header
validity nor a correct trailer. The [change](../../research/m3a_repaired/src/fresh.rs)
uses a checked byte offset and bounded slices of the logical input. A finished token
stream is already aligned by `tokens.rs` before its bit position is saved. After
space for eight trailer bytes there must be EOF or the three-byte gzip prefix.
Checking more, including variable-length header fields, would add speculative work.

Both issuance loops use the same hint only with the horizon enabled on the first
wave. Workers claim indices in order, publish results into separate slots and join
before chaining. A false positive can still stop issuance. Chaining retries missing
work with stopping disabled. A false negative can schedule extra speculative work
within the existing stretch. Only the exact chain determines which errors count.
Every valid member ends at EOF or the next header, so its true stop is preserved.
The existing header parser, strict code checks, replay, CRC, ISIZE, horizon growth,
stored fallback, padding requirements and error handling are unchanged.

## Verification

- 18 release tests passed, including a logical-length boundary test, and an embedded
  final block with and without a convincing next prefix. The serial test observes
  the issued slots directly. Both serial and threaded chaining recover the exact
  output in both cases. The existing parity suite covers cuts, damaged trailers,
  incomplete codes, many members, nested streams, false starts and sink failures.
- Extended `random_input`, seed 7, 1,000 generated cases. The miniz oracle checked
  330 valid and 654 refused, with 16 skipped by its header filter. Root `spectest 50`
  checked 99 block starts without a counterexample. This last check exercises
  the project's original decoders.
- Crate formatting passed. Strict Clippy fails on pre-existing warnings. Sorted
  diagnostic codes and messages from ordinary all-target Clippy match #34.
- Exact local preflights compared each arm byte for byte with gzip -dc after
  checking the five pinned compressed and raw hashes. Timed outputs were CRC-checked
  again outside the call. Both layouts passed, including 1,027 concatenated members.

## What changed on the matched inputs

The single-thread census found the same starts as qualified M3a on every ordinary
input. Docs kept 14 of 17 chunks. Of the three false starts, indices 2 and 6
finished at bytes 2,172,079 and 6,921,442. Neither passed the hint. Index 16
finished at 16,814,477, eight bytes before EOF. In separate instrumented calls
the number of docs decodes needing a second wave was

| threads | #34 | corrected |
|---:|---:|---:|
| 1 | 1/1 | 0/1 |
| 4 | 20/20 | 0/20 |
| 10 | 20/20 | 0/20 |
| 20 | 15/20 | 0/20 |

The corrected decoder issued all 17 each time. Binary issued 19/19 and retried
zero times on either decoder. The other ordinary inputs finished only at their
last chunk. The 10,780,945-byte many-member control, built from wd-64, had
1,027 stretches, found and kept exactly 1,027 chunks and returned 67,098,931 bytes
on both versions. It uses gzip members, without BGZF extra fields. Qualified M3a's
known quadratic path was excluded from this control.

## Local price

AMD EPYC 9V74 VM, four-CPU quota, affinity 0–3. Ten and twenty threads oversubscribe
this VM. Rust 1.99.1, locked release, fat LTO, one codegen unit, x86-64-v3 and the
same ordinary and branch-aligned layouts as #34. Within each layout one binary
contains qualified M3a, #34's original fresh module and the correction, with shared
unchanged dependencies. Each sample is a separate process. The clock surrounds
the padded API including allocation. Drop is timed separately after hashing.
For each cell, rotate seeded orders and reverse each round. Take the geometric mean
of the two within-round ratios, then the median over mirrored pairs in both layouts.
Q1–Q3 describes dispersion of those pairs, **not a confidence interval**.
The two layouts contribute equally. There were 1,744 timed calls per layout.

| corpus | T | pairs | corrected ms | API / #34 | Q1–Q3 | API / qualified | with drop / qualified |
|---|---:|---:|---:|---:|---|---:|---:|
| wd-256 | 4 | 24 | 113.278 | 1.0022 | 0.9716–1.0668 | 0.9987 | 1.0022 |
| wd-256 | 10 | 24 | 119.436 | 1.0052 | 0.9483–1.0183 | 0.9776 | 0.9805 |
| wd-256 | 20 | 24 | 124.644 | 1.0208 | 0.9732–1.0781 | 0.9744 | 0.9768 |
| wd-64 | 4 | 24 | 31.995 | 1.0022 | 0.9664–1.0172 | 0.9960 | 0.9970 |
| wd-64 | 10 | 24 | 33.034 | 0.9876 | 0.9513–1.0147 | 0.9882 | 0.9916 |
| wd-64 | 20 | 24 | 34.092 | 0.9994 | 0.9679–1.0632 | 1.0125 | 1.0149 |
| source | 10 | 42 | 5.478 | 0.9877 | 0.9326–1.0406 | 1.0079 | 1.0089 |
| source | 20 | 42 | 5.571 | 1.0463 | 0.9832–1.0905 | 1.0214 | 1.0230 |
| binary | 10 | 42 | 16.292 | 1.0064 | 0.9072–1.0636 | 1.0196 | 1.0150 |
| binary | 20 | 42 | 17.312 | 1.0242 | 0.9549–1.0734 | 1.0526 | 1.0446 |
| heldout-docs | 4 | 48 | 33.609 | 0.9749 | 0.9419–1.0302 | 1.0306 | 1.0308 |
| heldout-docs | 10 | 48 | 34.386 | 0.9691 | 0.9275–1.0143 | 1.0686 | 1.0665 |
| heldout-docs | 20 | 48 | 36.371 | 1.0001 | 0.9475–1.0428 | 1.0847 | 1.0839 |
| small | 4 | 20 | 116.534 | 1.0022 | 0.9751–1.0525 | — | — |

Docs API improved at 4T and 10T, with almost no change at 20T. Docs CPU time
rose 7.7%, 9.5% and 6.0% over #34. Median paired peak RSS ratios were 1.011,
1.033 and 1.028. The timing does **not** reproduce the patch note's near-parity
with M3a. The remaining gap, binary/20T and the source/20T spread argue against
assuming readiness. All Wikidata API medians against #34 were within 2.1%.
An initial ordinary-layout exploration (1,014 calls, fewer pairs, random orders
and reversals) is separate. Docs / #34 there was 0.977, 0.993 and 0.987. Its
wd-256/4T ratio of 1.186 on three pairs motivated more balanced replication.
Its inherited parent peak RSS was unusable. Both main layouts read process VmHWM.

## Binary/20T separately

The archived binary (4,914,340 compressed bytes, 256 KiB chunks) cost 1.0381
[1.0295, 1.0467] in API time and 1.0355 including release, within #34's 5%
secondary allowance. At 10T the API ratio was 1.0052. At 20T every one of
16 batches in each layout was slower. D/J geometric CPU ratios were 0.9983/0.9871
against wall ratios 1.0375/1.0387. Median per-call CPU ms divided by elapsed ms
fell from 7.52/7.61 to 7.13/7.16. Median involuntary switches were one on both
sides, and median minor faults fell slightly. The independent same copies also
had higher median API time than control. Release, a single batch or a single
layout cannot account for this pattern.

There is just one finish at 4,914,332. Finder, pass 1 and replay are capped at
18, 19 and 19 workers even at 20T. Both versions have these ceilings. The extra
horizon scan, worker startup, serial handoff and replay coordination are possible
costs. CPU divided by elapsed time measures overlap and cannot identify which
stage is responsible. Locally #34 / qualified was 1.0361, and #34 with all three
switches off / qualified was 1.0439. Against all off, strict codes alone, horizon
alone and stored fallback alone gave 0.9890, 1.0105 and 1.0009. All three interquartile
ranges include one. All off retains the structural rewrite and refill fix. It is
a diagnostic control only. The hint / #34 ratio of 1.0242 [Q1 0.9549, Q3 1.0734]
does not show a cure. No binary-specific change is justified. If the cost blocks
adoption, isolate phase and worker completion times before trying another edit.

## Reproduction and disposition

Use [the local tools](../../bench/fresh_followup/) from the repository root.
Populate the pinned inputs with `bench/qual_corpus.py fetch` and
`research/w5_candidate/scripts/w5_corpus.py fetch` for heldout-docs.
Use new directories outside the crate for each comparison.

```bash
B=bench/fresh_followup
C=target/i9-qual/corpus
export RUSTFLAGS="-C target-cpu=x86-64-v3"
taskset -c 0-3 python3 -I "$B/local.py" target/local-D "$C"
RUSTFLAGS="$RUSTFLAGS -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp" \
  taskset -c 0-3 python3 -I "$B/local.py" target/local-J "$C"
python3 -I "$B/summary.py" target/local-{D,J}/samples.csv
taskset -c 0-3 python3 -I "$B/trace.py" target/local-D "$C"
python3 -I "$B/receipt.py" /path/to/verified/20261228T083714Z/run
```

The [draft](2026-12-28-m3a-fresh-registration.md) keeps the entire same-chunk
fresh guard. The deterministic scheduling change makes a target-machine decision
meaningful, but local timing gives no assurance of passing. Keep the proposal
on hold. No release, dispatch, production change or reuse of #34's permission.

### Registration checks at d10fc9235902a4418a18367783e3d3eddbf54923

The 58 physical, 29 W5, 17 M3a and 3 new design tests passed. Synthetic grids
checked the fresh-only scope, a missing sample, primary and secondary losses,
a loss on release alone, and invalidation on an inconsistent copy. The new
entry point refuses a full run. An independent calculation against the archived
plan checked all twelve cells, the five pins, arms, chunks, 83 batches and
11,952 processes.

`bash bench/fresh_followup/dry.sh` exercised only binary/20T and docs/10T
in a new local directory. Both layouts passed the branch check and all 12
preflight SHA-256 checks. All four batches and 288 timed child processes
completed. The dry score was **INVALID (A/A)**. All eight A/A intervals missed,
classified PRECISION for binary and CLOCK for docs. This VM had no readable
CPU clock. CLOCK here is the scorer's CPU-time classification. The dry score
reproduced byte for byte, its manifest verified, and a separate calculation
of the 20 A/A and A/B intervals matched within 1e-8. No attempt was spent.
This checks the machinery only. The independent C6 reviewer decision remains
outstanding. Neither the dry result nor these checks authorize release.
