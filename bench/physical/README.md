# The physical benchmark

Whole-decoder comparisons on the i9, by [mibz2](https://github.com/lmmx/mibz2)'s method: a fresh
process for every sample, two code layouts, balanced cycles, intervals over whole cycles, and an
A/A comparison in every cell. Why it is built this way, and which earlier failure each part
answers, is in [the method's journal](../../docs/journal/2026-12-27-physical-method.md).

| file | what it does |
|---|---|
| `plan.json` | the registered grid: corpora with their digests, cells, batches, seed |
| `panels.py` | the plan's checks, and the order of every process in the run |
| `mibz2/coop_measure.py` | mibz2's own code for that order, and for refusing a grid that departs from it |
| `child/` | the timed process: one arm, one cell, one line of JSON |
| `run.py` | exactness first, then the batches: quiet-machine gate, pre-spin, one process at a time |
| `score.py` | the validity checks and the verdicts, from the raw samples |
| `power.py` | the number of batches each cell needs, from an earlier run's raw samples |
| `regime.py` | the spread of a fresh process in this regime, from mibz2's raw i9 rounds |
| `clock.py` | when the i9's clock falls under short decodes, and what the pre-spin does about it |
| `test_physical.py` | whole synthetic grids, valid and broken, and the runner with a stand-in process |

    just bench-i9-physical        # the frozen qualification: the i9 only, about five hours
    just bench-i9-physical 1      # the whole recipe on six short cells: any machine, never evidence
    python3 bench/physical/test_physical.py
    python3 -I bench/physical/score.py RUN_DIR     # the score again, from a bundle's run/ directory

## The terms

- **Arm:** `cand`, `same` (the candidate again, from its own copy of the executable) or `ctrl`, each
  in layout `D` (the ordinary build) and `J` (the same source, with branches kept inside 32-byte
  boundaries). Six arms.
- **Round:** one process of each arm, one after another.
- **Cycle:** six rounds, in which every arm takes every place once. It is the unit of every interval.
- **Batch:** four cycles of one cell, from new copies of the executables, after a 2 s
  pause and one discarded round. The batches of all
  cells are interleaved over the whole run.
- **Cell:** a mode, a corpus and a thread count.

## The three measurements

They answer different questions, have separate verdicts and are never averaged.

| | one process does | a sample is |
|---|---|---|
| `oneshot`, `api` | one decode, into output it allocates then | allocation and call |
| `oneshot`, `drop_inc` | the same process | the above and the output's release |
| `stream`, `api` | untimed decodes, then timed ones, all with one scratch | the timed calls' mean |

Reading the file, starting the process and hashing the output are never timed.

## Another comparison

Change the arms in `child/src/main.rs`, write a plan, run `power.py --write` on earlier raw samples
of the same cells, and freeze both with a registration. A frozen plan never changes: its digest is
in `bench/i9-physical.frozen`.
