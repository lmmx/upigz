# The i9 qualification of M3a by mibz2's method (registration, 2026-12-27)

Registered before any of its data. The rule below does not move once data exists (RULES C2).

- **Candidate and control:** `m3a_lin_composed` and `m0_branchless_composed`, from
  `research/integration_candidate` at `ce34024c93dd55e741837eebf7268f596785c3df`, unchanged.
- **Recipe:** `just bench-i9-physical` (`.just/i9-physical.just`), run unattended by the shared
  workstation runner. It refuses to run unless the candidate, the machinery, the plan and this file
  match `bench/i9-physical.frozen`.
- **Attempts:** one, spent once the first batch starts. About 5.2 hours; the recipe stops at eight.
- **Authority:** Louis, 27 December 2026. A run that is INVALID through the measurement's precision
  or a defect in the machinery may be followed by a corrected experiment, registered and reviewed
  anew. A valid LOSS or STOP is final. An INVALID run is never repeated unchanged.
- **Earlier results stand:** the first screen (attempt `20261227T002842Z`) is INVALID. The overnight
  run (`bench-i9-qual-overnight`) has its own registration and verdict. This run re-judges neither.

**The check before signalling.** The version reviewed at `7729774e` was to be signalled only if at
least 80% of simulated runs passed every A/A cell on the overnight run's spreads. None did, because the
clock had fallen during `source` at 4 threads, so it never ran. This version shortens that cell's
streaming process and names such a failure (CLOCK). With the plan's own spreads kept for that corpus
and thread count alone, 100% pass. The gate, the grid, the arms and the verdict rules are unchanged.

The method, its sources and the precision budget are in
[the method's journal](2026-12-27-physical-method.md); the terms are in `bench/physical/README.md`.

## The question

On the i9-10900K, with threads left to the scheduler, is the candidate faster than the control?
Asked separately for five measurements: a process's first decode into fresh output, for each of two
page backings (`calloc_4k`, `madv_hugepage`), as the call alone (`api`) and with the output's
release (`drop_inc`); and streaming with a reused scratch, after warm-up.

The grid is the four corpora at 1, 4, 10 and 20 threads for each: 48 cells and 80 comparisons. The
batches of each cell are in `bench/physical/plan.json`: 11,256 rounds, 67,536 timed processes.

## The rule

1. **Validity.** All of these, or the run is INVALID and no ratio in it decides anything:
   - **machinery:** the run finished; its samples are exactly the registered grid, in order; every
     arm in every cell passed a SHA-256 check first; every timed decode had the pinned length, and
     every process one output with the pinned hash (the timed one, or in streaming one more decode
     with the same scratch); no time is missing or impossible; and the machine, executables and
     corpora never changed;
   - **environment:** other work averaged at most 1 CPU over all batches, exceeded 2 CPUs in at
     most 10% of them, and never made the run wait over an hour in all;
   - **A/A:** in every cell and measurement, in each layout, the 95% interval of `cand` over `same`
     lies inside [0.95, 1.05]. One miss in the 160 intervals makes the run INVALID.
2. **Intervals** are Student's t on the means of whole cycles of paired log ratios.
3. **Each measurement's verdict:**
   - a **gain** is a Wikidata cell at 4 threads or more where the ratio is below 1 in both layouts
     and the pooled interval is below 1. With no gain the verdict is **STOP**;
   - a **Wikidata loss** is any Wikidata cell whose interval lies above 1, pooled or in the ordinary
     layout;
   - on `source` and `binary`, the larger of the pooled and the ordinary layout's ratio is used. Up
     to 5% slower is accepted and listed. Up to 10% is accepted if every Wikidata cell at that
     thread count gains at least twice as much. More is a loss;
   - a gain with any loss is **LOSS**, and a gain with none is **PASS**.
4. **An A/A failure is classed,** as a description that never rescues the run:
   - **BIAS:** 1 is excluded at a level corrected for all 160 intervals (99.97%). A program differs
     from itself, so the measurement is wrong.
   - **CLOCK:** not so, and at least 2% of the candidate's processes and 2% of the control's used over
     1.5 times their arm's median CPU time in the timed calls. The machine slowed both.
   - **DECODER:** none of these, and the candidate's samples spread at least twice as much as the control's
     in the same rounds.
   - **PRECISION:** the rest: both spread. The rounds that would have sufficed are given.
5. **Reported, never judged here:** the candidate is *variable* in a cell if its 95th percentile is
   at least 10% above its median and that excess is at least twice the control's; peak memory over
   1.10 times the control's (weighed under PERFORMANCE-POLICY §2 before any adoption); processes on a fallen clock;
   intervals over whole batches; layout effects; time by place in the round; clock, temperature and throttling.

## The decision it settles (PERFORMANCE-POLICY §4a)

| outcome | what follows |
|---|---|
| streaming PASS | the full adoption run (Phase 2 of the plan) is registered on its own; variable cells are a finding against the decoder that it must address |
| streaming LOSS or STOP | no adoption run for this candidate |
| one-shot verdicts | they decide only which page backing, if any, may be offered for a first decode |
| INVALID | nothing is concluded about speed; what follows is under "Attempts" |

- **Why each condition:** the cells are the first screen's, so the question is the same. Unrestricted
  threads are how the decoder ships. The second layout is there because an unrelated change moves
  every function, so a gain in one build alone may be placement.
- **Why cheaper evidence won't do:** the first screen and the overnight run compare one executable's
  arms inside one process. Neither can see differences between processes or between layouts. CI and
  the cloud machines have too few cores.
- **Not covered:** pinned threads, other chunk sizes, W5's screen and the CFAR calibration.
