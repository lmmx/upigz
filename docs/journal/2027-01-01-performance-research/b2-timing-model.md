# B2 — Predictive timing-model overhaul

**1 January 2027 · Model inquiry, no new validation yet.**

The [performance-model page](https://lmmx.github.io/upigz/benchmarks/performance-model/) has accurate prospective storage evidence: the two-layout v2 streaming RSS forecast showed approximately 0.54% mean absolute percentage error across six multi-thread cells. This does not validate elapsed time. The frozen 0.1.3 fresh absolute forecast's relative timing error was 8.08% through 10 workers and 14.68% across all nine cells (converted from throughput to time); the model underestimated SMT benefit. For 0.1.5 streaming the two predicted time savings of ~6.5–6.7% became ~12.3–12.7% measured; mean relative absolute error of the time ratios is 6.75%. Sixteen prices are invalidated, eight stale; CLI i9 absolute and Silesia fresh forecasts are missing.

Audit each price against current work, exact source/build, and calibration scope; reuse a price only when evidence supports transfer. Develop a projection for actual exposed wall time, combining resource demand, critical-path/scheduling and delivery/first-touch costs, and physical-core/SMT scaling. Compare prospective timing accuracy with a per-byte and fixed-cost-plus-rate baseline. Hold out disjoint file shapes, sizes, expansion ratios, concatenated inputs, generic/native builds and 1/2/4/10/20 workers; report signed bias, error, uncertainty and direction separately from fits and RAM. Coordinate with the separate hardware instrumentation, but a useful VM-tested checkpoint need not wait for i9 data.

A [preregistered VM evaluation on 120 held-out cells](https://github.com/lmmx/upigz/pull/2#issuecomment-8279312392) now tests the published release across eight held-out files, three contracts and five worker counts, against two bytes-only baselines. Preserve those initial predictions and evaluation rules: no fitting, dropping files or changing intervals after measurement. Respect host oversubscription at 10/20 workers and report that scope apart. Re-use common data where valid instead of duplicate tests; use the next real result to choose whether a more complex model earns its use. Return reproducible code, price lineage, known gaps and a short ranked set of prospective optimisation opportunities.

## Evidence and stopping rule

Start from the exact published release, pin the source and build configuration, and keep each inquiry on its own branch. Record counted work separately from timing measurements, forecasts and unknowns. Freeze predictions before implementation or held-out timing. Use matched default/JCC32 layouts, exact output/error parity, writer recovery, constrained-memory and portability controls as applicable. Preserve negative results and frozen verdicts. Reassess at approximately 60 minutes; stop by 90 minutes if no substantial falsifiable mechanism remains. A measurement-infrastructure project can finish with a tested checkpoint and precise physical handoff, without waiting for the workstation.

A VM screen is not a physical gain, an accurate RAM prediction does not validate a wall-time model, and neither implies a release. Independent review, registration and normal qualification are required. Coordinate with the shared workstation and do not interrupt active runs or delay already qualified releases. Routine work needs no repeated owner sign-off; correctness and evidence integrity are non-waivable. Judge performance trade-offs proportionately, preserving the original verdict.

## Original investigation brief

Improve upigz's actual timing model from published 0.1.5, separately from production optimisation and the new measurement instrumentation task. The storage model was exceptionally accurate but timing validation is limited: 0.1.3's fresh absolute timing error was 8.1% through 10 workers and 14.7% overall; 0.1.5's two streaming predictions underestimated the time savings by roughly half. Sixteen prices are invalidated and eight stale. CLI and Silesia fresh have no frozen i9 forecast.

Audit each price and count against exact release lineage, build scope and existing measurements. Refit only with legitimate calibration evidence; explicitly mark unknown terms. Build an overlap-aware work-to-wall-time projection across direct and parallel decoding, contract-specific allocation/delivery and physical-core/SMT scaling. Test against a bytes-only and simple scaling baseline. Freeze absolute timing and comparative predictions on disjoint corpus shapes, sizes, expansion ratios, concatenated inputs, generic/native builds and 1/2/4/10/20 workers. Report prospective relative error, bias, direction accuracy and uncertainty separately from fitted/retrospective results and RSS predictions. Produce an executable validation/export path and ranked optimisation leads showing expected exposed savings.

Use VM evidence honestly, prepare a reviewed-ready physical calibration handoff where needed, and coordinate with the counter instrumentation without depending on it to finish. Reassess at 60 minutes; by 90 push a useful tested model checkpoint or explicit STOP. Do not delay direct-decoder qualification or occupy the i9 yourself.

## Readback, 1 January 2027: two models, one carried forward

Both were registered, frozen and scored today on published 0.1.5, x86-64-v3 unless said, at 1, 2, 4, 10 and 20 workers,
fresh, streaming and command. Each ran on its own 4-CPU cloud machine. Neither touched the i9. Both frozen forecasts and
both scores stay as recorded.

| | Stage model ([PR 101](../2027-01-01-timing-model/README.md)) | Wall-time model (`research/015-wall-time` at `f171f119`) |
|---|---|---|
| Forecast frozen | `9a1cee12` | `d9984e92`, then `b4eeab8d` for two more files |
| Unseen files | 8 real | 7 generated, 3 builds, then 2 real |
| Results | 120 | 315, then 30 |
| Median error | 5.4% | 15.1%, then 21.0% |
| Mean error | 9.7% | 18.7%, then 22.5% |
| Its own rule | **Failed**: best on 6 files, 7 needed | **Passed**: beat both baselines on mean error |

- **Checked:** the wall-time branch's first forecast was pushed before its unseen files were timed (33 s, by GitHub's push time and the data's own clock), its digest is the one it
  states, its 13 tests pass, and its full replay gives the same scores.
- **The columns can't be ranked,** because the files differ. So, by a
  [rule posted first](https://github.com/lmmx/upigz/pull/2#issuecomment-8281081700), the wall-time code was fitted on the stage
  model's 7 priced files and scored on the same 120 results. Median error 9.6% against 5.4%, mean 13.7% against 9.7%, and
  it was better on 2 files of 8. This is retrospective, as those times were already published.
- **Decision:** the stage model is carried forward, and will be refitted on 0.1.6. The other has almost no bias (+0.5%
  against −6.7%) and does better on one worker and on jars that hardly compress, so it is worth a look when those are
  worked on.
- **Its lead on a 10% cut in each service** (`exposure.json`) is a scenario. The stage model's own version of that question
  failed a direct test today ([B1](b1-hardware-observations.md)), so neither should choose a change by itself.
- **Its i9 transfer test** isn't carried over: the one i9 recipe times and scores real files instead.
- **Still missing:** why some literals cost several times more than others, and any timing by stage on the i9.
- **Later the same day, 0.1.6:** the refitted stage model met the same rule, best on 7 of 8 new files, 6.3% median error.
  The literals that cost several times more were real literals beside bytes stored uncompressed, priced as one. ([Result](../2027-01-01-timing-model/README.md#016-later-the-same-day-the-rule-is-met).)
