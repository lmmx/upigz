# Registration: times and hardware counters by stage on the i9, for 0.1.6

**1 January 2027. Frozen once `bench/i9-timing-0.1.6.frozen` exists: the recipe refuses to run without it, or if a file it lists
has changed.** It measures the published crate (SHA-256 `df442cc0…febacb`, commit `8e0b991e`). It goes after 0.1.6's release
scaling run and 0.1.7's qualification, and no release waits for it. It is the only recipe for stages and counters on the i9:
it takes the place of `research/stage_probe` (branch `research/release-stage-measurement`) and of the
transfer test in `research/resource_model/wall` (branch `research/015-wall-time`).

## What it decides

- Whether the next decoding change is chosen by the stage model on the i9, or by measured prototypes alone.
- Which kind of change to try in pass 1: fewer mispredicted branches, less memory traffic, or more work per cycle.
- Whether any part of the closed first-pass cursor earns a new test (rule 7).

It is not an adoption run: no release depends on it.

Cheaper evidence won't do. The research host has no hardware counters, and its 4 shared vCPUs say nothing of 10 cores
with two threads each.

## What runs

| Step | Runs | Why each condition is there |
|---|---|---|
| Every counter group once, on real hardware | 7 | Stops at once if the machine can't count them |
| Exact output, every file and cell, and the traced copy's streaming and command output | 18 files | Before any time |
| Counted work, and single chunks | 18 files | Prices at their simplest |
| Timelines, 10 priced files, 3 contracts, 1/2/4/10/20 workers, 3 rounds | 450, each beside a plain run | Stage shares, waits, and tracing's own cost |
| Plain times of the priced files, 5 rounds and a warm-up | 900 | The factor for what the stages leave out |
| The same programs against copies of themselves: 2 files, every cell, 9 rounds | 540 | How far apart two equal things come out |
| **Both forecasts are written, and their digests logged** | | |
| Plain times of 8 held-out files, 9 rounds and a warm-up | 1,200 | The score |
| Work added to pass 1 or replay: 3 files, fresh and streaming, 4/10/20 workers, 3 doses, 15 rounds and a warm-up | 1,728 | Whether the schedule knows what the caller waits for |
| Counters by stage: 5 files, fresh and streaming, 5 worker counts, 7 groups, 3 rounds | 1,050 | The causes below |
| Counters and times with threads placed: 5 on 5 cores, 10 on 10, 10 on 5, 20 on 10 | 480 and 360 | Sharing a core, apart from using more cores |

The files and their roles are in [`files.json`](../../../research/timing_model/files.json) under `0.1.6`. The 8 held-out files
have been timed on the research host, where this model passed the same rule. So they are new to the i9 and not new to us, and its score must be reported as that.

## How the counters are read

Each is taken inside a stage, by the thread itself, in user mode. So a waiting thread counts nothing, and idle
time can't pass for a stall.

- **Work per cycle:** instructions and issue slots used, out of 4 a cycle.
- **Stalls:** cycles with nothing executing, split by the deepest cache level that a load was waiting for. Stalls
  with no load outstanding are kept apart.
- **Traffic:** lines into L1 and L2 with prefetches, L2 writebacks, and demand misses in L3.
- **Bad speculation:** mispredicted branches, recovery cycles, and slots issued but not retired.
- **A shared core:** the share of cycles with the sibling halted, and ten workers on 5 cores against ten on 10.

Each group has three events beside cycles and instructions. With two threads to a core, a thread has four general counters,
and the kernel's watchdog can take the fixed one for cycles. A group that has to share a counter stops the run.

Counts are per stage and overlap in time, so they are never added to give a wall time. Traffic at the
memory controller needs administrator rights, and is listed as a gap.

Time off the processor comes from the scheduler's own count for each thread (`/proc/thread-self/schedstat`), which
needs no rights, read at both ends of a thread's span after it gives way once, which brings the count up to date: on a
processor, queueing for one, or asleep. On the research host, with file loading, it accounts for 96 to 99% of the process's own processor time. So three things stay apart: a stalled core, a thread that
is ready and has no core, and a thread with nothing to do.

## Rules

1. The score is judged by [0.1.6's rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8282227974), on
   its 120 cells. All 20 processors are real here, so no cell is reported apart.
2. A stage is called *memory-bound* if at least 20% of its cycles are stalls with a load waiting past L2, and
   *branch-bound* if at least 20% of its slots are lost to bad speculation. Both can hold, or neither.
3. Sharing a core *interferes* if ten workers on 5 cores have under 0.65 of the speed of ten on 10, in at least 4
   of the 5 files.
4. The schedule *holds* if its median error on the added wait is at most 20%, over the 36 cells at the larger dose. On the
   research host 0.1.5 failed this (20.5%) and 0.1.6 passed (7.3%). Here the forecast leaves out the left-over factor, which has no reason to
   stretch added spinning. Spinning also leaves a shared core freer than decoding would. If it
   holds, what a faster stage would save goes back on the page. If not, no saving is forecast from it.
5. Where a program and its own copy aren't shown to be within 5% (the whole interval, in either of the 2 files), no
   difference under 5% is read for that contract and worker count, in any file.
6. The run is invalid if an output differs, a counter was shared out in time, a core throttles or passes 90 °C, or the
   forecast's digest changes.

7. **The first-pass cursor** (`research/015-parallel-front`, closed) stays closed unless all three hold for Wikidata's
   streaming output at both 10 and 20 workers. First, pass 1 isn't branch-bound. Second, what the subset removes is what pass 1
   is short of: instructions, if at least half of its slots retire work, or stores, if at least 20% of its
   cycles are stalls with the store buffer full. Third, its largest possible saving is at least 3% of the wait. For instructions
   that is the number removed times pass 1's own cycles for each, and for stores all of those stalls times the share of
   stores removed. Either is then carried through the schedule, or multiplied by pass 1's share of the wait if rule 4 fails.
   Passing earns a new forecast and test of that subset, never a rerun of the old one.

## Cost

About 25 minutes with the builds, by estimate, and a 50-minute limit. The whole recipe is rehearsed on the research host
first, with one round each and no hardware events (`i9.py WORK --rehearse`), so the counters themselves are untried.
The untimed check is `just bench-i9-timing 1`, once `.just/timing.just` is imported. It downloads about 780 MB the first time.
