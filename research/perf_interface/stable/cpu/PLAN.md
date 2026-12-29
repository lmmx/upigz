# CPU accounting experiment on the analysis VM

This is a new synthetic experiment. Keep the #39 receipt invalid. A
single informal four-worker CLI smoke check per treatment at 131,072
iterations showed apparent undercount with no worker reads and higher
coverage after a yield or sleep. It is outside the study below.

Test a specific explanation for the observer effect. Does a scheduling
event after the work and before thread exit change the recorded CPU,
even in a worker that never reads a CPU clock? Compare

* **raw** — return after the loop, with only a CPU placement check.
* **yield** — also call `sched_yield()` before return. This asks the
  scheduler to reconsider execution. It guarantees neither a switch
  nor a fresh accounting sample.
* **park** — wait on a lane-specific, initially empty eventfd. The
  issuing thread observes each worker in state S in /proc before
  permitting any return. Publish readiness immediately before
  eventfd_read. Fail on an interrupted read or a one-second timeout.
  Include the rendezvous and /proc work inside the clocks.

All variants use the same code and workload. Measure the whole call
with fresh pthreads each wave, starting the issuer on the first lane.
Create with singleton affinity masks and launch that lane last. Check
placement at loop entry and return. The caller-only control runs the
loops on the issuer and has no park. The inner loop uses CP50's four
dependent multiplies and an independent modular product check. Use

* caller, one and four workers, two waves of 2¹⁷ or 2²¹ iterations each,
* an extra eight-wave short comparison at four workers to test
  averaging over more independent thread lifetimes, keeping each
  worker short,
* two separately launched **plain** replicas, an **exit** read of the
  worker CPU clock and **both** entry and exit readings. The two
  replicas invoke identical code. All jobs record raw elapsed span.

Run 76 cells in 12 hash-shuffled orders each followed by its reverse,
1,824 fresh child processes. Keep every row. Record the change in
the parent's RUSAGE_CHILDREN across each whole child as a second
*scope*, subject to the same kernel accounting. Record block-wide
cgroup throttling. This VM cannot qualify the i9, even on a clean
result. Expected runtime about 20–60 seconds, lock wait additional.

## Decision rule

Apply the exact sample quality rules in #39 (`a736602b`) to each
boundary separately including both same-work replicas and both
clock observers. Check the dual elapsed clocks, major faults, work
and sample structure. Require 24 positive observations, 22/24 joint
CPU ceiling and usage agreements, median wall and CPU ≥1 µs,
MAD ≤15%, chronological and alternating-pair half differences ≤20%.
Require median CPU / sum of individual loop spans in [0.85, 2] for
2¹⁷ iterations per worker and [0.85, 1.5] for 2²¹. For each placement,
wave count and length require median within-block exit / plain in
[0.85, 1.15] on both wall and CPU. Also require the same bounds on
replica / plain and both / plain, and no negative process CPU
residual after subtracting the issuer and worker lifetime readings.
For a caller-only run compare the interval thread sum directly with
issuer CPU. Never add the caller to itself.

Report each cell's failures, precision and signed changes even for
failed arms. For ratios include medians and the third through tenth
of twelve mirrored-pair means as descriptive spreads. Report absolute
same-work relative errors at the median and nearest-rank 90th
percentile to distinguish paired precision from a ratio centered at
one. Report boundary costs within observer, including yield or park
vs raw on wall, CPU, and summed spans, keeping unadjusted CPU.
Measure exit observer cost within boundary. Treat large CPU changes
without comparable elapsed changes as evidence about *reporting*.

Use mibz2's signed process minus thread-clock interval residual,
adjusted for the issuer and for thread creation. Distinguish the
interval sum from the sum of worker exit readings since birth. A
positive remainder includes real creation, closure and join work.
This decomposition is diagnostic. It cannot recover the true CPU
of a plain worker after exit.

Rank boundaries first by full quality pass, then by count of failed
configurations (distinct worker, length and wave triples with any failure), then by smallest worst absolute median wall change
on plain vs raw. Keep caller controls and the extra eight-wave arm
in their declared comparisons. If no boundary passes, the best
candidate remains experimental. A successful synthetic control is
limited to its own boundaries. No correction factor, price, i9 run
or decoder study follows.
