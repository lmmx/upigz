# Combined validation · quality failed

[Design frozen at 19947f4](VALIDATION.md) ·
[replay ledger](panel-vm/ledger.txt) · [complete review](panel-vm/review.json)

All 2,256 children parsed. They ran for 351.03 s across 24 blocks,
using logical CPUs 0–3 of a five-vCPU EPYC VM with a four-CPU quota.
The cgroup throttle counter increased once in zero-based block 4.
That veto alone rules out a clean verdict. **The panel also failed
101 quality checks without any quota test.** Both output maps are
empty. No timings were dropped. Neither a replay nor the following
sensitivity analysis changes the decision.

|Family|Arm × phase series|Failed checks|A/A p90 flags, both clocks|
|---|---:|---:|---:|
|Thread controls|32|10|15|
|Private walk|18|14|12|
|Handoff|12|7|4|
|Mixed service|24|25|24|
|Page phases|24|45|24|
|All|110|101|79|

There are 33 elapsed and 13 CPU stability failures, 34 elapsed
and 19 CPU absolute A/A precision failures, and two median ratio
failures on base-page first write. Several can refer to the same
series. The 79 flags are separate, out of 84 clock comparisons.
No coverage, residual or accounting gate failed. The new controls
made a specific measurement problem smaller without making the
full instrument reliable.

* Four-worker plain process CPU / summed busy wall reached 1.189
  short and 1.011 long with yield. Across all eight controls,
  E/A medians ranged 0.977–1.056 elapsed and 0.975–1.039 CPU.
  Yet short four-worker median absolute A/A wall error was 13.12%,
  p90 40.93%. Exit accounting and repeatability are separate.
* O/A handoff median wall ratios were 0.978–1.023. At 6,400 tickets
  the shared signal A/A median absolute wall error was **18.42%**,
  p90 **67.65%**, versus 3.63% and 11.07% for broadcast. The
  development choice did not generalize even at the same width.
* Every mixed cell missed wall precision. In the team cases all four
  workers claimed jobs but one claimed up to 47.75% in one inside
  sample. Ordered publication can interact with imbalance, even when
  every byte is correct. None of the 12 page phases had quiet tails
  on either clock. Never collapse first write, rewrite and release.

## Which identity broke?

The table gives absolute percent discrepancies between the equations
and central observations. All clocks and mirrored spreads are in
the ledger. These are diagnostics on refused data. The 15% reference
cannot be used to declare success.

|Challenge|Cases|Median wall|Worst wall|Median CPU|Worst CPU|
|---|---:|---:|---:|---:|---:|
|Longer walk, new cycle|2|4.34|5.28|3.72|5.27|
|More handoffs|2|1.87|1.92|1.08|1.25|
|Queue plus walk|8|7.04|89.50|6.26|90.59|
|All|12|4.98|89.50|4.68|90.59|

A single active worker in a pool of 20 gave signed wall residuals
of **−89.50%** for one tour and **−83.03%** for four. The third and
tenth mirrored-pair residuals at one tour were −89.25% and −87.74%.
The analogous CPU result was −90.59%. All A samples in all three
single regimes have exactly 60 tickets per worker and 1,200 returns.
For each block form (four tours − zero)/(one tour − zero). The
median ratio is only 1.098 elapsed and 1.086 CPU. The denominator
was positive in every block. A steady single-lane walk misses a cost
associated with returning to each private chain after other work.
This observation motivates the [new ownership and first-tour
test](return_path/PLAN.md). It does not identify a cache level.

For ordered bursts the outside four-tour residual reached −21.08%
wall. The same case's mirrored spread crosses zero. A small central
discrepancy or a correct sign in a noisy series is insufficient
evidence for transfer. In particular, there is no new explanation
of CP56 in units of nanoseconds per mutex hold.
