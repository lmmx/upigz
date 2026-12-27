# Earlier i9 W3 qualification

The [historical protocol](VALIDATION.md#earlier-w3-qualification) names
two studies in the archive at
`832366c2:i9-qual-overnight/20261227T013206Z.tar.gz`. Keep them
separate from the W3 primary sample and the W6 registration. The
measurements use a single layout. There is no W5 or W6 timing in
either study. Neither study has any role in pricing.

## Inputs and verification

* The main study has 288 harness starts. The reader checked 397,440
  raw rows including round zero and the unmatched master. All 17,280
  published means agree with the remaining rounds within 0.00000051 ms.
  The largest difference was about 0.0000004445 ms. For each key, the
  scored wall is the median of 36 epoch means. Resample the six complete
  Latin squares, preserving all the arms and all six epochs of a square.
* The second study has four diagnostic passes. Each uses the default
  and quarter-sized chunk at 10 and 20 threads on each track. All
  47,232 rows from 32 starts passed the same validity and count checks.
  Keep 40 timed rounds per start and resample four entire passes.
  [Placement](PLACEMENT_RESULTS.md) examines the eight remaining starts
  as separate controls. They never enter the accuracy counts.
* All intervals below use the [registered method](VALIDATION.md).
  Timing intervals for pairs use 4,096 resamples of the matched clusters.
  Median wall intervals use whole corpora. Only four corpora and at most
  six independent time clusters contribute. This limits interpretation.

The compact [wall observations](../evidence/v5/readback/earlier_walls.tsv)
give the number of timing units (36 epoch means or 160 individual
rounds) and clusters. Minor faults, system CPU, anonymous huge-page
KiB and release times are medians of the raw timed rounds, never of epoch
means. The reported huge-page amount is for the process. On inclusive
rows, the system counters can also cover bookkeeping between the two
timed regions. Compare the API rows when studying faults.

The [contrasts](../evidence/v5/readback/earlier_pairs.tsv) use time B
divided by time A. The [A/A ratios](../evidence/v5/readback/earlier_aa.tsv)
use each of the two M3a replicas divided by its ordinary M3a sample.
Both keep the study column when matching keys.

## Results

| Study | Walls | Median absolute wall error, 95% corpus interval | p90 | Throughput MAPE | Walls in band |
|---|---:|---:|---:|---:|---:|
| 36 epochs | 240 | 20.47% [15.87, 23.61] | 32.82% | 26.46% | 102 |
| Chunk diagnostics | 144 | 22.24% [19.94, 24.17] | 34.37% | 29.06% | 51 |

The median signed biases are −20.47% and −22.24%. Neither study meets
the strict 15% target. There are no missing pairs in either design.

| A against B | Rows | Forced correct | Correct / called | Abstain | Median absolute ratio error |
|---|---:|---:|---:|---:|---:|
| M3a against M0 | 80 | 77 | 73/73 | 7 | 19.00% |
| M3a against M1 | 80 | 74 | 27/27 | 53 | 4.96% |
| M3a quarter against default | 24 | 24 | 16/16 | 8 | 4.77% |
| M0 quarter against default | 24 | 22 | 22/24 | 0 | 5.25% |
| M1 quarter against default | 24 | 22 | 16/16 | 8 | 6.88% |

Across the 36 epochs 99 of 100 calls had resolved timing intervals.
Of 53 measured-close pairs v5 called 20 correctly, 19 resolved.
Seventeen of these 20 calls were against M0. Despite the correct signs,
only three of the 19 close M3a/M0 measurements fell within their
forecast bands. On the chunk study all 56 calls resolved and 54 were
correct. V5 abstained on all eight measured-close rows. Neither study
made a call on a forecast-close pair.

For A/A copies 1 and 2 the median absolute deviations from parity were
0.097% and 0.104% across 80 keys each. For the 48 chunk keys they were
0.226% and 0.207%. No deviation exceeded 8.5%. The measurement interval
still excluded one for 7 and 4 main keys and 13 and 9 chunk keys. There
is no multiplicity correction. Small shifts can look well determined
with repeated rounds.

## One wrong configuration counted twice

Both incorrect chunk calls are M0 on `wd-64` at 20 threads. The
inclusive result includes the very same decode as the API result.
The 256 KiB to 1 MiB comparison predicted ratios 0.812 and 0.820.
Observed ratios were 1.179 [1.174, 1.185] and 1.184 [1.172, 1.195].
Every pass favors the smaller chunk.

| Threads | KiB | Chunks | Modeled API ms | Measured API ms | Modeled faults | Minor faults | System CPU ms |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 10 | 1,024 | 10 | 27.68 | 35.68 | 63,256 | 24,831 | 27.82 |
| 20 | 1,024 | 10 | 27.68 | 35.44 | 63,256 | 24,831 | 27.61 |
| 10 | 256 | 39 | 32.88 | 43.09 | 100,349 | 65,977 | 112.27 |
| 20 | 256 | 39 | 34.09 | 30.05 | 100,349 | 16,394 | 26.09 |

Only 16,382 base pages cover this output. V5 charges another 83,967
at 256 KiB for auxiliary storage. At 20 threads, observed minor faults
barely exceed the nominal output page count. Each of the four pass
medians was 16,394. The number of faults is process-wide and does not
identify the mapping. A call can allocate a new vector and reuse
resident heap pages. The discrepancy is consistent with reuse or a
different allocator path. The counters cannot establish which occurred.

The [qualification loop](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/integration_candidate/src/bin/upigz_qual/main.rs#L813-L888)
allocates output for each arm in a process that survives many decodes.
[M0](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/integration_candidate/src/m0_e2e.rs#L230-L264)
also grows word vectors on worker threads. The primary
archive starts a new process for each fresh sample. On the same
1 MiB, 20-thread setting the primary default layout records 84,449
faults and 44.60 ms. That reverses the fault error relative to the
63,256 forecast. Across the 64 primary 4 KiB call positions, the median
ratio of observed to modeled faults is 1.03. Using the corresponding
earlier keys it is 0.39, with the same earlier observation repeated
for both layouts. Other run and protocol differences remain. A single
fitted page multiplier would conflate these two conditions.

## Replay

From the interface root, run `OPENBLAS_NUM_THREADS=1 python3 -m v5.verify --scores`
with the [pinned objects](README.md#checking-the-published-results)
available locally. The verification path checks every earlier row,
then compares the 128 previously published medians and 480 primary
medians at their original precision. This operation does not start a
decoder or send a job.
