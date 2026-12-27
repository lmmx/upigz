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
