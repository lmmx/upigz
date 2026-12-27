# Frozen forecast readback

See the [v5 report](../../../V5_REPORT.md), [ranking results](../../../v5/RANKING.md),
[evaluation design](../../../v5/VALIDATION.md) and the
[W6 supplement](../../../v5/W6_SUPPLEMENT.md). The forecast identifier is the
[CP28 seal](../frozen/seal.json). All layout rows use the same price for
a given key. No historical observation is a model feature.

| File | Rows | Unit |
|---|---:|---|
| [walls.tsv](walls.tsv) | 1,238 | Endpoint positions, including 454 new VM, 320 primary W3 and 464 W6 positions |
| [pairs.tsv](pairs.tsv) | 796 | Directly matched alternatives, including 404 VM, 160 W3 and 232 W6 pairs |
| [aa.tsv](aa.tsv) | 428 | Same-arm noise controls, with no forecast attached |
| [exploratory.tsv](exploratory.tsv) | 84 | 30 cross-panel W5/W3 estimates, 30 indirect estimates of the same ratios, 24 cross-panel chunk comparisons |
| [cp11.tsv](cp11.tsv) | 252 | CP11 and v5 predictions against identical directly paired clocks |
| [cp11_missing.tsv](cp11_missing.tsv) | 46 | Remaining CP11 pair-layout positions without directly matched observations |
| [earlier_walls.tsv](earlier_walls.tsv) | 384 | 240 W3 qualification walls and 144 diagnostic chunk walls |
| [earlier_pairs.tsv](earlier_pairs.tsv) | 232 | 160 qualification and 72 chunk contrasts |
| [earlier_aa.tsv](earlier_aa.tsv) | 256 | Both earlier M3a A/A replicas, in both studies |
| [placement.tsv](placement.tsv) | 36 | Ten versus twenty threads and the one-logical-CPU-per-core control |

The [scorecard](scorecard.json) gives exact headline scores, corpus
intervals and decision counts for all seven studies, CP11 on primary
W3 and the producer-valid W6 subset. The label `rank` includes every
measured pair in each study. Only the primary W3 / CP11 rows also
register 138 missing pair positions. [CP11 coverage](cp11.tsv) uses
both the primary and W6 archives. The 80% conditional hit criterion
and the 15% wall criterion are separate. A skipped decision carries
no estimated decision cost.

The [matched transfer results](../../../v5/TRANSFER.md) use the
[matched walls](matched/walls.tsv) (388), [pairs](matched/pairs.tsv)
(266) and [A/A controls](matched/aa.tsv) (116). Each of the 160 rows
in [transfer.tsv](matched/transfer.tsv) compares the same W3 wall on
the VM and i9. [directions.tsv](matched/directions.tsv) holds 80 W3
and 32 W6 ratios observed directly on both hosts. Its forecast and
measurement columns are ratios of ratios, i9 over VM. Only matching
ordered endpoints and layouts can enter. The measurement interval
covers timing uncertainty on both machines. The columns ending in
`_log` and `log_error` use 100 times natural log. The matched tables
use up to eleven significant digits.

The [elapsed-time analysis](../../../v5/WALL_ONLY.md) reads the
two wall tables using only the identities and elapsed-time columns.
[effects.tsv](scaling/effects.tsv) holds 75 rows, with the two arms
reported separately and together for each thread transition and
boundary. [effects.svg](scaling/effects.svg) shows the combined rows.

The [primary W3](primary.svg), [W6 archive](retained.svg) and
[new VM](vm.svg) figures use these tables. The
[attribution data](attribution.json) partition wall and ratio errors
according to [the accounting identities](../../../v5/ATTRIBUTION.md).
The [omission results](../stability.json) include rescheduling tests,
thermal checks and raw point estimates.

Pair ratios are time B divided by time A. Above one favors A. An
inclusive time uses the release from the same process. The cost bands
are the frozen sensitivity calculations. The measured intervals are the
2.5th and 97.5th percentiles of 4,096 whole-cluster draws. A measurement
is resolved when the interval excludes one. The field `decision` compares
the frozen call with the observed median sign. A `SKIP` is an abstention.
The separate central sign underlies `forced_hit`. No tie is a success.
`measured_close` is an observed ratio in [1/1.10, 1.10]. Values are
presented with up to ten significant digits. Decisions precede rounding.

Keys are corpus, decoder, threads, compressed chunk size in KiB and
boundary. The `retained` rows use the zero-based panel number in the
[W6 plan](../../../v5/registration_w6.json). Keep this number when
joining an endpoint to its opponent. For aggregate W6 **wall** errors,
take the median of the panel medians for each key, layout and timing
protocol, giving 374 positions. The process counters cover the API only. [VM clock controls](../../../v5/CLOCK_RESULTS.md)
show that individual work and concurrency terms can be distorted by
how worker CPU is recorded. Wall accuracy and ratio rankings use only
elapsed time.
Inclusive rows repeat the API counters. `occupied_slots` is modeled busy
slot time per API wall. `producer_verdict` is the original route decision,
independent of model performance. The entire stored route is invalid for
adoption. Panel 47 failed the original A/A precision check on both
boundaries. All these rows are retained for diagnosis.

From `research/perf_interface` with the pinned Git objects available locally,
run `OPENBLAS_NUM_THREADS=1 python3 -m v5.readback` to recompute the six
tables' contents from raw samples and compare all rows and all columns.
The check also compares the W3 medians with the CP11 publication. Use
`--keep` followed by a new directory to retain detailed JSON and JSONL
results. Supply `--from-scores` and an existing results directory to check
those outputs only. See also the [independent check](../../../v5/STABILITY.md)
with its separate omission diagnostic. This readback needs no new timing.

The earlier studies use a single layout. The two qualification replicas
are distinct. Read [QUALIFICATION.md](../../../v5/QUALIFICATION.md)
for statistical units, counter boundaries and the warmup rule. Run
`OPENBLAS_NUM_THREADS=1 python3 -m v5.verify --scores` to check all
nine original Python tables, the 128 earlier published medians,
the matched subset and the scorecard.
The [placement diagnostic](../../../v5/PLACEMENT_RESULTS.md) separately
checks the restricted CPU starts. See the [replay instructions](../../../v5/README.md#checking-the-published-results)
to regenerate the figures and JSON analyses.

The [chunk timing](../chunks/results/) and [mutex measurements](../sections/results/)
are post-freeze diagnostics. They add no observations to these ledgers.
See the [W6 chunk reversal](../../../v5/CHUNK_RESULTS.md) for the
two measurement protocols, the effect of instrumentation and the replay.
