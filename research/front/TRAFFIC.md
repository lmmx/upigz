# Work and traffic on the exact screen builds

Read the [development decomposition](WORK.md) separately. The 24 parallel rows here are complete calls of the frozen API executables, including output and setup. Every profile used the recorded executable hash and passed a byte comparison. [Raw counters](data/profiles/) · [all machine partitions](data/profiles.json) · [single-worker checks](SINGLES.md) · [service and path](PATH.md).

## Simulated events

Ir, read references, write references and mispredicted conditional branches are in millions. Fills are decimal MB, charging 64 bytes per data miss, including misses on stores, at each level separately. D1 is 32 KiB 8-way. L2 here denotes the simulated 256 KiB 4-way last cache. Cachegrind serializes all threads into shared caches. No writebacks, hardware PMU or DRAM measurements. Each cell has one instrumented pass and can vary with interleaving. P1 includes setup, body and the named u16 overlap function. Unknown routines, in particular unnamed library calls, remain in the process total only. The API driver writes the check stream to a file. Output has a different cost from the timed null sink.

### Wikidata

| T | Layout | Arm | P1 Ir | P1 R | P1 W | P1 branch misses | P1 D1 | P1 L2 | Replay Ir | All Ir | All D1 | All L2 |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | D | 0.1.5 | 1875.35 | 415.02 | 198.26 | 13.56 | 1073.77 | 172.62 | 567.86 | 2848.45 | 2286.75 | 558.43 |
| 4 | D | cursor | 1809.18 | 304.62 | 153.08 | 13.30 | 1016.56 | 139.04 | 437.21 | 2695.42 | 2279.12 | 541.88 |
| 4 | D | runway | 1916.45 | 318.04 | 182.54 | 12.37 | 1020.04 | 148.12 | 437.21 | 2801.81 | 2280.80 | 557.58 |
| 4 | J | 0.1.5 | 1962.40 | 415.02 | 198.26 | 13.54 | 1072.32 | 166.45 | 588.76 | 2961.45 | 2287.36 | 551.33 |
| 4 | J | cursor | 1911.96 | 304.62 | 153.08 | 13.05 | 1017.25 | 136.61 | 451.84 | 2811.07 | 2275.08 | 545.28 |
| 4 | J | runway | 1981.04 | 318.04 | 182.54 | 12.71 | 1019.00 | 131.07 | 451.84 | 2879.63 | 2274.87 | 531.56 |
| 16 | D | 0.1.5 | 1875.36 | 415.02 | 198.27 | 13.56 | 1073.36 | 167.97 | 573.19 | 2944.70 | 2373.31 | 622.55 |
| 16 | D | cursor | 1809.19 | 304.62 | 153.08 | 13.31 | 1016.90 | 148.86 | 445.03 | 2789.70 | 2361.98 | 638.77 |
| 16 | D | runway | 1916.46 | 318.04 | 182.55 | 12.38 | 1019.60 | 143.93 | 444.87 | 2896.90 | 2363.18 | 628.52 |
| 16 | J | 0.1.5 | 1962.41 | 415.02 | 198.27 | 13.54 | 1072.44 | 165.66 | 594.18 | 3054.15 | 2369.93 | 622.12 |
| 16 | J | cursor | 1911.97 | 304.62 | 153.08 | 13.06 | 1017.53 | 146.12 | 459.27 | 2910.71 | 2362.69 | 633.23 |
| 16 | J | runway | 1981.04 | 318.04 | 182.55 | 12.71 | 1019.69 | 148.15 | 459.27 | 2978.91 | 2362.61 | 637.20 |

### Silesia

