# From work to elapsed time in published upigz 0.1.5

**Research checkpoint.** The overlap model beat both registered absolute-time baselines on seven unseen generated files. It also beat them in aggregate on two subsequently frozen real files, but decoded bytes alone did better on enwik8. Do not use this result to decide a production change. The i9 has **zero new observations**. Its physical forecasts are scenarios awaiting independent review. [Physical handoff](HANDOFF.md) · [decision before timing](PLAN.md) · [model and source audit](METHOD.md)

## What was predicted and when

| Evidence | Scope | Status |
|---|---|---|
| [work](work.json), [training](train.jsonl) | Ten generated training files × three builds × three contracts × five worker counts | Fit, 450 cells |
| [freeze](forecast.json) at [d9984e9](https://github.com/lmmx/upigz/commit/d9984e9296b9712b43783be8d76fcab7b9b09484), [observations](test.jsonl), [scores](report.json) | Seven disjoint files, same matrix | Prospective VM, 315 cells and 567 contrasts |
| [extension](archives.json) at [b4eeab8](https://github.com/lmmx/upigz/commit/b4eeab8dd91c967bbac60a6a439774f5166d4b55), [observations](archives.jsonl), [scores](transfer.json) | Git 2.47.1 source tar and enwik8, v3 only | Separate prospective VM, 30 cells and 44 contrasts. Chosen after primary results, unchanged prices |
| [physical lineage](audit.json), [previous forecasts](history.json) | Release curves, both qualifications and the competition receipt | Calibration or retrospective checks only |
| [i9 projections](forecast.json) | Seven new files plus wd-256 and Silesia, 405 absolute and 729 relative cells. Extension adds 30 v3 absolute times | Unmeasured on new files. Existing corpora are repeat targets only |

### Absolute time on the VM

Percent error is 100 × (predicted time / measured time − 1). Positive means too slow. Equal cell weights. The 90th percentile is of **absolute** relative errors. The last two columns show mean absolute percentage error (MAPE) for a decoded-byte rate per build, contract and worker count, and the one-worker byte rate divided by min(workers, 4).

| Split | n | Work MAPE | Median | P90 | Signed bias | Bytes | Simple scaling |
|---|---:|---:|---:|---:|---:|---:|---:|
| Fitted | 450 | 15.5 | 11.7 | 30.6 | +2.2 | 85.2 | 83.9 |
| Prospective | 315 | **18.7** | 15.1 | 40.5 | −0.9 | 132.4 | 77.9 |
| 1–4 workers | 189 | 19.7 | 16.2 | 40.6 | −0.4 | 103.7 | 76.6 |
| 10–20, oversubscribed | 126 | 17.3 | 14.1 | 40.2 | −1.7 | 175.3 | 79.9 |
| Streaming | 105 | 21.4 | 17.0 | 42.3 | +4.3 | 173.8 | 86.2 |
| Fresh | 105 | 16.9 | 14.2 | 40.3 | −4.5 | 87.3 | 74.6 |
| CLI | 105 | 17.9 | 15.3 | 38.3 | −2.4 | 136.0 | 73.1 |
| Supplemental real files | 30 | **22.5** | 21.0 | 38.9 | −16.4 | 34.9 | 73.0 |
| Git | 15 | 17.1 | 15.2 | 33.4 | −9.9 | 44.1 | 70.5 |
| enwik8 | 15 | 27.9 | 28.9 | 40.0 | −22.9 | **25.8** | 75.4 |

* Generic, native and v3 primary MAPE was 18.0%, 20.1% and 18.1%. At 1/2/4/10/20 workers it was 17.9/19.1/22.0/19.2/15.4%. The fixed-plus-bytes comparison scored 187.6% overall. Zeros at 1,025× expansion dominate the bytes baseline's mean. Its median was 44.6%. Work beat both primary baselines on **each** generated file. The affine model won on skew (20.0% vs 32.1%). Skew was underpredicted throughout. The worst primary miss was native streaming of zeros at 2 workers, 1.83 vs 0.91 ms.
* Whole-file resampling (3,000 draws of seven files) gives a descriptive 95% range of 13.1–24.7% for primary work MAPE. Paired differences against bytes and ideal scaling were −279.4 to −21.2 and −69.2 to −49.5 percentage points. Seven files give limited information about other workloads.
* Deleting whole training families, refitting and pooling absolute log residuals per contract gave empirical 90% bands of ×/÷1.70 stream, 1.55 fresh and 1.36 CLI. They covered **278/315** and **25/30** supplemental times. Coverage was only 26/45 on skew. There is no i9 coverage estimate.

### Comparative time on the VM

Ratios use elapsed times, e.g. 20 workers divided by 10. Each comparison uses five within-block log differences. Count direction only if the two-sided 95% Student interval (4 df) excludes one. A predicted tie earns no credit. Intervals are pointwise and share observations. They cannot certify a build advantage. The product of both prediction-band factors covers 565/567 primary ratios and is a wide sensitivity range.

| Prospective comparison | n | Ratio MAPE | Bias | Correct / resolved | Unresolved |
|---|---:|---:|---:|---:|---:|
| Primary | 567 | 16.6% | +1.1% | 119 / 131 | 436 |
| Adjacent workers | 252 | 18.4% | +4.1% | 47 / 55 | 197 |
| Native / generic | 105 | 16.0% | +5.5% | 4 / 6 | 99 |
| Fresh / stream | 105 | 15.3% | −5.7% | 30 / 32 | 73 |
| CLI / stream | 105 | 14.4% | −3.6% | 38 / 38 | 67 |
| Real extension | 44 | 18.2% | −1.7% | 6 / 8 | 36 |

The bytes and scaling baselines scored 31.0% and 53.2% primary ratio MAPE. For native/generic alone, bytes did slightly better at 15.3%. VM noise and five blocks leave most directions open. This shared machine had five visible EPYC 9V74 vCPUs, a four-CPU quota, no pinning and no exclusivity. Other work including evidence replay and tests overlapped parts of the run. No PMU, duplicate-binary A/A or thermal control on the VM. Both training and validation retain every sample.

### Physical evidence, separately

Only the wd-256 published v3 release curve at 1, 2, 10 and 20 set physical parameters. MAPE was 1.31% there, 4.05% on the other 15 same-curve points (bias +0.88%). The 15 Silesia competition points gave 12.56% vs bytes 45.76% and scaling 59.86%. The first qualification and recheck gave 13.50% and 13.45% for their 13 ordinary Silesia points each. These are retrospective. Repeated measurements of one file give no new file-level holdout. The competition caller has different linkage and uses unbuffered output. Keep the runs separate.

Frozen v3 elapsed milliseconds for a future repeat, with existing values excluded from prospective scoring:

| Case | 1 | 2 | 4 | 10 | 20 |
|---|---:|---:|---:|---:|---:|
| wd-256 CLI | 188.37 | 128.96 | 81.23 | 42.32 | 39.40 |
| Silesia CLI | 280.59 | 196.68 | 125.14 | 65.71 | 61.37 |
| Silesia fresh | 286.59 | 198.38 | 105.24 | 48.37 | 39.62 |
| Silesia fresh, **prior competition** | 254.60 | 187.17 | 101.36 | 55.41 | 46.51 |

Signed Silesia errors cancel. The high-worker predictions are too optimistic. Generic/native on the i9, short-input startup and joined files are especially uncertain.

## Where a reduction could show up

[Ranked results per file, contract and worker count](exposure.json). Reduce **one** service by 10%, replay the schedule, and subtract wall times. Do not add the rows. For wd-256 at 20 workers the v3 scenario gives the following leads.

| Lead | Contract | Exposed ms | Range across six schedules |
|---|---|---:|---:|
| Tokenisation and history | stream | 1.94 | 1.62–2.12 |
| Tokenisation and history | fresh | 1.88 | 1.60–2.09 |
| Command startup, read and exit | CLI | 1.42 | 1.42 by assumption |
| Replay including CRC | stream | 0.64 | 0.36–0.85 |
| Replay including CRC | fresh | 0.56 | 0.36–0.84 |
| Fresh allocation and placement | fresh | 0.43 | 0.43 |
| Output pool first touch | stream | 0.06 | −0.01–0.06 |
| Ordered handoff | stream | 0.02 | −0.02–0.05 |

Try reducing work per symbol first. Measure command input and startup separately before pursuing the CLI differential. Small handoff or pool changes sometimes reverse sign as head jobs move between caller and workers. The ranges vary caller stealing and front/commit shares (76.5/0.6, 65/1 and 85/0.5 percent). They omit price and machine uncertainty. At 1 worker a 10% direct-service reduction would expose 17.42 ms on wd-256 streaming, conditional on achieving it. No candidate or qualification decision here.

## Run

From this directory in a full clone, Python 3.12 standard library. The quick path needs only this branch's history and committed evidence. Full replay also needs the historical Git objects.

```sh
python3 -m unittest -v
python3 validate.py --export /path/to/new-output-directory
git fetch origin evidence:refs/remotes/origin/evidence research/0-1-0-resource-costs
python3 validate.py --full
python3 project.py --name silesia
```

The export path must **not yet exist**. It writes contract- and build-specific forecasts and observations in readout.toml cells/v1 format. Original dates and comparisons live in the pinned JSON and Git history. No generated retrospective file claims earlier provenance. Full replay refits, deletes each training family for the bands, replays the physical bundles and compares the audit, history, exposure and both scores. See [METHOD.md](METHOD.md) for recounting, raw measurement and projecting a new gzip file.
