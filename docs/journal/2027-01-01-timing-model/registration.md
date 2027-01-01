# Draft registration: times and hardware counters by stage on the i9

**Draft of 1 January 2027, revised the same day. Not frozen, not reviewed, not queued.** It is the only draft for stages and
counters on the i9: it takes the place of `research/stage_probe` (branch `research/release-stage-measurement`) and of the
transfer test in `research/resource_model/wall` (branch `research/015-wall-time`). `bench/i9-timing-0.1.5.frozen` doesn't exist, and the
recipe refuses to run without it. It goes after every run of 0.1.6 and of the thread-start fix (PR 98), and should
then be pointed at the newest release.

## What it decides

Whether the next decoding change is chosen by the stage model on the i9, or by measured prototypes alone. And, for
pass 1, which kind of change to try: fewer mispredicted branches, less memory traffic, or more work per cycle.
It is not an adoption run: no release depends on it.

Cheaper evidence won't do. The research host has no hardware counters, and its 4 shared vCPUs say nothing of 10 cores
with two threads each.

## What runs

| Step | Runs | Why each condition is there |
|---|---|---|
| Exact output, every file and cell, and the traced copy's streaming and command output | 400 | Before any time |
| Counted work, and single chunks | 16 files | Prices at their simplest |
| Timelines, 8 priced files, 3 contracts, 1/2/4/10/20 workers, 5 rounds | 600, each beside a plain run | Stage shares, waits, and tracing's own cost |
| Plain times of the priced files, 7 rounds and a warm-up | 960 | The factor for what the stages leave out |
| The same programs against copies of themselves: 2 files, every cell, 9 rounds | 540 | How far apart two equal things come out |
| **Both forecasts are written, and their digests logged** | | |
| Plain times of 8 held-out files, 9 rounds and a warm-up | 1,200 | The score |
| Work added to pass 1 or replay: 3 files, fresh and streaming, 4/10/20 workers, 3 doses, 15 rounds and a warm-up | 1,728 | Whether the schedule knows what the caller waits for |
| Counters by stage: 5 files, fresh and streaming, 5 worker counts, 5 groups, 3 rounds | 750 | The causes below |
| Counters and times with threads placed: 5 on 5 cores, 10 on 10, 10 on 5, 20 on 10 | 360 and 360 | Sharing a core, apart from using more cores |

Priced: revision 1's seven and `kafka-jars`. Held out: revision 1's other seven and `maven-jars`. All eight have
been timed on the research host, `maven-jars` once in the rehearsal, where the stage model missed it by 45%. So they are new
to the i9 and not new to us, and its score must be reported as that.

## How the counters are read

Each is taken inside a stage, by the thread itself, in user mode. So a waiting thread counts nothing, and idle
time can't pass for a stall.

- **Work per cycle:** instructions and issue slots used, out of 4 a cycle.
- **Stalls:** cycles with nothing executing, split by the deepest cache level that a load was waiting for. Stalls
  with no load outstanding are kept apart.
- **Traffic:** lines into L1 and L2 with prefetches, L2 writebacks, and demand misses in L3.
- **Bad speculation:** mispredicted branches, recovery cycles, and slots issued but not retired.
- **A shared core:** the share of cycles with the sibling halted, and ten workers on 5 cores against ten on 10.

Counts are per stage and overlap in time, so they are never added to give a wall time. Traffic at the
memory controller needs administrator rights, and is listed as a gap.

Time off the processor comes from the scheduler's own count for each thread (`/proc/thread-self/schedstat`), which
needs no rights, read at both ends of a thread's span after it gives way once, which brings the count up to date: on a
processor, queueing for one, or asleep. On the research host, with file loading, it accounts for 96 to 99% of the process's own processor time. So three things stay apart: a stalled core, a thread that
is ready and has no core, and a thread with nothing to do.

## Rules

1. The score is judged by [revision 1's rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8279312392), on
   its 120 cells, with no exception for jars. All 20 processors are real here, so no cell is reported apart.
2. A stage is called *memory-bound* if at least 20% of its cycles are stalls with a load waiting past L2, and
   *branch-bound* if at least 20% of its slots are lost to bad speculation. Both can hold, or neither.
3. Sharing a core *interferes* if ten workers on 5 cores have under 0.65 of the speed of ten on 10, in at least 4
   of the 5 files.
4. The schedule *holds* if its median error on the added wait is at most 20%, over the 36 cells at the larger dose. It
   failed this on the research host (20.5%). Here the forecast leaves out the left-over factor, which has no reason to
   stretch added spinning. Spinning also leaves a shared core freer than decoding would. If it fails again, no saving is forecast from it.
5. Where a program and its own copy aren't shown to be within 5% (the whole interval, in either of the 2 files), no
   difference under 5% is read for that contract and worker count, in any file.
6. The run is invalid if an output differs, a counter was shared out in time, a core throttles or passes 90 °C, or the
   forecast's digest changes.

## Cost

An estimate, to be replaced by the dry run's own: 20 to 30 minutes with the builds, and a 50-minute limit. Every step has been
rehearsed once on the research host, with one round each and no hardware events (`i9.py WORK --rehearse`), so the counters
themselves are untried. The untimed check is
`just bench-i9-timing 1`, once `.just/timing.just` is imported. That line waits until the recipe is frozen, so that
0.1.6's own frozen `Justfile` isn't disturbed. It downloads about 700 MB the first time.
