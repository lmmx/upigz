# v5 freeze and validation design

This supplements the [preregistration](../V5_PROTOCOL.md) with the computational
details for the model in [MODEL.md](MODEL.md). The center and every perturbation
use calibration prices or explicit assumptions. The commands below must be
run in order. Time a new evaluation input only after committing and pushing
the forecast. Read historical measurements only after the same checkpoint.

Before pricing, the [block audit](README.md#reproducing-the-independent-inputs)
removed one of the 11 collection inputs because its payload overlapped
`source`. All fits and sensitivity calculations below use the remaining
ten. A fresh set of `cal5-prose` traces replaces `source-small` in the
processor calculation. No target timing entered this choice.

## Decision rule

The absolute target is strictly below 15% median absolute **wall** error.
For each call or inclusive boundary let x and y be predicted and observed ns.
Wall error is 100(x/y − 1). At fixed payload the throughput error is
100(y/x − 1). Report the median absolute wall error, signed median bias,
90th percentile absolute wall error, mean absolute throughput error and
interval coverage. Layouts use the same central forecast. Show each layout
independently as well as the pooled row median.

Use R = wall(B) / wall(A), so R > 1 favors A. For every contrast first
divide the two predictions in the **same** scenario. Correlated errors
can cancel. Never form a paired band by dividing endpoints of two absolute
bands. Use these perturbations in the simulator, including redispatch.

| Source | Sensitivity |
|---|---|
| Calibration influence | Omit one complete calibration input, refit each hot service and reprice all cells, ten times. For a traced input also drop all its paths and recompute processor transfer. |
| Calibration prediction error | For each of ten calibration inputs, apply that input's measured/predicted stage-total ratios from the omitted-input test jointly to the center. These scenarios cannot change the center. |
| Frequency | 0.95 and 1.05 times the active clock. |
| Prediction | 0.75 and 1.25 times branch losses. |
| Memory service | 0.75 and 1.25 times cache loss, 0.85 and 1.15 times bandwidth, half and double the displaced fraction, and one fill per isolated miss. |
| Scheduler | Half and double launch costs, separately half and double coordination prices. |
| Allocation | Page costs ±25%, release at half and double, plus half and double transferred THP costs and an uncontended THP scenario on the i9. |
| Speculation | Skip the discarded candidate jobs. |
| CPU transfer on i9 | Half and 1.5 times the signed VM-to-solo-i9 component difference. |
| SMT on i9 | Half and 1.5 times the additional paired-worker penalty. |

For each source use the largest absolute move in log wall or log R. Use
the 90th percentile instead of the maximum for the two empirical sets of
ten calibration perturbations. Combine different sources in quadrature,
including a minimum allowance of −log(1−0.085). Exponentiating the symmetric
log range covers at least ±8.5% and makes swapping A and B reciprocal.
These are **sensitivity bands**. They have no guaranteed confidence level.
The individual factors are stress assumptions chosen before evaluation.

The three recomputed transfer sheets are in `transfer_omissions.json`.
If an omitted input supplied the only trace of a symbol, that fold uses
the untraced-service rule in [MODEL.md](MODEL.md), including for proxy
users of the symbol. Nothing is borrowed from the omitted path. The
seven inputs without traces affect only the hot-service fits.

Predict A faster when the lower bound exceeds one. Predict B faster when
the upper bound is below one. Otherwise abstain, including equality.
Report correct calls / calls, number called, abstained, expected, missing,
raw central-direction accuracy, median absolute ratio error and absolute
speedup error in percentage points. Mark zero calls unmeasured. Keep
the 80% CP11 point threshold. Give a Wilson interval as a descriptive count
summary. It assumes independence, which repeated measurements lack.
Give a second interval by resampling whole corpora including all associated
threads, layouts and boundaries. A high point estimate with sparse calls,
few input families or unresolved measurements cannot establish reliability.

Separate the stream triangle, high-thread fresh, chunk-size, low-thread and
broad anchor panels. Report both the **observed** and the **predicted**
subsets within a factor 1.10 of parity. The first is a retrospective test of
hard cases. The second tests which cases the model itself thought were close.

Removing one mechanism at a time is a separate diagnostic. Never select the
best ablation as a new center, add up marginal savings or use these reruns
to change a price after freezing. The i9 calculation has 61 scenarios including
13 diagnostic removals. The VM has 52 including 11 removals.

## Fixture, freeze and independent local experiment

Use Python 3.12 with the library versions in the seal. From the interface root
recalculate into a new directory. The freeze needs only committed calibration
and semantic data. No live decoder or receipt is queried. A reprice can take
several minutes. The evidence directory is read-only after the checkpoint.

```sh
export OPENBLAS_NUM_THREADS=1
python3 -m v5.freeze /tmp/repriced-v5
diff -qr evidence/v5/frozen /tmp/repriced-v5
python3 -m v5.frozen
bash i9_calibration/run_i9_cal.sh --dry-run --v5 evidence/v5/frozen/i9/cp11.json
```

The SHA-256 seal pins every price, scenario table, wall prediction, path
partition, pair and CP11 export. It also covers split guards, registration
identities, computational source and the calibration evidence. The offline
scorer checks the v5 export against the 223 original aliases and 149 contrasts.
It uses the CP11 process identities and freshly generated synthetic data.
The v5 option cannot submit a measured grid.

Build and run only on the matching local analysis VM after the checkpoint,
using the input directory from [README.md](README.md). No i9 job, queue or
benchmark driver is involved. The new-directory guard prevents mixing runs.

```sh
python3 -m v5.validate_vm build /tmp/v5-child
python3 -m v5.validate_vm collect /tmp/v5-child "$CFAR_CORPORA" /tmp/v5-validation
```

Use the unchanged child from the registered W6 commit, with the W3 and W5
crates it pins. Use two locked builds, x86-64-v3 and the same target plus the
32-byte JCC layout. Check SHA-256 against the manifest in a separate process
for each layout and each of 158 calls. Check the independently obtained output
hash and length again in every timed process. Stream uses two warmup calls,
three measured calls on shared scratch and an untimed hash. Fresh uses one new
process, one call and separate teardown. Use call plus the release from the
**same process** for the inclusive boundary.

Generate 12 complete blocks with seed 150181. Within corpus and mode,
shuffle the arms, include a same-arm replica of W3 M3a t4 / 256 KiB and
randomize each pair of layouts. Mirror the entire list on the following block.
The 4,080 process design contains 288 A/A repeats. Store every sample and
the full order, including throttling and involuntary switch diagnostics.
No outlier is removed. The six independent seeds in the input split do not
remove possible similarity to the training generators.

## Statistical units

Compute each central observation as the median of all applicable API samples
or of per-process inclusive times. Bootstrap the **ratio of medians** using
4,096 resamples of whole matched clusters, preserving all calls within a
process. The VM cluster is a shuffled block and its mirror. For the primary
physical panel use the original batch with all rounds and matched arms.
Keep the secondary data separate. Use the 2.5th and 97.5th percentiles
as a measurement interval. If fewer than two clusters are available,
leave the interval unavailable. Report evidence for a direction only if the
measurement interval excludes one. Show the raw sign as well. A measured
tie cannot win. No confidence interval here adjusts for multiple tests.

An A/A sample is a noise control. It cannot improve accuracy or change the
price band. A forecast without an observation stays missing, even if its
direction was an abstention. Counterfactual THP paths from the legacy v3 grid
are schema projections only. Never treat them as dispatchable W6 configurations.

### Earlier W3 qualification

The producer at `15649f7f:bench/i9_qual_overnight.py` defines a balanced
36-epoch qualification. Use its published epoch means, each from one
harness start after discarding round zero. Take their median and resample
whole matched six-epoch Latin squares. Compare M3a to M0 and M1, and report
its two A/A copies separately. The archive's M0 master uses a different
algorithm from the frozen single-thread master. It is outside these comparisons.

The same producer defines four further diagnostic passes. If available,
read their default and quarter-sized chunk runs for all four corpora, at
10 and 20 threads, for stream, 4K call and 4K inclusive. Predict all
24 M3a pairs, plus M1 and M0 as controls. A quarter is relative to that
corpus's registered chunk size. Use all 40 timed rounds per start after
discarding its first round. Resample whole matched passes. Treat these
as exploratory with at most four clusters. Keep them separate from the
36-epoch and two-layout readouts, including the four overlapping CP11
Wikidata streaming pair identities. None can validate a W5 or W6 comparison.

## Ranking diagnostics and score replay

Keep the frozen rule unchanged. As additional diagnostics, compute Spearman
rank correlation between predicted and measured ratios, with average ranks
for ties. Resample whole corpora as above. A constant vector has undefined
correlation. Report the count of defined resamples. A pooled correlation
can be dominated by differences between comparison families.

For two alternatives, report the extra time of the chosen arm relative to
the measured faster arm. Abstentions have no decision cost observation.
For each matched W6, W5 high-thread and W3 stream triple, a forecast winner
needs **two direct wins**. Do this separately for the central signs and the
interval calls. Record regret against the minimum of the three measured
times. Require two direct measured interval wins for a resolved observed
winner. Count both layouts, and report their sign disagreements separately.
Never adjust a threshold using these summaries.

The audit takes no receipt inputs. It reconstructs the bands, checks the
accounting identities and writes tab-separated ledgers in a new directory.
The score command requires the pinned historical Git objects in the local
object database and the new VM receipt, both obtained after freezing.

```sh
export OPENBLAS_NUM_THREADS=1
python3 -m v5.audit /tmp/v5-audit
python3 -m v5.score /tmp/v5-scores
```

Add `--selection vm` or `--selection i9` to score only that source.
For a new local run use `--receipt /tmp/v5-validation`. The commands never
fetch or dispatch. The VM receipt includes command and machine identities,
exactness records and process samples. The archive positions for historical
W3 are `269128ff:i9-physical/20261227T055836Z.tar.gz` and
`832366c2:i9-qual-overnight/20261227T013206Z.tar.gz`. The primary loader
uses the pinned registration's reader to validate the schedule, machines,
outputs and exactness before joining. All receipt joins, including the
qualification start means and the optional chunk comparison, have synthetic
count tests in `test_panels.py`.

## Supplementary VM panels on familiar inputs

These two checks are distinct from the six new validation files and from
one another. They add **no calibration labels**. This supplement, the source
and executable digests in [reference_builds.json](reference_builds.json),
all forecasts and the schedules precede the first measured validation call.
Use the same pinned release flags as the main VM test. Rebuilds at another
path can differ in debug information. The score records whether the original
binaries were used.

* `matched_w3` uses the unchanged W3 physical child locally, with each panel
  of [the registration](registration_w3.json) at one or four threads. Preserve
  the registered mode, chunk, warmups and calls per process. Include both
  layouts and all five boundaries. Use 12 mirrored blocks with seed 150182.
  The study has 48 calls and 80 wall predictions per layout. Repeat M3a once
  in every block for A/A. There are 1,728 timed processes, including 576
  controls. This is the only VM panel with THP and includes the same three
  extra THP perturbations, for 55 scenarios.
* `matched_waves` uses the W6 child on the same four historical inputs, with
  seed 150183. Compare W6, W5 high-thread and W3 at four threads. Include
  1 MiB and 256 KiB on both Wikidata sizes. Keep 256 KiB on binary and
  64 KiB on source. Add low-thread direct and split controls at the registered
  chunk sizes. Keep the below-threshold split bypass separate. Use the main
  VM study's repetition counts, warmups and call boundary. Repeat the four-
  thread M3a control once per setting. There are 76 calls, 114 walls and 93
  pairs per layout, with 2,112 processes including 288 controls.

```sh
python3 -m v5.validate_vm build /tmp/v5-w3-child --study matched_w3
python3 -m v5.validate_vm collect /tmp/v5-w3-child "$CFAR_CORPORA" /tmp/v5-matched-w3 --study matched_w3
python3 -m v5.validate_vm collect /tmp/v5-child "$CFAR_CORPORA" /tmp/v5-matched-waves --study matched_waves
```

The repository receipts are under `evidence/v5/{validation,matched_w3,matched_waves}`.
Select `matched_w3` or `matched_waves` with the corresponding `--receipt` to
score a separate reproduction. The new-directory guard prevents an earlier
run from supplying a partial block. The VM collector refuses other machines,
more than four threads or a cell outside the selected study. No physical
benchmark script is run.

For each W3 wall with both measurements, let x be a forecast and y an
observation. The i9 error factor is the product of the local price error
and the transfer error,

    x_i9 / y_i9 = (x_VM / y_VM) × ((x_i9 / x_VM) / (y_i9 / y_VM)).

Report the two factors on identical wall keys and layouts. This diagnostic
cannot separate all compiler, host and scheduling differences. Apply it
only at one and four threads. The two hosts' observations are independent.
No empirical ratio is a multiplier in v5.

## Read-only comparison and residual diagnostics

After scoring all six panels, replay CP11 on the same primary observations.
Match all 480 published primary medians including the A/A copies, plus the
128 published earlier medians, at publication precision. Keep v4's own
rounded cell forecasts and pair ratios. No control contributes two estimates
of the same wall. Diagnose the transfer above, the 10 to 20 thread change,
the THP versus 4 KiB change and the fresh versus warm call change. These
last three comparisons cross runs and are descriptive. They do not have
the matched arm design of the registered comparisons.

Compute modeled occupied slot time divided by measured process CPU time,
and modeled mean busy slots divided by CPU time per API wall. The quotient
of the two ratios is the wall error factor. The calculation uses medians
of process clocks. Exclude inclusive rows from this decomposition because
the process counters cover the API. Summarize all predeclared cost removals
on both wall error and forced pair direction.

```sh
python3 -m v5.baseline /tmp/v5-scores /tmp/v5-cp11
python3 -m v5.residuals /tmp/v5-scores /tmp/v5-residuals
```
