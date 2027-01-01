# A1 — Fresh-output allocation and first-write costs

**1 January 2027 · Inquiry, no new candidate yet.**

On the [physical 0.1.5 qualification](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-i9-qual-0.1.5/rerun-result.md), 10-worker Wikidata fresh output is about 25% slower in elapsed time than streaming (7.677 vs 9.569 GB/s), despite very similar occupancy. Peak RSS is 303.75 vs 59.375 MiB and minor faults about 68k vs 5.5k. The returned owned output has an unavoidable residency cost; the gap does not establish that every fault or byte is avoidable.

[The previous huge-page experiment](https://github.com/lmmx/upigz/commit/aacfef69db7a2ed057cbeb17c7cd97411a522bc2) predicted 3.45 ms saved but delivered small uncertain VM effects and a large memory increase (308 → 564 MiB). Under 840 MiB limits, stock succeeded 12/12 times on valid concatenated inputs and each experimental variant failed 12/12, reproduced three times. Do not repeat this method.

Count necessary ownership, first writes and pages separately from redundant initialization, allocator growth, copying and reclamation. Prospectively price safe alternatives that preserve owned-vector API and direct placement; prove live storage obligations where relevant. Require byte/error parity, memory-constrained concatenated-member guards, multiple corpus sizes and D/J layouts at 1/4/10/16/20 workers. Target credible ≥10% fresh improvement without hiding a regression in other contracts. Avoid direct decoder, thread-start fix, parallel entropy and streaming-scaling source conflicts.

## Evidence and stopping rule

Start from the exact published release, pin the source and build configuration, and keep each inquiry on its own branch. Record counted work separately from timing measurements, forecasts and unknowns. Freeze predictions before implementation or held-out timing. Use matched default/JCC32 layouts, exact output/error parity, writer recovery, constrained-memory and portability controls as applicable. Preserve negative results and frozen verdicts. Reassess at approximately 60 minutes; stop by 90 minutes if no substantial falsifiable mechanism remains. A measurement-infrastructure project can finish with a tested checkpoint and precise physical handoff, without waiting for the workstation.

A VM screen is not a physical gain, an accurate RAM prediction does not validate a wall-time model, and neither implies a release. Independent review, registration and normal qualification are required. Coordinate with the shared workstation and do not interrupt active runs or delay already qualified releases. Routine work needs no repeated owner sign-off; correctness and evidence integrity are non-waivable. Judge performance trade-offs proportionately, preserving the original verdict.

## Original investigation brief

Start from exact published upigz 0.1.5. Fresh output on i9 Wikidata at 10 workers delivers 7.68 GB/s vs streaming's 9.57, despite ~94% occupancy in both. Fresh has ~68k minor faults and 304 MiB RSS vs streaming's ~5.5k faults and 59 MiB. The previous huge-page intervention failed badly on constrained concatenated inputs: ~256 MiB additional peak memory and 12/12 failures where stock succeeded. Do not repeat it.

Quantify necessary output ownership/first-write costs versus avoidable initialization, copying, allocation, growth and reclamation. Work on safe output lifetime/placement mechanisms only, preserving the caller's owned-vector API, exact error semantics and bounded memory. Price and freeze a plausible improvement before implementing. Test concatenated members under tight memory limits, varied corpus sizes and matched layouts, including 1/4/10/16/20 worker guards. Do not overlap the direct-decoder, thread-start crash fix, parallel entropy or streaming-scaling tasks.

Target ≥10% fresh-output gain where the cost is exposed, without memory regressions. Reassess at 60 minutes and stop by 90 if no independently credible gain remains. Push reproducible evidence and a separate exact-head handoff or STOP. No i9 slot before independent review.

## Readback, 1 January 2027: STOP

- **Head:** `research/owned-output-costs-015` at `c3e2a8b9`, from 0.1.5. No production file changed.
- **Frozen first** (`27096878`): assembling overflow buffers earlier when members are concatenated, forecast at 1.17 and 1.26 times the throughput in its two named cases.
- **Observed on a cloud machine:** neither case cleared both build layouts, and no comparison inside one executable excluded no change. Peak memory rose by 51 to 87 MiB on a file with an empty last member. Of 47 tight-memory runs that 0.1.5 completed, the trial failed 42.
- **What it settles:** on a single member, 65,524 pages of the caller's own result explain almost all the extra faults. There is no spare copy or resize there to remove.
- **Decision:** closed after about 25 minutes. Don't reopen it without a mechanism for the single-member case. These are the study's own figures, and weren't re-run.
