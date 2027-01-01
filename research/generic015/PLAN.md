# EPYC screen, 0.1.5

Compare throughput ratios within a round on registered wd-256 and Silesia.
Primary path is 4-worker stream, ordinary release layout, one member,
default chunks. Include 1-worker direct as an untouched control, CLI and
fresh vector, actual wheel CLI and automatic workers. Isolate feature effects
with BMI2 and AVX2 singly, together and v3 minus BMI2. Check 32-byte branch
alignment. Do not infer the i9 or other CPUs from these data.

Use randomized complete blocks, no trimming, geometric mean paired ratios
and 95% paired log t intervals. Exploratory, shared host. Target at least
10% on an affected ordinary generic path, consistent positive evidence
across layouts, no clear material (>3%) collateral regression or sustained
RSS increase (>5%), no byte/error, feature, MSRV or default changes.
Freeze predictions after diagnosis and before decoder edits. No release or
qualification actions. Stop on lack of a credible safe win.

## Forecast before the copy experiment

The first screen is noisy. The v3/g stream ratio is 1.002 on wd-256 and
1.061 on Silesia at four workers. A second 10-round feature screen sees
1.108 and 1.112 for AVX2 alone but the phase medians are closer. Generic
token/replay times are 210/64 and 286/83 ms on a single CPU. Neither the
v3 difference nor BMI2 alone looks consistently large. Repeat with balanced
position, including an identical generic API control. This matters because
one-worker fresh was especially slow in first position in the first run.

Test one change in an extracted copy only. For distance >= W, stop the
wide match copy every 32 elements instead of 64, retaining W=16 symbols
and W=32 bytes, overlap order and the same 288-element span. No edits to
direct, chunking, threading, validation, dependencies or target features.
On generic, a short token match currently needs eight 16-byte load/store
pairs and replay four. This would halve each. Length <=32 accounts for
17,184,141 of 17,971,223 Silesia matches and 7,685,742 of 9,672,603
wd-256 matches. About 92% have distance >=32 on each. These are marginal
counts, not a joint distribution. Extra length tests on longer matches
and misprediction may eat the saving, particularly on wd-256.

Expect generic Silesia token +6%, replay +12%, roughly +7% throughput
in four-worker stream and +5% CLI. Optimistic case +10% stream.
Expect wd-256 stream 0 to +3%, v3 within ±3%, direct and RSS unchanged.
Screen the exact alternative under ordinary and aligned layouts, check
v3 and defaults. Score against the original rule above. A noisy isolated
point or a microbenchmark alone cannot justify a handoff. Retain a failed
experiment as a patch and data only.

## Independent forecast for a downstream library fix

The Cargo consumer screen exposes an additional gap. A second factorial
comparison is in profiles.csv. The generic downstream default and the v3
downstream default both lower wide copy_within ranges to repeated calls.
For example dep-g-api loads memmove into rbx at 0x48a13 then calls it
at 0x48a1a, 0x48a55 and 0x48a90 during the first token group. The replay
path does likewise via r13 at 0x4396d and 0x4399c before the length test.
The one-codegen-unit control already removes those calls. This is a
different problem from ISA coverage.

Keep the original 64-element test cadence, independent of the short
experiment. Express fixed-size group moves as safe array loads and stores.
The source must be read before each store. Group order must be unchanged.
Predict disappearance of these indirect calls in both downstream bodies,
+20% wd-256 and +30% Silesia downstream generic stream at 2 and 4 workers,
+15% and +20% downstream fresh at four, and a similar direction on v3.
Predict ±3% for the packaged command and fat-LTO API and no direct or
memory change. This does not predict 10% from generic to v3 flags.

Screen the two layouts with 16 position-balanced pairs per downstream
cell, plus 12 on packaged controls. Use the same materiality and regression
guards. Seek a positive lower 95% bound and >=10% point gain on a public
generic downstream stream path, positive across both layouts. Check the
entire table for regressions, especially v3. No selection across patches
or mixing of data sets. This decides only an independent review handoff.

## Narrow the patch before handoff

The first fixed-array version (5d5747b) passes the library target but
the v3 Silesia CLI control gives 0.915 [0.838, 0.998]. Keep the result.
The generic, v3 and aligned generic commands have precisely four changed
.text bytes each, two equivalent unsigned comparisons in the distance
8..15 symbol path. On v3 the distance test changes <=7 to <8 and the
length test <9 to <=8. Noise is plausible but the original package
guard matters. Hold this version.

Make a distinct, narrower change to the 32-byte transfers only. Restore
the entire 8-element loop to release. It was not the common-case
mechanism. Predict byte-identical .text for generic and v3 CLI and their
matched API drivers on the pinned toolchain. Check this *before timing*
and stop this narrowing attempt if the v3 command still differs. Preserve
the original criteria. Expect downstream generic four-worker streaming
+20% on Wikidata, +30% on Silesia and similar gains on v3 and aligned,
+15% and +20% on downstream fresh. Expect package and RSS within ±3%.
Use separate 16-pair library, 12-pair packaged and 12-block registry
confirmation. Do not pool with the first patch or retest the first
patch to dismiss the flagged result.
