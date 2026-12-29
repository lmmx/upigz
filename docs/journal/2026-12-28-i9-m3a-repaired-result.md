# The repaired M3a on the i9: result (2026-12-28)

**VALID. Streaming a long single member should use 256 KiB chunks from 10 threads up. The repairs cost nothing
measurable in streaming, and under 3% on fresh Wikidata, but fresh `heldout-docs` is 8 to 10% slower, so the fresh
guard is a LOSS.** That loss comes from one line of the small-member repair, and a mend for it exists. One attempt, run once.

- **Registration:** `docs/journal/2026-12-27-i9-m3a-repaired-registration.md` at
  `d669270d4873a3ba7db249c6c55794c9358200c3` (#34), frozen and reviewed before any of its data. Louis approved the
  attempt and the 3% margin, for #34 only, on 2026-12-28.
- **Evidence:** `i9-m3a/20261228T083714Z.tar.gz` on `evidence` at `ffc25ed83aec3ddd7ed8aa650c88646e71bf08d8`, SHA-256
  `73099cb45e3d38d540443b452b9f6579f5b419cab36f1afbc7ef5e2200801a0c`.
- **Receipt:** the digest and every file in `SHA256SUMS` were checked. The frozen scorer, run again, gives the same
  report byte for byte. `2026-12-28-i9-m3a-repaired-result/recheck.py` works out every ratio again from the raw samples.
  `cells.csv` beside it has every comparison.

## Verdicts

| decision | verdict | why |
|---|---|---|
| `chunk10` | **PASS** | all five files are faster in 256 KiB, Wikidata by 23 and 27% |
| `chunk20` | **PASS** | all five are faster, Wikidata by 23 and 30% |
| `guard`, fresh | **LOSS** | `heldout-docs` is 9.9% slower at 10 threads and 8.1% at 20, where 5% was allowed |
| `guard`, streaming | **PASS** | every cell within 0.7% of M3a, pooled |

## Streaming: 256 KiB, repaired, against M3a in 1 MiB

GB/s, repaired / M3a, with the time ratio in brackets. Below 1 is faster.

| file | 10 threads | 20 | peak memory, 10 / 20 |
|---|---|---|---|
| wd-256 | 8.61 / 6.62 (0.769) | 8.16 / 6.25 (0.766) | 0.49 / 0.43 |
| wd-64 | 7.48 / 5.46 (0.729) | 7.03 / 4.94 (0.702) | 0.40 / 0.70 |
| source-32 | 4.55 / 3.62 (0.796) | 4.32 / 3.37 (0.780) | 0.63 / 1.02 |
| binary-32 | 2.80 / 2.60 (0.931) | 2.99 / 2.71 (0.909) | 0.50 / 0.58 |
| heldout-docs | 3.09 / 2.77 (0.898) | 3.01 / 2.60 (0.867) | 0.56 / 0.73 |

- **It repeats what W6's run showed** across its cells: 0.77 and 0.72 on wd-256 and wd-64 at 10 threads.
- **The VM had this wrong.** On 4 CPUs asked for 10 and 20 threads, 256 KiB was 9 to 37% slower on the three files that
  aren't Wikidata. On the i9 all three gain.
- **It costs CPU time off Wikidata:** by medians, about 1.4 and 1.5 times on `heldout-docs`, 1.2 on `binary-32`, and 1.07
  and 1.7 on `source-32`.
- **wd-256 at 10 threads was flagged as variable.** Its gain is many times its interval.

## The repairs, in the same chunks

Time ratio, repaired over M3a. Fresh is the call alone; with the output's release it moves by at most 0.007.

| file | fresh, 4 threads | 10 | 20 | streaming, 4 | 10 | 20 |
|---|---:|---:|---:|---:|---:|---:|
| wd-256 | 1.005 | 1.008 | 1.004 | 1.000 | 1.003 | 0.998 |
| wd-64 | 1.007 | 1.013 | 1.019 | 1.000 | 1.001 | 1.007 |
| binary | | 1.005 | 1.038 | | 1.005 | 0.996 |
| source | | 1.011 | 1.006 | | | |
| heldout-docs | | **1.099** | **1.081** | | 0.997 | 1.007 |

- **Fresh Wikidata passes the 3% margin,** narrowly at the top: wd-64 at 20 threads is 1.019 [1.010, 1.028]. The cost is
  real, as that interval excludes 1. Without the margin these cells would have been a LOSS as well.
- **`binary` at 20 threads,** 3.8% slower, is inside the 5% allowed. Why is not known.

## Why fresh `heldout-docs` lost

- **The repair:** so that a file of many small members isn't decoded past each member's end, pass 1 hands out no more
  chunks once one has come to a member's end.
- **The fault:** three chunk starts in `heldout-docs` are false. A decode from a false start can run into what looks like a
  last block. Pass 1 then stops, and decodes the rest in a second wave once chaining shows the end was false. The total
  CPU time is M3a's (0.997 to 1.014) but fewer threads overlap. Streaming hands out chunks another way.
- **How it was found, after the data:** on a 4-CPU VM each repair was switched on alone. Only the small-member one slowed
  this file, by 5 to 8% at 4 and 10 threads. None did more than about 2% to `binary`.
- **The mend:** `2026-12-28-i9-m3a-repaired-result/false-end.patch`, against #34's crate. It believes an end only if a
  trailer, and then another header or the file's end, follows. On the VM it brings `heldout-docs` to within about 2% of
  M3a, 1,027 small members stay as fast, and the crate's 16 tests pass.
- **It is not in #34,** has had no independent review and no i9 run. This run says nothing about it.

## Validity

| condition | result |
|---|---|
| machinery | 21,888 timed processes in 152 batches, the whole grid; 192 exactness checks passed |
| A/A, 88 intervals in [0.95, 1.05] | all inside |
| outside load, at most 1 CPU on average | 0.21 on average, 1.13 at most; no waiting |
| heat | 82 C at most, 52 throttle events; the clock read 4,900 MHz before 95% of processes |
| time | 1.8 hours, where 2.0 were planned |

## What follows

- **Chunks:** when M3a is adopted, streaming uses 256 KiB from 10 threads up for a single member of 6 MiB compressed or
  more. Under 10 threads, for smaller files and for files of several members, it keeps 1 MiB. Fresh output keeps its chunks.
- **The repairs** are still needed, as M3a can't be adopted without them. By the registration the cost of the fresh LOSS
  goes to Louis, who weighs it: accept it, or mend it and measure fresh output again under a new registration.
- **Nothing is adopted here,** and this run is not repeated.
