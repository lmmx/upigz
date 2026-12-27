# The i9 qualification of M3a by mibz2's method: result (2026-12-27)

**VALID, and PASS on all five measurements.** `m3a_lin_composed` is faster than
`m0_branchless_composed` in every Wikidata cell, in both layouts. It is also more variable than the
control in 9 of 48 cells. One attempt, run once.

- **Registration:** `docs/journal/2026-12-27-i9-physical-registration.md` at
  `93cec9df852d993d9d2fed4f11ed6aa7dd4ab34f` (#30), frozen and reviewed before any of its data.
- **Evidence:** `i9-physical/20261227T055836Z.tar.gz` on `evidence` at
  `269128ff8ae104b124a3a3f95a8ef0bd325a778e`, SHA-256
  `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb`.
- **Receipt:** the digest, every file in `SHA256SUMS`, both executables, the head, the candidate, the
  machinery digest and the plan were checked. The frozen scorer, run again on the bundle, gives the
  same `report.json`, `report.md` and `outcome.txt`, byte for byte. A separate calculation from the
  raw samples (`2026-12-27-i9-physical-result/recheck.py`) agrees with the scorer on every ratio and
  A/A interval to 1e-13.
- **Earlier results stand.** The first screen is still INVALID, and the overnight run keeps its own
  verdict.

## Verdicts

| measurement | verdict | accepted losses |
|---|---|---|
| streaming, call | **PASS** | `binary` at 1 thread, 6.0% slower; `source` at 1 thread, 1.1% |
| first decode, `calloc_4k`, call | **PASS** | none |
| first decode, `calloc_4k`, with release | **PASS** | none |
| first decode, `madv_hugepage`, call | **PASS** | none |
| first decode, `madv_hugepage`, with release | **PASS** | none |

The 6.0% loss is over the flat 5% allowance. It is accepted by the registered second clause: up to
10%, if every Wikidata cell at that thread count gains at least twice as much. They gain 26% and 28%.

## Validity

| condition | result |
|---|---|
| machinery | 67,536 timed processes in 469 batches, the whole registered grid; 288 SHA-256 checks passed |
| A/A, 160 intervals in [0.95, 1.05] | all inside. The widest reach is 2.4% (`binary`, 20 threads, `calloc_4k`) |
| outside load, at most 1 CPU on average | 0.18 on average, 1.31 at most; 4 s spent waiting |
| fallen clock | at most 0.2% of processes in any cell, so the CLOCK reading rule was not needed |

- 10 of the 160 A/A intervals exclude 1, where 8 are expected by chance at 95%.
- Over whole batches in place of cycles, every ordinary-layout A/A interval is still inside the limits.
- The package reached 89 C and the cores counted 172 throttle events. The clock read at
  least 4,700 MHz before 99.6% of processes. The samples also hold a reading taken after each process
  exits, which is often far lower (median 1,680 MHz at 1 thread). It is not the clock during the
  decode: the 1-thread times spread by about 1% and match the overnight run's streaming speeds.

## Throughput

Each entry is candidate / control in GB/s, with the pooled time ratio in brackets. Below 1 is faster.

**Streaming, reused scratch, call**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 1.06 / 0.76 (0.719) | 3.68 / 1.85 (0.504) | 6.61 / 2.37 (0.359) | 6.24 / 2.58 (0.413) |
| wd-64 | 1.04 / 0.77 (0.737) | 3.18 / 1.95 (0.610) | 5.44 / 2.70 (0.497) | 4.93 / 2.70 (0.548) |
| binary | 0.57 / 0.60 (1.060) | 1.84 / 1.08 (0.586) | 3.50 / 1.73 (0.494) | 3.42 / 1.72 (0.501) |
| source | 0.18 / 0.19 (1.011) | 0.38 / 0.33 (0.863) | 0.56 / 0.46 (0.817) | 0.52 / 0.46 (0.890) |

**First decode, `calloc_4k`, call**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.82 / 0.45 (0.552) | 2.72 / 1.29 (0.476) | 5.74 / 1.94 (0.338) | 7.10 / 1.97 (0.278) |
| wd-64 | 0.81 / 0.43 (0.531) | 2.26 / 1.06 (0.470) | 5.30 / 1.50 (0.282) | 5.30 / 1.50 (0.282) |
| binary | 0.48 / 0.30 (0.627) | 1.43 / 0.76 (0.533) | 2.41 / 1.26 (0.523) | 2.59 / 1.21 (0.466) |
| source | 0.17 / 0.12 (0.677) | 0.30 / 0.20 (0.659) | 0.38 / 0.25 (0.652) | 0.38 / 0.25 (0.652) |

**First decode, `calloc_4k`, with release**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.80 / 0.45 (0.556) | 2.39 / 1.21 (0.505) | 4.52 / 1.76 (0.388) | 5.33 / 1.79 (0.335) |
| wd-64 | 0.78 / 0.42 (0.539) | 2.03 / 1.00 (0.494) | 4.23 / 1.38 (0.326) | 4.23 / 1.39 (0.327) |
| binary | 0.47 / 0.29 (0.632) | 1.34 / 0.73 (0.548) | 2.18 / 1.19 (0.548) | 2.32 / 1.15 (0.493) |
| source | 0.17 / 0.12 (0.678) | 0.29 / 0.19 (0.661) | 0.38 / 0.25 (0.655) | 0.38 / 0.25 (0.655) |

**First decode, `madv_hugepage`, call**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.93 / 0.48 (0.520) | 3.06 / 1.35 (0.443) | 5.32 / 1.84 (0.346) | 5.20 / 1.74 (0.334) |
| wd-64 | 0.92 / 0.46 (0.498) | 2.57 / 1.12 (0.435) | 4.92 / 1.44 (0.293) | 4.92 / 1.44 (0.292) |
| binary | 0.51 / 0.31 (0.612) | 1.48 / 0.77 (0.522) | 2.13 / 1.17 (0.549) | 1.91 / 1.03 (0.539) |
| source | 0.18 / 0.12 (0.672) | 0.30 / 0.19 (0.650) | 0.38 / 0.24 (0.638) | 0.38 / 0.24 (0.640) |

**First decode, `madv_hugepage`, with release**

| corpus | 1 thread | 4 | 10 | 20 |
|---|---|---|---|---|
| wd-256 | 0.93 / 0.48 (0.520) | 3.05 / 1.35 (0.444) | 5.28 / 1.84 (0.348) | 5.16 / 1.73 (0.336) |
| wd-64 | 0.91 / 0.46 (0.498) | 2.56 / 1.12 (0.436) | 4.87 / 1.44 (0.295) | 4.88 / 1.43 (0.294) |
| binary | 0.51 / 0.31 (0.612) | 1.47 / 0.77 (0.523) | 2.12 / 1.17 (0.551) | 1.90 / 1.03 (0.540) |
| source | 0.18 / 0.12 (0.672) | 0.30 / 0.19 (0.650) | 0.38 / 0.24 (0.638) | 0.38 / 0.24 (0.640) |

Every interval, quantile and layout ratio is in `run/report.md` in the bundle.

## Variability: the decoder's, and measured

The candidate's 95th percentile is at least 10% above its median, and at least twice the control's
excess, in nine cells:

- first decode, `calloc_4k`: `binary` at 20 threads, `wd-256` at 10, `wd-64` at 10 and 20;
- first decode, `madv_hugepage`: `binary` at 20 threads, `wd-64` at 10 and 20;
- streaming: `wd-64` at 4 and 20 threads.

The two identical candidate arms show the same spread, the control in the same rounds does not, and
the clock had not fallen. So it belongs to the candidate, not to the measurement. In the first-decode
cells at 10 and 20 threads on `wd-64`, about 6% of processes run over 15% slower than the median,
against at most 0.2% of the control's. A slow one says little about the next: 4 to 8% follow another
slow one. The cause is not established here. The overnight run's pinning and chunk-size diagnostics
point to how work lands on the cores.

The control has one unsteady cell of its own: streaming `binary` at 4 threads, where its 95th
percentile is 20% above its median.

## Layout and process history

- **Layout:** 32-byte branch alignment slows the candidate by up to 2.1%, and mostly by 1 to 2% on
  Wikidata at 1 and 4 threads. It hardly moves the control. No verdict depends on it.
- **Process history matters for a first decode.** On `source`, the overnight run's long-lived process
  put the ratio at about 0.95. In fresh processes it is 0.64 to 0.68. On `binary` at 4 threads,
  0.83 became 0.53. The control takes far more page faults in a fresh process (27,446 against 7,075
  on `binary`, 4,377 against 913 on `source`, at 4 threads with `calloc_4k`), which fits a warm
  allocator hiding that cost before. The two runs differ in other ways too, so this is a likely
  cause, not a proven one. Streaming ratios agree between the runs much more closely.

## What a later precision budget can use

`2026-12-27-i9-physical-result/spreads.csv` has, for each of the 80 comparisons, the spread between
processes of each arm, the paired spread per round and per cycle (ordinary layout), the slow shares
and the A/A intervals.

- The candidate's spread between processes is 0.6 to 9%, and largest for `binary` at 20 threads.
- Batches add almost nothing beyond their cycles: the spread of batch means is 0.98 times (A/A) and
  0.98 times (A/B) what independent cycles give, at the median cell. Neighbouring cycles are
  uncorrelated at the median (-0.07 and -0.02).
- So cycles can be treated as the unit of repetition on this machine, and more cycles buy precision
  at the usual square-root rate.

## What it does and doesn't settle

- By the registered table, streaming PASS means the full adoption run (Phase 2) is registered on its
  own. This run adopts nothing. The nine variable cells are a finding that run must address.
- The one-shot verdicts let either page backing be offered for a first decode. They don't choose
  between them.
- **The control is M0, not the strongest decoder known.** In the overnight run M1 streamed `wd-64`
  faster than M3a, by 6% at 10 threads and 26% at 20. M1 was not in this run. A later comparison
  should include it there.
