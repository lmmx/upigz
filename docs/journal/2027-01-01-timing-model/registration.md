# Registration: times and hardware counters by stage on the i9, for 0.1.6

**1 January 2027. Frozen in `bench/i9-timing-0.1.6.frozen`: the recipe refuses to run if a file it lists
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

- **Work per cycle:** instructions and issue slots used, out of 4 a cycle for the core.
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
processor, queueing for one, or asleep. On the research host, with file loading, it accounts for 98% of the process's own processor time at the median (84 to 107% by cell). So three things stay apart: a stalled core, a thread that
is ready and has no core, and a thread with nothing to do.

## Rules

1. The score is judged by [0.1.6's rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8282227974), on
   its 120 cells. All 20 processors are real here, so no cell is reported apart.
2. For each file, contract, worker count and placement, a stage is *memory-bound* if at least 20% of its cycles are stalls with a load
   waiting past L2, and *branch-bound* if at least 20% of its slots are lost to bad speculation: slots issued and not retired, over all slots, plus recovery cycles over cycles. Both can hold, or neither.
   A core has 4 slots a cycle, and a thread has half of them while its sibling is also at work. Each rate is the median of the 3
   rounds, over the cycles of its own run.
3. Sharing a core *interferes* if ten workers on 5 cores have under 0.65 of the speed of ten on 10, in at least 4
   of the 5 files. Fresh and streaming are judged apart, each speed from the median of 9 timings.
4. The schedule *holds* if its median error on the added wait is at most 20%, over the 36 cells at the larger dose. On the
   research host 0.1.5 failed this (20.5%) and 0.1.6 passed (7.3%). Here the forecast leaves out the left-over factor, which has no reason to
   stretch added spinning. Spinning also leaves a shared core freer than decoding would. If it
   holds, what a faster stage would save goes back on the page. If not, no saving is forecast from it.
5. Where a program and its own copy aren't shown to be within 5% (the whole interval, in either of the 2 files), no
   difference under 5% is read for that contract and worker count, in any file.
6. The run is invalid if an output differs, a counter was shared out in time, a core throttles or passes 90 °C, or the
   forecast's digest changes.

7. **The first-pass cursor** (`research/015-parallel-front`, closed) stays closed unless one of two routes passes for Wikidata's
   streaming output at both 10 and 20 workers. Pass 1 mustn't be branch-bound in either. The rule takes what the whole cursor removed in
   pass 1 as the most that a part of it could: 3.5% of instructions and 22.8% of writes (its `TRAFFIC.md`, Cachegrind on 0.1.5, 16 workers, layout D).
   - *Instructions:* at least half of pass 1's slots retire work, and 3.5% of pass 1's share of the wait is at least 3% of it.
     That needs a share of 85%. The research host has about 70%, so this route is all but closed before the run.
   - *Stores:* at least 20% of pass 1's cycles are stalls with the store buffer full and no load outstanding, and those stalls × 22.8% × the
     share are at least 3% of the wait. At a 70% share the first condition is the harder one. This is the open question.

   Passing earns a new forecast and test of that part, never a rerun of the old one.

Rules 2, 3 and 7 are computed by [`causes.py`](../../../research/timing_model/causes.py), written before the data.

## Cost

About 25 minutes with the builds, by estimate, and a 50-minute limit. The whole recipe ran on the research host in
12 minutes, with one round each and no hardware events (`i9.py WORK --rehearse`), so the counters themselves are untried.
The untimed check is `just bench-i9-timing 1`, once `.just/timing.just` is imported. It downloads about 780 MB the first time.

## First attempt, and what changed

The first run (`i9-timing/20270101T162720Z`, 1 January, 16:27 UTC) was REFUSED after two minutes, before it built or timed anything. Wikimedia answers 403 to
Python's default client name, and the rehearsals had that file cached. Since then, `i9.py` gives another
name when it downloads, prints each file as it fetches it, and stops before any download if the kernel doesn't let this user count hardware events.
No rule, file, run count or program that is timed has changed, and no time had been taken.
