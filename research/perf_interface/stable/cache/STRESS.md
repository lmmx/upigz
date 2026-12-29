# Prospective same-work precision check

CP59 chose 2²³ dependent loads in verified THP by [the original
rule](PROTOCOL.md). Its worst same-work p90 was 29.33%. This check
tests whether extending a fixed walk or interleaving its controls
closer together improves repeatability on a different random cycle.
Neither check can produce a calibration. No decoder data are read.

Use CP58's exact binary source, all three A, B and O arms, 128 KiB,
1/2/4 lanes, THP, new chain seed 5723, 24 blocks, fresh process per
arm. Cross 2²³ and 2²⁵ loads with these two schedules.

* **Grouped** means an adjacent triplet of A, B and O in permuted
  order. At most one other child separates A and B.
* **Separated** uses the same six size/width and three within-case arm
  permutations as grouped. Transpose the six triplets to three passes,
  giving 5 or 11 intervening children between A and B.

Seed 5724, pair index and label determine each SHA-256 permutation.
Permute the order of the two schedules, then reverse the entire block.
Use the same VM-only restriction and check every sample and arm under
the [previous rules](PROTOCOL.md). Record lock-independent elapsed
runtime and quota throttling for each block. Expected runtime roughly
90 seconds for 864 observations, plus lock wait.

Apply the same pass-first, minimum worst-width/clock p90 criterion,
breaking exact ties by shorter work then grouped. A refusal at any
width disqualifies a schedule-length pair. Withhold the recommendation
if all fail. Also flag every width/clock with median absolute B/A
error above 8.5% or p90 above 15%, matching the proposed interface's
precision and tail diagnostics. These extra flags do not revise CP59.
Retain all failures and both precision distributions. Compare durations
before adopting any longer walk. A grouped win may reflect shared
local drift. It does not imply absolute accuracy or transfer to an i9.
