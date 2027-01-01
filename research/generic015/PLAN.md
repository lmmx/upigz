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
