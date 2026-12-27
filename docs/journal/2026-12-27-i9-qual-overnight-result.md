# The overnight i9 qualification of M3a: result (2026-12-27)

**VALID. Track B, streaming, passes its registered rule, and both tracks are `VALID_PASS`. M3a's own
variability persists, in 8 of 48 cells.** One attempt, run once.

- **Registration:** `docs/journal/2026-12-27-i9-qual-overnight-registration.md` at
  `1813c282e3ef6024529561edcab508c4bd121704` (#24), frozen before any of its data.
- **Candidate:** `m3a_lin_composed` at `ce34024c93dd55e741837eebf7268f596785c3df`, against
  `m0_branchless_composed`.
- **Evidence:** `i9-qual-overnight/20261227T013206Z.tar.gz` on `evidence` at
  `832366c2b57ebe953a8b0fdd9d0577ffa3fd7dba`, SHA-256
  `4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907`, checked. Running the frozen
  analysis again on the bundle gives the same report, byte for byte. `run/report.md` in it has every
  interval, quantile and spread.
- **The first screen stays INVALID** (`20261227T002842Z`,
  `3a53669aa42ea799c36e15e253e53deb7fa20e55`). This run does not re-judge it.

## Validity

| condition | result |
|---|---|
| A/A, every cell in [0.95, 1.05] | 80 of 80: streaming 16, fresh 64. The widest reach is 0.987 to 1.012 |
| exactness | 545 of 545 adversarial checks, all four corpora, every timed decode |
| outside load, at most 1 CPU on average | 0.22 on average, 0.41 at most |
| clock, within 10% of its median in 90% of starts | 288 of 288 starts. See the blind spot below |
| temperature | 62 C at most, no throttling |

Intervals over the six complete six-epoch cycles, promised before the run as an extra readout, also
put all 80 A/A cells inside the limits and change no A/B direction.

## Throughput

Each entry is M3a / M0 / M1 in GB/s, decoded bytes over mean time, with the M3a to M0 time ratio in
brackets. Below 1 is faster.

**Streaming, reused scratch, `call_ms`**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 1.06 / 0.76 / 0.78 (0.712) | 3.71 / 1.85 / 2.35 (0.500) | 6.57 / 2.37 / 4.74 (0.360) | 6.28 / 2.58 / 6.29 (0.411) |
| wd-64 | 1.05 / 0.77 / 0.77 (0.733) | 3.24 / 1.95 / 2.19 (0.604) | 5.37 / 2.68 / 5.69 (0.500) | 4.50 / 2.67 / 5.68 (0.595) |
| binary | 0.57 / 0.60 / 0.45 (1.040) | 1.86 / 1.21 / 1.24 (0.649) | 3.26 / 1.68 / 2.25 (0.515) | 3.27 / 1.69 / 2.83 (0.516) |
| source | 0.18 / 0.18 / 0.17 (0.987) | 0.35 / 0.31 / 0.31 (0.875) | 0.49 / 0.43 / 0.45 (0.884) | 0.47 / 0.44 / 0.45 (0.928) |

**Fresh output, `calloc_4k`, `call_ms`**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.83 / 0.44 / 0.66 (0.533) | 2.75 / 1.18 / 2.25 (0.428) | 5.77 / 1.78 / 5.20 (0.309) | 7.26 / 1.92 / 6.89 (0.265) |
| wd-64 | 0.85 / 0.46 / 0.66 (0.534) | 2.42 / 1.14 / 1.87 (0.471) | 5.88 / 1.88 / 4.92 (0.319) | 5.92 / 1.88 / 4.92 (0.317) |
| binary | 0.56 / 0.33 / 0.45 (0.590) | 1.73 / 1.44 / 1.38 (0.833) | 2.75 / 1.65 / 2.44 (0.598) | 2.88 / 1.60 / 2.61 (0.556) |
| source | 0.19 / 0.18 / 0.18 (0.953) | 0.22 / 0.21 / 0.20 (0.946) | 0.48 / 0.45 / 0.44 (0.946) | 0.48 / 0.46 / 0.44 (0.950) |

**Fresh output, `calloc_4k`, `drop_inc_ms`** (freeing the output included)

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.81 / 0.43 / 0.65 (0.538) | 2.38 / 1.12 / 2.00 (0.469) | 4.40 / 1.65 / 4.04 (0.375) | 5.42 / 1.78 / 5.23 (0.329) |
| wd-64 | 0.83 / 0.45 / 0.64 (0.540) | 2.13 / 1.08 / 1.70 (0.505) | 4.43 / 1.71 / 3.86 (0.385) | 4.46 / 1.71 / 3.86 (0.383) |
| binary | 0.56 / 0.33 / 0.45 (0.590) | 1.73 / 1.44 / 1.38 (0.833) | 2.75 / 1.65 / 2.44 (0.598) | 2.88 / 1.60 / 2.61 (0.556) |
| source | 0.19 / 0.18 / 0.18 (0.953) | 0.22 / 0.21 / 0.20 (0.946) | 0.48 / 0.45 / 0.44 (0.946) | 0.48 / 0.46 / 0.44 (0.950) |

**Fresh output, `madv_hugepage`, `call_ms`**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.95 / 0.48 / 0.74 (0.502) | 3.13 / 1.24 / 2.55 (0.395) | 5.41 / 1.72 / 5.52 (0.317) | 5.29 / 1.71 / 5.74 (0.324) |
| wd-64 | 0.98 / 0.49 / 0.74 (0.499) | 2.82 / 1.21 / 2.13 (0.431) | 5.50 / 1.81 / 5.15 (0.329) | 5.50 / 1.81 / 5.13 (0.329) |
| binary | 0.55 / 0.33 / 0.44 (0.594) | 1.67 / 1.45 / 1.35 (0.871) | 2.45 / 1.57 / 2.23 (0.642) | 2.30 / 1.42 / 2.11 (0.621) |
| source | 0.19 / 0.18 / 0.18 (0.953) | 0.23 / 0.21 / 0.21 (0.929) | 0.45 / 0.43 / 0.42 (0.940) | 0.45 / 0.43 / 0.42 (0.941) |

**Fresh output, `madv_hugepage`, `drop_inc_ms`**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.95 / 0.48 / 0.74 (0.503) | 3.12 / 1.24 / 2.54 (0.397) | 5.36 / 1.71 / 5.47 (0.319) | 5.24 / 1.71 / 5.68 (0.325) |
| wd-64 | 0.97 / 0.49 / 0.74 (0.499) | 2.80 / 1.21 / 2.12 (0.433) | 5.44 / 1.80 / 5.10 (0.331) | 5.45 / 1.80 / 5.08 (0.331) |
| binary | 0.55 / 0.33 / 0.44 (0.594) | 1.66 / 1.45 / 1.35 (0.872) | 2.43 / 1.57 / 2.22 (0.643) | 2.28 / 1.42 / 2.10 (0.622) |
| source | 0.19 / 0.18 / 0.17 (0.953) | 0.23 / 0.21 / 0.20 (0.929) | 0.45 / 0.42 / 0.42 (0.939) | 0.45 / 0.43 / 0.42 (0.941) |

What goes against M3a:
- Streaming `binary` at 1 thread is 4.0% slower than M0 (95% interval 3.8 to 4.2%). The rule allows
  up to 5% on a secondary corpus.
- M1 is faster than M3a when streaming `wd-64`, by 6% at 10 threads and 26% at 20, and on fresh
  `wd-256` with `madv_hugepage`, by 2% and 8%. On streaming `wd-256` at 20 threads they tie. M1
  was not part of the rule.
- `madv_hugepage` is unsuitable as a default by the registered 1.5x rule, in `source` at 4 threads
  and `wd-256` at 20. The first is the machine effect below; the second is in the slowest decodes.

## M3a's variability

The rule finds 8 variable cells of 48, on each start's first 11 timed rounds and on all of them. The
first screen had 9. They are two different things.

**Fresh `wd-64` at 10 and 20 threads: a slow decode about one time in five.** The 95th percentile is
24 to 27% above the median, where the steadier arms' is 2 to 12%. With `calloc_4k` at 10 threads:
- decodes fall in two groups, near 11 ms and near 12.5 to 14 ms;
- the slow share is 12 to 27% in every one of the 36 starts, and 19 to 21% in every place in the order;
- a decode is as likely to be slow after a slow one as after a fast one.

So it is not warm-up, drift or a bad start. The diagnostics support both registered explanations:

| setting | tail at 10 threads | at 20 |
|---|---:|---:|
| as shipped | 26.2% | 25.1% |
| one CPU a core | 5.3% | not run |
| quarter-size chunks | 5.8% | 3.1% |

They fit together: `wd-64` is ten chunks, and when two of M3a's workers share a core, one late chunk
holds up the whole decode. That is an inference. Which resource the pair competes for is not
measured, and M1 has the same chunks without the tail.

**Streaming `wd-64` at 4, 10 and 20 threads, and `binary` at 10: mostly warm-up.** After the 11th
round these no longer meet the rule. At `wd-64` the tail falls from 12 to 3% at 4 threads, from 24
to 7% at 10, and from 16 to 10% at 20. Neither explanation accounts for what remains at 20 threads.

## A blind spot in the clock check

`source` at 4 threads ran up to 5.6 times slower than usual for long stretches, mostly in epochs 13 to
28 of the fresh track, **in every arm alike**. It looks like cores left near their lowest clock: the
governor is `powersave`, and these decodes last 4 ms. The clock was recorded for each start, not each
corpus, so this is inferred. The starts affected have the lowest clocks of the run, 4.68 to 4.80 GHz,
but the check missed them because a start's long Wikidata decodes dominate its average.

The verdict does not rest on those cells, and the arms were paired inside each start, so the ratios
hold: 0.93 to 0.95 fresh, as at 10 and 20 threads. The absolute `source` figures at 4 threads,
0.22 to 0.35 GB/s, are too low. No decode was removed. A later protocol should check the clock in each
cell.

## What this settles

- The mean gain over M0 is established on the i9 under this registration.
- The variability is a finding against the decoder. By the registration, the full adoption run waits
  until it is explained or Louis accepts it.
- **Not settled:** whether the gain survives a different code layout. There was one build, and the
  arms shared a process. The qualification derived from mibz2 is separate work.
- W5's screen and the CFAR calibration are separate decisions, and nothing here bears on them.
