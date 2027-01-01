# 0.1.5 generic builds — independent review handoff

**Review [5d5747b](https://github.com/lmmx/upigz/commit/5d5747b0c42dd72e057ee3a851315d0c9f8a6715) in isolation.**
It changes one helper in src/decode/replay.rs on top of the exact
0.1.5 source. A normal Cargo library consumer loses substantial time
to out-of-line copies. Preserving the fixed width in the Rust type
recovers that time on this EPYC VM. The packaged command already inlines
these copies. No release, queue, direct decoder, flags or defaults changed.

[Baseline investigation](BASELINE.md) · [Frozen predictions](PLAN.md)
· [Reproduction](METHODS.md) · [Raw results](evidence/)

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

## Why this works

The upstream release profile has one codegen unit and fat LTO. Cargo
ignores a dependency's profile in favor of the consuming workspace's.
Under the consuming binary's default release profile, the compiler loses
the constant size in some copy_within ranges. Source offsets that differ
by exactly 16 symbols or 32 bytes become separate subtractions, dynamic
length checks and indirect memmove calls on the common match path.
The [prediction](PLAN.md) gives linked addresses. Compare
[before](evidence/asm.txt) with [after](evidence/fix-asm.txt).

The fix loads a complete [T; N] before storing it. In downstream generic
TokenDecoder::body, register-indirect calls fall from six to zero and
the function shrinks from 6518 to 6180 bytes. In replay they fall from
eight to zero, 4023 to 3600 bytes. XMM-bearing replay instructions rise
from 2 to 38. Larger, variable-size memory operations elsewhere remain.
There is no new CPU feature test, dependency or unsafe code. A v3 target
alone kept the indirect calls. This is a library optimization independent
of packaging.
