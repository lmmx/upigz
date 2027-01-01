# Where 0.1.5 loses time

The screen ran on one EPYC VM. All percentages below are changes in
output throughput. See [methods](METHODS.md) for clocks, artifacts,
affinity, code generation and full reproduction. Raw CSVs include check
rows, randomized order, timing, process CPU, page faults and peak RSS.

## Published artifacts

The ordinary generic and v3 timed commands are byte-identical to their
respective locked Cargo installs from the published tarball (compare
[binary](evidence/binaries.sha256) and [install](evidence/controls.sha256)
hashes). For the *same* release compiler and profile, the first 12 pairs
in [base](evidence/base.csv) gave these ratios to generic. J is the
aligned diagnostic layout. Native on this host includes AVX-512.

| File | Stream workers | v3 [95% interval] | v3 J / generic J | native |
|---|---:|---:|---:|---:|
| Wikidata | 1 | 1.044 [1.005, 1.086] | 1.031 | 1.048 |
| Wikidata | 4 | 1.002 [0.879, 1.141] | 1.008 | 1.073 |
| Silesia | 1 | 1.026 [0.977, 1.078] | 1.091 | 1.036 |
| Silesia | 4 | 1.061 [0.970, 1.161] | 0.996 | 1.048 |

The [16-block balanced repeat](evidence/repeat.csv) put v3 / generic
four-worker streaming at 1.041 [0.943, 1.149] and 0.974 [0.912, 1.039].
The identical-generic control gave 0.976 and 0.936. Automatic CLI results
were 1.056 [1.000, 1.115] and 1.089 [1.014, 1.170] for v3, 1.044 and
1.030 for native, and 0.985 [0.899, 1.078] and 1.015 [0.951, 1.084]
for the actual PyPI wheel against local generic. These data allow small
ISA gains and do not establish a repeatable 10% packaging gain.
Single-worker fresh in the first pass was particularly unstable. All
three slowest generic Wikidata samples were first in their block.
The initial v3 ratio of 1.380 [0.985, 1.931] became 1.003 [0.884, 1.137]
with balanced order. Keep both runs. An equivalence claim would be too strong.

## Instruction and phase checks

In the [linked binaries](evidence/asm.txt), both generic decode bodies
contain 30 scalar variable shifts through CL. Each v3 body has 15 SHRX,
7 SHLX and 8 BZHI instead. BMI2 supports independent count registers and
low-bit masks. The baseline generic match copies use 128-bit XMM transfers
where v3 can use 256-bit YMM transfers. In g-api TokenDecoder::body at
0x77b32 the first 32 bytes take two loads and two stores. The v3 version
can move a group with one of each. crc32fast 1.5.6 with std already
caches runtime detection and can select AVX-512 VPCLMULQDQ on this CPU
even for generic. There is no need to add CRC dispatch.

The [feature screen](evidence/isa.csv) gave +10.8% and +11.2% at four
workers for AVX2 alone, +1.3% and −2.4% for BMI2 alone, +8.3% and
+4.9% combined, and +9.9% and −1.1% for v3 minus BMI2. The full v3 arm
in this run was +10.2% and −5.1%. There is no stable additive attribution.
The separate [serial phase probe](evidence/phases.csv) narrows the
interpretation. Medians below are milliseconds per file.

| File | Generic tokens / replay | BMI2 | AVX2 | v3 |
|---|---:|---:|---:|---:|
| Wikidata | 209.55 / 63.55 | 218.94 / 64.09 | 201.67 / 59.00 | 203.31 / 61.23 |
| Silesia | 285.51 / 82.83 | 280.99 / 82.78 | 286.40 / 79.21 | 275.71 / 80.19 |

Vector width helps replay here. The isolated window step takes only
0.44–1.01 ms. The feature toggles also affect compiler layout and
scheduling, so they cannot price individual instructions.

## Two separate opportunities

1. **Less speculative copying.** [Prediction](PLAN.md) at 38ccd4f,
   [exact patch](short.patch), [results](evidence/short.csv) and
   [phases](evidence/short-phases.csv). Silesia token and replay times
   fell from 293/86 to 269/78 ms. Four-worker generic throughput rose
   7.9% [−0.7%, +17.3%] and only 2.5% in J. Automatic CLI gained 1.6%.
   Wikidata gave +2.0% ordinary and −4.2% aligned. Its replay slowed
   from 65 to 70 ms. **Stop.** The submitted code keeps the original cadence.
2. **Downstream code generation.** [Normal consumer](evidence/dep.csv)
   v3 / generic at four workers was 1.036 and 1.009. Holding ISA generic
   in the [profile comparison](evidence/profiles.csv), one codegen unit
   alone gave 1.303 [1.197, 1.418] and 1.340 [1.267, 1.417] against the
   default Cargo consumer. Adding fat LTO gave 1.344 and 1.315 against
   the same default. At two workers v3 alone gave 1.021 and 0.973 while
   one unit with fat LTO gave 1.224 and 1.415. This larger loss is present
   on the normal generic library path and survives targeting v3. Profile
   controls establish headroom. Only a same-profile source comparison
   measures what a library patch recovers.
