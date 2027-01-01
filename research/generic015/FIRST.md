# Held experiment at 5d5747b

This version also used the fixed-array helper on the 8-element route.
Its control failure motivated the narrower patch. The following results
belong only to this first version.

## Same-profile library results

Numbers are decimal GB of output per second. Gains are paired geometric
mean throughput changes with descriptive 95% intervals, 16 pairs per cell.
The source patch is the only change within each pair. Both four-worker
ordinary generic stream comparisons favored the patch 16 times out of 16.

| Corpus | Mode | Workers | Before | After | Gain [95% interval] | Median peak MiB before → after |
|---|---|---:|---:|---:|---:|---:|
| Wikidata | Stream | 2 | 1.145 | 1.595 | +39.3% [26.5, 53.5] | 53.2 → 53.2 |
| Wikidata | Stream | 4 | 1.999 | 2.574 | +28.7% [21.1, 36.9] | 64.6 → 64.6 |
| Wikidata | Fresh vector | 4 | 1.614 | 2.066 | +28.0% [19.5, 37.1] | 306.3 → 306.3 |
| Silesia | Stream | 2 | 0.614 | 0.859 | +39.9% [27.4, 53.5] | 85.1 → 85.2 |
| Silesia | Stream | 4 | 0.989 | 1.397 | +41.2% [34.3, 48.5] | 100.8 → 100.9 |
| Silesia | Fresh vector | 4 | 0.884 | 1.153 | +30.4% [17.5, 44.7] | 283.2 → 283.1 |

The [frozen forecast](https://github.com/lmmx/upigz/commit/328b795)
was +20% / +30% for stream and +15% / +20% for fresh. The observed gains
were larger. In the 32-byte branch-aligned layout, generic streaming
gained 31.0% / 36.3% at two workers and 31.4% / 27.9% at four. All four
lower bounds exceed +10%. Targeting v3 still gave +29.6% / +41.4%
from the patch at four. One-worker direct controls moved −1.8% [−5.0,
+1.4] and −2.4% [−7.2, +2.6]. No change to their source. See
[library.csv](evidence/library.csv) for all samples.

## Why hold it

The [packaged controls](evidence/packaged.csv) included an 8.5% v3
CLI loss on Silesia [−16.2%, −0.2%]. Four-worker v3 API stream was
−4.0% [−10.8%, +3.4%]. Generic automatic CLI gave +6.8% on Wikidata
and +0.0% on Silesia, both intervals including zero. Generic fresh
gave −3.2% and +1.9%. Median peak memory was stable.

In the [machine-code comparison](evidence/text.sha256.log), objcopy
and cmp found only four changed bytes in each generic and v3 CLI.
For v3, cmp -l on the .text sections gives one-based positions
372485, 372487, 372507, 372509. They change two unsigned conditions
to equivalent forms in TokenDecoder::body. A single marginal interval
among many comparisons on this VM is weak causal evidence. Still,
the 8-element edit is unnecessary for the main opportunity. The final
patch leaves this route alone and has its own pre-timing machine-code
guard. No first-version timings are included in its estimates.
