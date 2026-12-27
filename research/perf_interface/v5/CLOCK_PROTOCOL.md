# Audit of process CPU time

This post-freeze check is motivated by the W3 VM readback at
[CP46](https://github.com/lmmx/upigz/commit/9b15800c7369ef6f8e9e526dc57aee1d74510399).
Of the 48 non-inclusive four-thread walls, 11 have less measured CPU time
than elapsed time. A process can be blocked or preempted, so this alone
does not imply a clock error. The [attribution](ATTRIBUTION.md) uses CPU
time both to estimate total work and to estimate achieved parallelism.
Any missing CPU time would affect the two terms with opposite signs.

The unchanged W3 and W6 children use
[`getrusage(RUSAGE_SELF)`](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/integration_candidate/src/bin/upigz_qual/sys.rs)
across each call. They add user and system time separately at each
endpoint and take the difference. A monotonic clock measures the wall.
The frozen metric, the raw intervals and the forecasts will be preserved.

## Independent control

Use no decoder or corpus. Compile the [integer control](checks/cpu.c) on
the analysis VM after completing all decoder trials. Keep the original
affinity. In each of 48 shuffled blocks (seed 150184), start one process
per combination of the following settings.

* For each of 2¹⁶, 2¹⁸, 2²⁰, 2²² and 2²⁴ iterations, perform four dependent
  integer multiplies per iteration in each lane. Verify each final register.
* Run the loop on the caller alone, on a single worker while the caller
  waits, on four spawned workers, or in two consecutive groups of four
  workers at half length. The last two cases have equal total work.
  Include creation and joining in the process interval. Record every
  observation, even if preempted or throttled.

Compare process CPU measured with `RUSAGE_SELF` and
`CLOCK_PROCESS_CPUTIME_ID` to the sum of `CLOCK_THREAD_CPUTIME_ID`
differences inside the loops. The process interval encloses all the
thread intervals. Count separately when either process clock is **more
than 10 µs below** their sum. The margin exceeds the microsecond time
representation of the usage counters. Include worker-local
`RUSAGE_THREAD` as another diagnostic. Report medians of per-process
ratios and counts by treatment. Worker wall times can overlap and are
not a bound on process CPU time.

The kernel may share accounting between these clocks. Agreement is
insufficient to prove absolute accuracy. A discrepancy in the control
would justify caution about the CPU-based partition. It would not
justify a correction to any observed or predicted decoder time. The
clock control runs only here, without an i9 experiment.

## Rust completion check

The C experiment at CP48 found neither process clock below the worker
sum by more than 10 µs in 960 trials. It joins pthreads. The
[W3 first pass](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/integration_candidate/src/m3a/pipeline.rs#L239-L274)
instead leaves completion to `std::thread::scope`. The follow-up changes
only the join operation in a separate [Rust test](checks/scope.rs).
Retain the child’s original getrusage wrapper.

Use 48 shuffled blocks, seed 150185, a new local process for every
combination of implicit scope completion or explicit join, one or four
workers, and 2¹⁸, 2²⁰ or 2²² iterations per lane split across two phases.
Verify the wrapping product for every lane. Record elapsed time, summed
worker wall times and the caller's process CPU time immediately at return.
Read the process clock again once only the caller is listed under
`/proc/self/task`. Record the entire wall interval enclosing both
reads. Also keep total child CPU time from the parent, including startup
and exit. A total over worker wall times can exceed actual CPU demand.

Count cases where process CPU increases by more than **five times**
the elapsed time between the two readings plus 10 µs. Five is the
entire CPU mask, even though the VM quota is lower. A larger increase
cannot be explained by new CPU consumption within that delay alone.
Such an observation would implicate reporting time or a counter
inconsistency. Compare the two join modes and preserve every sample.
This is a measurement diagnostic only. No value enters pricing,
changes a clock or changes the decoder under test.

## Effect of observing a worker

The Rust follow-up at CP49 produced low process CPU totals with either
join mode. Four implicit-scope cases also exceeded the charge possible
during the read delay. The original C test reads each worker’s CPU clocks
inside the task. The Rust test only reads elapsed time there.

To isolate that difference, use a [single C binary](checks/clock_effect.c).
For each of 32 shuffled blocks (seed 150186), use a fresh process at
each combination of one caller, one joined worker or four joined workers,
and 2¹⁶, 2¹⁸, 2²⁰ or 2²² iterations per lane. Use the original C loop with
two consecutive phases at half length. Verify each result. In all cases
keep process CPU and elapsed clocks around both phases, and use monotonic
timestamps immediately inside the worker to time each loop.

Vary only additional worker observations around the loop in each phase.

| Setting | Worker readings |
|---|---|
| none | Neither CPU clock |
| entry | Thread CPU clock before |
| exit | Thread CPU clock after |
| thread | Thread CPU clock at both ends |
| usage | Thread getrusage at both ends |
| both | Thread getrusage and thread CPU clock at both ends |
| process | Process CPU clock after |

For each treatment report process CPU from getrusage, process CPU
clock, whole child CPU from the parent, elapsed time and summed loop
time. Compare each reading to the uninstrumented case within block.
Use median paired differences in ms, with 95% percentile bounds from
4,096 block resamples. A large rise in CPU reporting without a
corresponding rise in elapsed or summed loop time would indicate that
the act of observation affects the counter. This cannot establish the
cause inside a particular kernel or estimate actual decoder CPU usage.
Leave the raw decoder times untouched.

## Elapsed-time comparison

The CP50 intervention changes CPU reporting with little movement in elapsed
time. As a post-freeze diagnosis, construct the following W3 comparison
with **only** keys, layouts, predicted and measured elapsed times. Use
all 160 matched W3 VM walls and all 320 primary i9 walls. No position
is omitted. The original scores and transfer magnitudes are already
known. Do not fit a price, select a scenario, change a forecast or test
an adoption claim with this decomposition.

For a fixed host, input, decoder, chunk and layout let
E(t,m) = 100 ln(predicted time / measured time) at thread setting t
and boundary m. Let s be streaming. Compare 1 to 4 on both machines.
On the i9 also compare 1 to 10, 1 to 20 and 10 to 20. For each
lower and higher thread setting a and b and each of the five boundaries
report the following terms.

* Base = E(a,s).
* Stream scaling = E(b,s) − E(a,s).
* Boundary = E(a,m) − E(a,s).
* Interaction = E(b,m) − E(b,s) − E(a,m) + E(a,s).

Check that the sum is E(b,m). Report geometric mean forecast and observed
speedups from a to b, plus the error of this speedup in log units.
Report means by decoder and overall. Use 4,096 whole-corpus resamples
for percentile intervals on speedup error and interaction. No pairing
of individual trials across different registered panels is assumed.
The panels share inputs and arms, and the Wikidata prefixes overlap.
These changes can include algorithm, frequency and allocation effects
along with scheduling. They do not identify an isolated SMT price.
