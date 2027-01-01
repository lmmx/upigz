# Where the first-pass work went

The archived predecessor’s **+42.386M** on Wikidata is a net first-pass change. First, the snapshot and packet version saved 34.288M in discovery. Adding the old paired codes to that version cost 76.674M. Of this, 34.754M went to the new join function, 42.172M to the decode body, with a 0.252M saving elsewhere in pass one. The combined byte replay saved 129.749M. [Exact function arithmetic](FORECAST.md) · [raw predecessor counts](https://github.com/lmmx/upigz/tree/04b9c748844755eecd8cfa618b90923755ff3eda/research/successor/data/cache).

Classification is by machine function. Calls such as memcpy with no trustworthy caller attribution remain outside pass one. Setup includes ordinary tables plus the new join. Old and new joins are separate functions. Length expansion is a separate subset of the remaining first-pass functions. Most of the dispatch and storage hot path is inlined, so there is no unique instruction cost per Rust statement.

## Development probes

Six measured calls per arm, per file, at the same 256 KiB cuts. Each row uses its own interleaved 0.1.5 control. Ratios below one are faster. The percentages are service ratios, independent of the absolute model. Do not rank candidates by the best model point from different blocks. The one possible overlap is kept in [length.log](data/length.log) and superseded by [the predetermined isolated repeat](ORDER.md).

| Source | Test | WD P1 forecast | WD P1 | WD worker | WD striped | Silesia P1 | 16T forecast GB/s | 16T readback | Cases ≥12 / 54 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 3d62f35 | packed | 85.0% | 90.0% | 88.0% | 78.4% | 92.6% | 12.09 | 11.65 | 0 |
| c6bbdb8 | turn | 84.0% | 92.6% | 87.5% | 83.6% | 96.3% | 12.16 | 11.49 | 0 |
| 4fb62f9 | split | 85.0% | 89.0% | 86.6% | 83.1% | 97.9% | 12.09 | 11.77 | 3 |
| a6774aa | cursor | 85.0% | 91.5% | 87.3% | 83.6% | 95.6% | 12.06 | 11.58 | 0 |
| dd3e12f | length | 86.0% | 97.9% | 83.9% | 82.6% | 99.3% | 12.00 | 11.19 | 0 |
| 14aff53 | fields | 85.4% | 106.0% | 102.6% | 90.8% | 96.5% | 12.04 | 10.24 | 0 |
| fb6277c | count | 87.0% | 95.7% | 90.6% | 84.9% | 96.5% | 11.93 | 11.17 | 0 |
| cb5bb6f | runway | 86.0% | 91.5% | 85.7% | 83.6% | 93.6% | 12.02 | 11.60 | 0 |

## Four-worker History driver

Counts in millions. P1 includes all columns in the first-pass breakdown. “Added setup” is the out-of-line join plus length expansion when present. The ordinary table build and any inlined classification are in the remaining P1 cost. D1 and second are first-pass simulated data misses. Reads and writes are references, not bytes. The per-file total also includes the reverse scan, allocator, CRC, copies and unclassified functions. [All partitions, clocks and counts](data/work.json).

### wd-256

| Version | P1 | Body | Added setup | P1 reads | P1 writes | P1 conditional misses | P1 D1 | P1 second | Replay | Total |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| base | 1875.35 | 1754.11 | 0.00 | 415.02 | 198.26 | 13.57 | 16.78 | 2.30 | 563.96 | 2902.69 |
| single | 2103.82 | 1981.65 | 0.00 | 405.64 | 173.84 | 13.15 | 15.68 | 1.93 | 429.56 | 3061.84 |
| packed | 1860.15 | 1703.46 | 34.44 | 363.65 | 160.30 | 13.92 | 15.90 | 2.01 | 432.36 | 2796.55 |
| turn | 1829.83 | 1673.14 | 34.44 | 358.26 | 188.13 | 12.99 | 15.90 | 2.01 | 429.48 | 2792.12 |
| split | 1911.53 | 1756.73 | 32.02 | 390.34 | 213.09 | 15.05 | 15.92 | 1.96 | 430.45 | 2858.47 |
| cursor | 1809.18 | 1654.39 | 32.02 | 304.62 | 153.08 | 13.30 | 15.90 | 1.99 | 430.96 | 2749.35 |
| length | 1853.50 | 1655.58 | 75.11 | 303.84 | 153.14 | 13.99 | 15.90 | 2.07 | 433.92 | 2765.82 |
| fields | 1787.12 | 1632.87 | 32.02 | 302.22 | 183.06 | 13.40 | 15.91 | 2.01 | 432.10 | 2717.42 |
| count | 1833.91 | 1675.51 | 35.61 | 336.36 | 166.91 | 12.73 | 15.94 | 1.99 | 430.89 | 2772.98 |
| runway | 1916.45 | 1757.74 | 35.95 | 318.04 | 182.54 | 12.36 | 15.95 | 2.02 | 431.26 | 2859.89 |
| joinoff | 2018.84 | 1896.44 | 0.00 | 335.22 | 164.21 | 12.75 | 15.67 | 2.08 | 432.32 | 2945.96 |
| sparse | 1821.49 | 1699.32 | 0.00 | 326.87 | 176.62 | 12.74 | 15.59 | 2.52 | 433.14 | 2699.38 |

### silesia

| Version | P1 | Body | Added setup | P1 reads | P1 writes | P1 conditional misses | P1 D1 | P1 second | Replay | Total |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| base | 2900.37 | 2819.98 | 0.00 | 627.31 | 301.32 | 15.39 | 26.11 | 3.88 | 1021.34 | 4437.71 |
| single | 3216.48 | 3130.16 | 0.00 | 632.45 | 274.39 | 14.90 | 25.82 | 3.48 | 745.78 | 4510.07 |
| packed | 3208.90 | 3113.25 | 9.36 | 630.65 | 273.76 | 15.03 | 25.84 | 3.49 | 741.65 | 4504.97 |
| turn | 3162.77 | 3067.13 | 9.36 | 622.28 | 325.63 | 14.10 | 25.82 | 3.50 | 741.42 | 4454.41 |
| split | 2980.94 | 2894.11 | 0.26 | 624.64 | 323.28 | 14.10 | 25.81 | 3.85 | 744.72 | 4233.40 |
| cursor | 2867.65 | 2780.82 | 0.26 | 507.63 | 270.19 | 14.02 | 25.80 | 3.83 | 735.88 | 4121.93 |
| length | 2809.06 | 2703.61 | 18.87 | 527.33 | 283.41 | 14.22 | 25.80 | 3.84 | 740.14 | 4066.88 |
| fields | 2877.85 | 2793.42 | 0.26 | 563.40 | 318.80 | 17.95 | 25.79 | 3.82 | 740.69 | 4136.41 |
| count | 2866.93 | 2779.97 | 0.38 | 500.37 | 277.40 | 14.06 | 25.81 | 3.83 | 742.17 | 4123.34 |
| runway | 2976.49 | 2889.54 | 0.38 | 555.29 | 320.04 | 13.99 | 25.81 | 3.82 | 741.89 | 4235.10 |
| joinoff | 2872.30 | 2785.95 | 0.00 | 508.65 | 270.51 | 14.14 | 25.83 | 4.13 | 745.23 | 4125.05 |
| sparse | 2863.10 | 2776.78 | 0.00 | 507.58 | 270.39 | 14.11 | 25.82 | 4.11 | 744.49 | 4114.96 |

## Mechanism controls

The early “single” row above disables joins on packed. The later “joinoff” retains cursor’s threshold and its two emission paths while disabling joins. “sparse” uses its plain singleton loop on all trees. These extra probes did not participate in candidate selection. Times in ms of isolated discovery.

| Input | Layout | Cursor | Joins disabled | Singleton loop only |
|---|---|---:|---:|---:|
| wd-256 | D | 190.56 | 199.86 | 194.95 |
| wd-256 | J | 193.35 | 201.77 | 202.51 |
| silesia | D | 264.81 | 255.26 | 261.94 |
| silesia | J | 265.18 | 267.59 | 270.40 |

### What removed the penalty

Wikidata cursor removes 108.553M named discovery instructions relative to the previous combination. The body accounts for 106.079M of the saving, the join itself for 2.730M. Other P1 work increases slightly. P1 is now 66.167M below the release. **The join still costs 32.024M.** The representation pays for it in the loop. Only these named categories are comparable across the two sets of profiles. See the [separate clocks](CURSOR.md) for the original setup cost.

Removing the join while keeping the dense emitter adds 209.660M discovery instructions. This comparison alone overstates the benefit of pairs. Against the simpler singleton loop the gain is only 12.306M, and the entire cursor process executes 49.973M more. The anonymous function bucket alone increases by 53.000M. There are also 43.86 MB of dense literal initialization at the four-worker cut. The counters cannot assign specific anonymous instructions to that initialization. See [traffic](TRAFFIC.md).

Cursor gives shorter isolated Wikidata discovery than either control in both layouts. Silesia changes direction with layout. This is evidence of a limited benefit from pairing and a substantial benefit from making singleton discovery cheaper too. On Silesia, the straight singleton loop even has slightly lower P1 work than cursor. The post-selection comparisons cannot establish a gain in the public contracts.
