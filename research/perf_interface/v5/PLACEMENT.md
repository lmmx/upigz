# Reading the placement control in the earlier W3 archive

This is a post-freeze **diagnostic**. The original W3 values, ordinary
ten- and twenty-thread chunk runs and the v5 results are already known.
The producer labels a further diagnostic setting `one-a-core-10`. It was
excluded from [the accuracy design](VALIDATION.md#earlier-w3-qualification).
Record this procedure before looking at those rows. This will supply
neither another accuracy score nor a correction to any forecast.

Use the pinned archive at
`832366c2:i9-qual-overnight/20261227T013206Z.tar.gz` and the producer at
`15649f7f:bench/i9_qual_overnight.py`. Check the 40 diagnostic starts.
Keep all four passes and all 40 timed rounds, removing round zero as in
the harness. Check the arm names, output validity, chunk sizes,
track, count, round order and pairing of call and inclusive records.
Report separately on M3a, M1 and M0 branchless. Keep both A/A copies
as controls. Check the six-arm schedule including the unmatched M0
master, without scoring it.

For each combination of four corpora, three arms and three boundaries
(stream, 4 KiB fresh call and the same call including release), report
the following ratios of median walls at the corpus's default chunk size.

* Ordinary ten threads divided by ten threads with the restricted CPU
  mask. A ratio above one favors the mask.
* Ordinary ten threads divided by ordinary twenty threads. Repeat with
  the mask as the numerator. A ratio above one favors twenty threads.
* Compare the unmasked scaling ratio to the frozen central prediction
  and to the separate no-SMT and no-scheduling reruns. The masked
  placement has **no** matching forecast.
* Recheck the ratio from ten to twenty at quarter chunks. Preserve the
  smaller chunk sizes even on the small inputs.

Form ratios after pooling the rounds of the selected passes. Report
pass sign counts and 2.5% and 97.5% quantiles over all 256 ordered
resamples of four **whole** passes with replacement. These are a
stability check with very little independent information. They do not
alter the preregistered 4,096-draw resampling or count the overlapping
rows again. Show how far the two A/A replicas move relative to M3a.

The producer derives an affinity mask from each core's smallest
logical CPU index and applies it to the entire process with `taskset`.
It does not pin a worker per core. The saved start records omit the
command line and do not prove where a worker ran. The mask also affects
the caller and writer. A difference can include migration, co-runner
placement, competition with the caller, frequency and OS scheduling.
Changing the thread count also changes the partition of tasks and
launch work. Whole-start counters cannot quantify any one arm. Use
these observations to discriminate large explanations only.