| T | Layout | Arm | P1 Ir | P1 R | P1 W | P1 branch misses | P1 D1 | P1 L2 | Replay Ir | All Ir | All D1 | All L2 |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | D | 0.1.5 | 2900.37 | 627.31 | 301.32 | 15.39 | 1671.02 | 253.82 | 1030.46 | 4427.57 | 2772.21 | 631.60 |
| 4 | D | cursor | 2867.65 | 507.63 | 270.19 | 14.03 | 1650.59 | 252.71 | 752.64 | 4115.67 | 2755.45 | 630.78 |
| 4 | D | runway | 2976.49 | 555.29 | 320.04 | 14.00 | 1652.01 | 254.70 | 752.51 | 4223.75 | 2755.74 | 636.99 |
| 4 | J | 0.1.5 | 3036.59 | 627.31 | 301.32 | 15.43 | 1672.98 | 252.58 | 1069.57 | 4607.92 | 2771.75 | 632.65 |
| 4 | J | cursor | 2980.26 | 507.63 | 270.19 | 14.01 | 1650.69 | 258.98 | 771.82 | 4254.35 | 2758.90 | 643.37 |
| 4 | J | runway | 3047.42 | 555.29 | 320.04 | 15.25 | 1650.73 | 269.51 | 772.18 | 4321.88 | 2758.96 | 661.76 |
| 16 | D | 0.1.5 | 2900.39 | 627.31 | 301.33 | 15.39 | 1672.51 | 270.36 | 1055.56 | 5149.78 | 2950.96 | 775.65 |
| 16 | D | cursor | 2867.67 | 507.63 | 270.20 | 14.03 | 1651.80 | 269.21 | 787.13 | 4847.97 | 2934.19 | 779.41 |
| 16 | D | runway | 2976.51 | 555.29 | 320.04 | 14.00 | 1651.18 | 269.62 | 786.98 | 4956.57 | 2933.94 | 777.71 |
| 16 | J | 0.1.5 | 3036.61 | 627.31 | 301.33 | 15.43 | 1672.32 | 274.09 | 1094.04 | 5343.58 | 2950.48 | 781.40 |
| 16 | J | cursor | 2980.27 | 507.63 | 270.20 | 14.02 | 1651.79 | 270.80 | 807.23 | 4999.80 | 2935.48 | 782.71 |
| 16 | J | runway | 3047.43 | 555.29 | 320.04 | 15.25 | 1651.73 | 268.38 | 807.22 | 5067.31 | 2935.27 | 776.52 |

## Logical traffic in scratch copies

The [independent storage check](witness.py) counts the requested lengths of surplus accesses. Each match entry charges both read and write for the rounded excess, using two bytes per symbol in discovery and one per output byte in replay. Replay also charges excess literal copies. Only one replay route runs per job. Dense literal stores in discovery add one unused byte and one unused u16 for each singleton. Initialization counts the length exposed by resize, including slots later overwritten. These are separate sources of work. They need not give rise to distinct machine accesses or line transfers. Values below are decimal MB. The two candidates have equal counts. [All fields and capacities](data/witness.json).

| Input | Cut KiB | Source | P1 excess matches | P1 spare stores | P1 initialization | Worker excess matches | Worker excess literals | Striped excess matches | Striped excess literals |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|
| wd-256 | 256 | 0.1.5 | 1800.09 | 0.00 | 0.00 | 836.92 | 118.21 | 853.78 | 120.60 |
| wd-256 | 256 | both | 1880.58 | 18.87 | 43.58 | 921.23 | 257.02 | 939.81 | 260.99 |
| wd-256 | 1024 | 0.1.5 | 1800.09 | 0.00 | 0.00 | 849.98 | 120.07 | 853.91 | 120.62 |
| wd-256 | 1024 | both | 1880.58 | 18.87 | 43.86 | 935.63 | 261.11 | 939.97 | 261.05 |
| silesia | 256 | 0.1.5 | 3832.29 | 0.00 | 0.00 | 1736.62 | 234.95 | 1821.79 | 245.66 |
| silesia | 256 | both | 3929.08 | 1.69 | 2.54 | 1871.16 | 503.56 | 1962.98 | 524.61 |
| silesia | 1024 | 0.1.5 | 3832.29 | 0.00 | 0.00 | 1801.25 | 243.07 | 1822.48 | 245.75 |
| silesia | 1024 | both | 3929.08 | 1.69 | 2.56 | 1940.86 | 521.59 | 1963.73 | 524.91 |

Wikidata at 256 KiB uses 7,136,206 paired emissions and 6,290,211 dense singletons. Silesia uses 160,517 and 562,445. Both changes trade shorter instruction sequences for additional accesses to dead bytes. Overwriting those bytes with poison preserves the complete live tape and symbolic history on both inputs. This explains how reduced instruction demand can coexist with more logical traffic. It does not measure the resulting cost on a different CPU.
