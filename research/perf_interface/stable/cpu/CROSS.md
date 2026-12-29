# Does interleaving improve observer precision?

Use a disjoint synthetic case registry after [the longer train
study](TRAINS.md). Its 64-short-wave yield median absolute A/A wall
error was 14.69%. The 16-long-wave error was 5.63%, with nine blocks
showing an increment in guest quota throttling. No mechanism qualified.

Compare order *within* an issuer process. Each process has four
separately timed treatment arms. A and B are identical plain jobs,
E reads the worker CPU clock just before yielding, X around its loop.
Use the exact [launch implementation](probe.c) with four pinned workers
and a yield in every worker. Each arm owns **eight windows** of fresh
worker lifetimes. Every window runs 24 short waves of 2¹⁷ iterations
or four long waves of 2²¹ iterations. All threads exit and join in
their own windows. Retain all individual sample records. Distinct
windows can share warm state in the issuer and pthread library.

The two designs differ in ordering only.

* **Grouped** runs all eight windows per arm before changing treatment.
* **Crossed** runs two complete balanced Williams squares. Starting with
  labels 0,1,2,3 take rows 0132, 1203, 2310, 3021. Each label has
  each ordinal position and is immediately preceded within rows by
  each other label equally often.

Each 24-block panel uses twelve hash-shuffles and their exact reverses
(seed 87621). Match the treatment permutation between grouped and
crossed for each size. Shuffle the four process cases within each
block. Use one child per case. Capture CPU and both elapsed clocks
for its entire measurement, including resets and sample emission.
Capture the parent's change in RUSAGE_CHILDREN across the whole
child. Store throttle counter changes around each process. Allow
80–150 seconds on the VM plus lock wait for 96 processes,
3,072 windows and 172,032 fresh worker lifetimes.

## Decision rule fixed before observation

For every raw window require the original structural, dual-clock,
fault, placement and CPU positivity checks. Require nonnegative
process minus issuer minus worker lifetime CPU on every E and X
window. Check the enclosing interval separately for dual clocks,
major faults, positive CPU and usage, and containment of summed
process times and elapsed windows. Require ≥22/24 joint CPU
ceiling and getrusage checks for each window position of each arm
in each case, and for enclosing intervals. Report any structural
failure as a refusal and keep the files.

The new per-arm observation is the **sum of all eight nonoverlapping
windows**. No samples are dropped. It estimates time spent in that
arm across the train. It cannot estimate isolated latency or replace
the independent fresh-child panel. Require all stated [original
gates](PLAN.md) on the 24 totals in every arm, including coverage of
summed busy spans. Require [the same added A/A condition](TRAINS.md)
on B/A for both clocks. Separately report per-position instability
of uncombined intervals. Quota throttling anywhere withholds a
clean VM verdict. Report all quality failures and never export prices.

Primary comparison per length is the median absolute error of B/A
on wall at crossed minus grouped. Claim improved wall precision
only for a negative difference at both lengths. Require both crossed
lengths to pass and no VM throttle to recommend the design. Report
equivalent CPU changes and observer shifts regardless of verdict,
plus enclosing overhead and tails. No repeats, reweighting or further
rescue planned.
