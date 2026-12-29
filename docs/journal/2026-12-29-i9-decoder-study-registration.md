# upigz against its competitors on the i9 (registration, 2026-12-29)

**Frozen before any physical data on this comparison.** This note registers a study that is already frozen and
independently reviewed. It changes nothing in it.

- **The study:** `bench/decoder_study` at `f3074c1e5d76263daed1881b44e59b620bf832be` (branch `bench/decoder-study`). The
  SHA-256 of its `freeze.sha256` is `3551b45cfbf86cd185f784b2c1f8513ef6e9595631c2a18cfa1daa1012d1bbd2`.
- **Its rules:** `PROTOCOL.md` at that commit governs. Its review and handoff are `REVIEW.md` at
  `44ca8604208913870dc27d2d2d24badf1a75216c`.
- **Authority:** Louis asked for this one run, behind W5 and under the shared lock, on 2026-12-29.
- **Kind:** a descriptive comparison (RULES C1a). It adopts nothing, changes no default and claims no record.

## The question and the decision rule, restated

Does the repaired M3a take less time than **both** rapidgzip 0.17.0 configurations (4 MiB default and 512 KiB chunks)
on `wd-256`, one unindexed member, with ten logical CPUs on ten physical cores, on the warmed counting sink?

- **Yes,** if both paired 95% intervals of rapidgzip time over repaired time lie wholly above 1. **The reverse,** if both
  lie wholly below 1. **Inconclusive** otherwise.
- **The decision is withheld** if the primary panel's A/A interval leaves [0.95, 1.05], outside load leaves
  [-0.1, 1] CPUs, or fewer than 90% of clock samples are within 10% of the median.
- **The attempt is aborted, with no score,** on any wrong output, unexpected exit, 30 s hang, missing sensor, sampled
  temperature of 90 C or more, any rise in the CPU's throttle count, or 45 minutes of collection.
- Every other panel is descriptive. The four output contracts (`fresh`, `stream`, `reuse`, `cli`) are never pooled or
  compared across. A counting-sink rate is not a delivery rate.

The study estimates about 30 minutes of collection. Its cap is 45. Building comes first and is not in either figure.

## How it runs

`just submit bench-i9-decoder-study`, by the shared runner, after W5. The recipe (`.just/i9-decoder-study.just`):
- makes a separate clone at exactly the study's commit and checks the freeze, so the manifest records that commit;
- follows the reviewed handoff: inputs, build, build receipt, the study's tests, then the one collection with its scorer;
- asks the study's own host and sensor checks before building as well, and idles two minutes after the build;
- uses the machine's NASM and CMake, or prepares pinned ones in the cache.

A REFUSED outcome means that it stopped before the collection started, so there is no data and the attempt is not spent.
Anything after that point spends the attempt. There is no retry.

## A known risk, stated before the data

The throttle rule is strict, and this machine has thrown throttle events in long runs. The repaired M3a run recorded
them in 7 of its intervals over 105 minutes, and W6's in 19 over 329 minutes. The calibration of 29 December, about five
minutes, had none. At those runs' rate, half an hour would more likely than not include one, which would end the attempt
without a score. This study may load the machine less, because it hashes every output on one thread. The rule stays as
frozen.

## Second attempt (added after the first, before any data; not authorised yet)

The first attempt stopped before its first decode (`2026-12-29-i9-decoder-study-result.md`): zero decodes and zero times,
so nothing in this addition could be steered by data. A second attempt runs only if Louis approves it.

- **Unchanged:** the study, its commit and freeze, the question, the decision rule, every gate and the caps.
- **Changed, in the recipe only:** it picks a `python3` that has every function the study uses, and before the attempt it
  runs the study's own exact checks on `heldout-docs` at 1, 10 and 20 CPUs and all 324 damage probes. Their times are
  neither printed nor kept. A failure there is a REFUSED, with no attempt spent.
- The two idle minutes come after those decodes. The attempt begins when the study's collection starts, and a failure
  from then on spends it.
