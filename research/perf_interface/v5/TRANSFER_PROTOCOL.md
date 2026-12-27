# Reading the two supplementary VM studies

The [forecast and original design](VALIDATION.md#supplementary-vm-panels-on-familiar-inputs)
were sealed at CP28. The main VM and i9 results are already known.
This note specifies additional diagnostics **before reading the
restarted supplementary trials**. Do not change the scores, intervals,
prices or decisions. The supplementary studies reuse familiar inputs.

## Interrupted collection

The analysis VM disconnected during `matched_w3`. The partial
directory contained 694 trial lines and no completion receipt. It was
moved to separate scratch storage with checksums. No rows from this
attempt enter analysis. Restart the entire schedule at step zero with
the original seed, in a new directory. Run `matched_waves` separately
with its original seed. Require both build identities, the five recorded
machine characteristics (OS and kernel, CPU, quota, cache-sharing
labels and THP setting), input hashes, order and exactness. A restored
guest with matching labels can still run on a different physical host.
Treat these measurements as a separate session.

## Transfer of W3 times

For each of the 160 matched W3 wall positions, use the ratio and two
error factors already specified in the design. At each host use the
original cluster draws from that host's score. For the measurement
interval on i9 / VM, take the 2.5th and 97.5th percentiles of the 4,096
ratios of the independently resampled medians. Do not pair individual
processes between machines. Count whether the forecast ratio is
inside the measurement interval as a diagnostic of timing uncertainty
alone. Compare the sizes of the two factors using absolute log error.

Partition the transfer residual using [the API accounting identity](ATTRIBUTION.md).
Use 100 times natural log and take i9 minus VM. The terms are changes
in modeled work / process CPU, measured concurrency / modeled
concurrency and, for inclusive endpoints, modeled / observed
multiplicative release uplift. Verify that their sum is the log of
the transfer error factor times 100 on every row. The terms represent
discrepancies in these proxies. They do not identify a causal CPU,
allocator or OS effect.

## Portability of directions

Match direct pairs by both full endpoint keys in order and by layout.
Do not infer missing pairs, reverse a pair or replace a direct observation
with another batch. Two disjoint comparisons of studies are possible.

* `matched_w3` against the primary archive yields 80 M3a/M0 ratios.
  Preserve the W3 registration's warming, repetition and boundary rules.
* `matched_waves` against the W6 archive yields 32 ratios. Ten are W6
  versus W3 stream, ten are W6 versus W5 high stream, and twelve are W6
  versus W3 fresh guard including release. None involve the invalid
  stored route. The W6 stream protocols differ between machines. Report
  these results as exploratory. Do not count cross-panel W5/W3 as direct.

Show when both measurements resolve, when the measured signs differ
and when both forecasts call. Compare the predicted change in the B/A
ratio across machines to the measured change. Form measurement draws
for each B/A within its own matched cluster, then divide the two hosts'
draws (i9 over VM). Use the same percentile rule as for walls. A change
in sign is resolved on both hosts only if both original ratio intervals
exclude parity in opposite directions. The interval on the ratio of
ratios addresses a different question about the magnitude of change.
No multiple-testing adjustment is made. Counts across these studies
cannot be added to the original score denominators.
