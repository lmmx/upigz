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
