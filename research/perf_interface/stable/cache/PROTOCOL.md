# Cache probe development on the analysis VM

Record all 24 blocks before comparison. No decoder, archive input, system
calibration, hardware dispatch, timing-based retry, minimum-of-runs
selection, dropped samples or coefficient updates. This is probe development.
Its cell and chain seed are reserved from prospective validation.

## Design

One 128 KiB private random cycle per pinned lane. Cross 4 KiB base pages
and verified 2 MiB anonymous THP with 2²⁰ and 2²³ dependent loads per lane.
The working set stays 128 KiB even for THP. Use 1, 2 and 4 distinct vCPUs
in ascending affinity order. Chain seed 5721, plus lane ID times 2³².
Each arm runs in a fresh process.

* A and B have identical arguments and work. B measures repeatability.
* O adds per-lane raw wall and thread CPU reads bracketing the walk.
  The outer wall and process CPU boundaries are identical in all arms.

Each of 12 SHA-256 permutations of the 36 cells, keyed by 5722 and
the pair index, is followed by its reverse. Run all 864 children on
the VM, with no artificial load or pre-spin. Save every raw row and
record cgroup throttling. This experiment does not satisfy the i9
environment protocol. Neither successful nor failed cells export prices.

## Decision rule

Apply the [frozen](../../independent_i9/README.md) measurement checks
to **each** arm. Require full work, backing, nonnegative integer fields,
no major faults, positive elapsed, raw and monotonic agreement within
1% plus 3 μs, positive CPU and getrusage. Out of 24 at most two may
miss either CPU capacity (1.1 × lanes × elapsed plus 50 μs) or
CPU/usage agreement (10% of CPU plus 20 μs). Elapsed and CPU separately
must have median ≥ 1 μs, MAD ≤ 15%, chronological and alternating
whole-pair half gaps each ≤ 20% of the median.

Additionally require both paired B/A and O/A median ratios within
[0.85, 1.15] for elapsed and process CPU. For O require positive nested
spans and [0.85, 1.5] median process CPU coverage of both summed walk
wall and summed thread CPU. Report the fraction of the enclosing
lane-time occupied by inner spans. These diagnostic reads can themselves
affect accounting.

A mechanism must clear all checks at all widths. Among those, prefer
the smallest worst-case p90 absolute same-work error |B/A − 1| across
widths and clocks (22nd of 24 paired ratios sorted by absolute error).
Break exact ties by shorter walk, then base pages. If none qualifies,
report the smallest worst error descriptively and withhold selection.
Preserve the entire matrix including refusals. VM selection is a
recommendation for validation, insufficient for hardware clearance.
