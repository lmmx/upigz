# B1 — Physical per-stage hardware observations

**1 January 2027 · Instrumentation inquiry, no physical counters collected yet.**

The [0.1.5 performance-model page](https://lmmx.github.io/upigz/benchmarks/performance-model/) explicitly lists a missing i9 processor-counter record for released upigz. Its resource counts and earlier Cachegrind evidence explain many work reductions, but simulated instruction/cache counts are not physical stall or concurrency observations. Occupancy at 10 workers is about 94% streaming, 94% fresh, 62% CLI; this is evidence of different exposed costs, not a measure of useful arithmetic or elapsed memory stalls.

Build low-overhead per-stage instrumentation for direct decode, parallel discovery/token first pass, replay/copy/CRC, allocation/placement and lifetime, caller/output delivery, startup/cleanup. Separate CPU time during the call, runnable worker idle/wait intervals, useful instruction and cache demand, memory stalls, branch behavior and SMT effects. Validate the overhead and availability of counters; report unavailable fields as unknown, not zero. Retain identity, exact output and machine health checks. Controlled perturbations should test whether changing a measured cost affects the caller's wall time; counters alone cannot establish this.

Provide executable probes, a dry-tested physical recipe, and an exporter into the existing model schema. Reconcile stage CPU attribution without double-counting overlapped intervals. No physical results are asserted until the exact recipe is reviewed and measured.

## Evidence and stopping rule

Start from the exact published release, pin the source and build configuration, and keep each inquiry on its own branch. Record counted work separately from timing measurements, forecasts and unknowns. Freeze predictions before implementation or held-out timing. Use matched default/JCC32 layouts, exact output/error parity, writer recovery, constrained-memory and portability controls as applicable. Preserve negative results and frozen verdicts. Reassess at approximately 60 minutes; stop by 90 minutes if no substantial falsifiable mechanism remains. A measurement-infrastructure project can finish with a tested checkpoint and precise physical handoff, without waiting for the workstation.

A VM screen is not a physical gain, an accurate RAM prediction does not validate a wall-time model, and neither implies a release. Independent review, registration and normal qualification are required. Coordinate with the shared workstation and do not interrupt active runs or delay already qualified releases. Routine work needs no repeated owner sign-off; correctness and evidence integrity are non-waivable. Judge performance trade-offs proportionately, preserving the original verdict.

## Original investigation brief

Build shared measurement and analysis infrastructure for upigz, starting from exact published 0.1.5. The live model has no physical per-stage instruction/cache/stall counter measurements for a released version. Existing Cachegrind data is useful for counts but cannot establish actual memory stalls or SMT overlap on the i9.

Design low-overhead, reproducible instrumentation for the direct decoder, parallel token discovery/first pass, match replay/second pass, buffer placement, checksum, caller delivery, startup and teardown. Record call-window wall and CPU times, actual worker runnable/idle/wait intervals, cycles/instructions, cache traffic, branch misses, relevant stall metrics and topology. Quantify measurement overhead and counter availability; never equate pipeline slot percentages to elapsed wall time or occupied CPU to productive work. Use matched controls and intervention experiments to estimate how much latency is exposed. Maintain distinct contracts and exact output/hash health checks. Provide a dry-tested i9 recipe and analysis exporter compatible with release calibration; ensure the stage partition reconciles accounting without double-counting overlap.

No production optimisation or physical run until reviewed; do not delay 0.1.6. Assess progress at 60 minutes; by 90 push executable infrastructure, tests, limitations and an exact measurement handoff, or a documented STOP.

## Readback, 1 January 2027: one recipe, no physical counters yet

- **Branch and baseline:** `research/release-stage-measurement` at `2ce5af97`, against published 0.1.5. Checked again today:
  its 12 Python tests and 1 Rust test pass. It has no measurement, as it says.
- **Overlap:** the [timing model](../2027-01-01-timing-model/README.md) (PR 101, merged as `6406f964`) had drafted an i9 run
  with counters by stage too. Two runs of the same crate for the same question would cost the workstation twice.
- **Decision: one recipe, `bench-i9-timing`** ([draft registration](../2027-01-01-timing-model/registration.md)). It was
  kept because it covers 16 files rather than one, freezes a forecast inside the run, and scores it. From this branch
  it takes three controls that it lacked: each program against a copy of itself, work added to one stage with a
  zero-dose control, and time off the processor split into queueing and sleeping. It reads that split from the kernel's
  per-thread counts, where this branch records scheduler events for the whole system, which needs rights.
- **Not carried over:** nine worker counts, where the recipe has five, and a timeline of each switch. This branch stays as
  it is, for whoever needs either.
- **First result from the borrowed controls**, on the 4-vCPU research host, x86-64-v3, three files, fresh and streaming, 2
  and 4 workers, 15 rounds. Work was added to pass 1 or replay, and the added wait compared with a forecast frozen at
  `6b637cbc`. The median error was 20.5% and the limit was 20%, so **the schedule failed**. An even split over the workers
  was 11.1% off. In 10 of the 24 cells the 95% interval is wider than the wait itself. The savings that the page
  took from that schedule are gone.
- **Still missing:** every hardware count. The recipe isn't frozen, reviewed or queued, and waits until 0.1.6 is published.
  Then it is pointed at 0.1.6.
- **Later the same day, the i9 run:** pass 1 loses a quarter or more of its slots to mispredicted branches on most files, and memory hardly stops it. The first-pass
  cursor stays closed by the rule set before the run. ([Result](../2027-01-01-timing-model/README.md#the-i9-016-the-model-passes-on-all-8-files-and-pass-1-is-held-up-by-wrong-guesses).)
