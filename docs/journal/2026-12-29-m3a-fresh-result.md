# The repaired M3a's fresh output with R6 on the i9: result (2026-12-29)

**INVALID (A/A). The run finished soundly, but the decoder did not agree with its own copy closely enough, so there is no
qualification of R6.** The one attempt is spent, and it is not repeated under this registration.

- **Registration:** `docs/journal/2026-12-29-m3a-fresh-qualification.md` at
  `a79cad11d2b2495daa6f32a12fabbab6745b2819` (#44), frozen, independently reviewed and green before any of its data.
- **Evidence:** `i9-m3a-fresh/20261229T203214Z.tar.gz` on `evidence` at `67f5ac0f74ff46b8fb188951278a4730729f1f6f`, SHA-256
  `b3b94119812ef0293ef63df3249e9a938740f2234fbfb2f5b9cca7d0cb6d8c4f`, checked, with every file in its `SHA256SUMS`.
- **Replay:** the frozen `qualification.py replay`, from a clean checkout of that commit, reproduces the outcome and reports.
  `2026-12-29-m3a-fresh-result/recheck.py` works out all 144 intervals again from the raw samples and agrees.

## Why it is invalid

The rule needs all 48 intervals between the candidate and its identical copy inside [0.95, 1.05]. Five are not:

| file, 10 threads | time measured | build | candidate over copy |
|---|---|---|---|
| binary | call | aligned | 0.965 [0.926, 1.005] |
| binary | call and release | aligned | 0.966 [0.932, 1.001] |
| heldout-docs | call | ordinary | 1.028 [0.997, 1.060] |
| heldout-docs | call | aligned | 0.984 [0.949, 1.021] |
| heldout-docs | call and release | ordinary | 1.025 [0.996, 1.054] |

All five intervals include 1, so this is spread, not a bias. The spread is the candidate's own: in these two cells its samples vary by 7 to 12%
(standard deviation of log time), and the control's by 3% in the same rounds. The scorer flags both cells as variable.

## The run itself was sound

| | |
|---|---|
| ran | 20:32 to 21:04 UTC, 32.6 minutes to the report; all 83 batches |
| exact | 72 of 72 preflights, and all 11,952 timed processes |
| outside load | 0.27 CPUs on average, 1.09 at most; no waiting |
| heat | 80 C at most, 12 throttle events; the clock read 4,900 MHz before 95% of processes |
| memory | level with the control |

The machine did not hang.

## What the scorer says beneath the invalidity

These are not verdicts, and nothing may be adopted or rejected on them. They are recorded because the frozen report prints them. Had every A/A
interval passed, its decision would have been **LOSS**. Time ratios, R6 over the qualified M3a, call alone, pooled:

| file | 4 threads | 10 | 20 |
|---|---:|---:|---:|
| wd-256 (primary) | 0.997 | 1.002 | 1.004 |
| wd-64 (primary) | 0.988 | **1.083** | **1.088** |
| binary | | 0.919 (A/A missed) | 0.969 |
| heldout-docs | | 0.714 (A/A missed) | 0.792 |
| source | | 0.668 | 0.665 |

The four wd-64 A/A intervals at 10 threads and the four at 20 all passed, and there the lower bounds, 1.064 and 1.074, are above the 1.03
allowed. So a quieter run would not obviously have qualified R6. The files that R6 was built to mend are the ones that gained.

## What follows

- R6 is not qualified for fresh output on the i9, and stays in research. This is no pass, and not a LOSS either.
- #34's verdicts stand: its fresh LOSS, and its streaming PASS with 256 KiB chunks in the scope admitted there.
- upigz 0.1.0 therefore has no qualified repaired fresh-output decoder, and uses the qualified streaming one instead.
- Measuring fresh output again would need a changed decoder or method, a new registration and Louis's approval.
- The queue row is removed and the ready tag cleared.
