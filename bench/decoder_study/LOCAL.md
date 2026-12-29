# Same-machine VM readback • 29 December 2026

**The measurement pipeline completed. The VM did not establish an ordering.** The duplicate repaired-M3a control's paired 95% interval extended outside the ±5% band in 23 of the 24 input × CPU × mode panels. Only heldout-docs fresh at one CPU fit the band. All results below are descriptive. No retiming, filtering, best-of selection, pooled speedup or record claim.

[Supplementary correctness tests](readback/checks.md) · [Raw bundle](evidence/vm-20261229) · [All panels](evidence/vm-20261229/report.md) · [258 rows including output release](evidence/vm-20261229/cells.csv) · [Commands, build digests and host](evidence/vm-20261229/manifest.json)

The shared EPYC 9V74 VM exposed five CPUs under a four-CPU quota. Every child was confined to CPU 0 or CPUs 0–3, including any helpers. The collection used f3074c1, lasted 506.2 s and estimated 0.03 outside CPUs across the monitored windows. All 180 positive checks, 180 damage probes and 1,224 measured children completed. The 24 panels each have six reversed-order observations per arm, three scheduling cycles for interval calculation. CPU frequency and throttling gates apply to the physical profile only. The [build log](evidence/vm-20261229/build.log.gz) preserves GCC 14.2's inlined standard-library memcmp bound warning in the rapidgzip CLI build. This build passed the byte and corruption checks.

## What changes with the output contract

Decimal GB/s, wd-256, 268,385,295 decoded bytes divided by mean wall time. Compare across each row. The counting sink does no output I/O. The CLI emits every byte to a fresh memory-backed regular file. First-call and warm cases have distinct scratch lifetimes. Rust reuses its scratch on the warm call. rapidgzip always opens an unindexed reader.

| Four allowed CPUs | Repaired M3a | Identical duplicate | W3 M3a | W3 M1 | rapidgzip default | rapidgzip 512 KiB |
|---|---:|---:|---:|---:|---:|---:|
| Fresh buffer | 1.995 | 1.804 | 1.899 | 1.105 | 1.119 | 1.153 |
| First count | 2.397 | 2.518 | 2.650 | 1.619 | 1.454 | 1.706 |
| Warm count | 2.594 | 2.687 | 2.838 | 1.768 | 1.563 | 1.679 |
| Process to RAM file | 1.423 | 1.093 | 1.144 | 0.894 | 1.132 | 1.218 |

The warm count took 103.46 ms wall and 397.45 ms CPU for repaired M3a, 171.76 and 579.46 ms for rapidgzip default, 159.84 and 588.88 ms at 512 KiB. The duplicate/repaired time interval was [0.923, 1.009]. For process output it widened to [0.471, 2.914]. Neither the numbers above nor the historical i9 8.61 GB/s counting result quantify delivery through a pipe, disk or downstream parser.

| One allowed CPU | Repaired M3a | W3 direct | W5 direct¹ | rapidgzip default | ISA-L / igzip | libdeflate / gunzip |
|---|---:|---:|---:|---:|---:|---:|
| Fresh buffer | 0.685 | 1.001 | 0.978 | 0.803 | 0.940 | 1.187 |
| First count | 0.855 | — | 1.341 | 1.122 | 1.317 | — |
| Warm count | 0.840 | — | 1.335 | 1.113 | 1.317 | — |
| Process to RAM file | 0.533 | — | 0.951 | 0.914 | 1.032 | 0.388 |

¹ Exploratory. The fresh W3 direct path and libdeflate require a contiguous destination. Charging release separately changes their fresh rates to 0.982 and 1.158 GB/s. Whole-process libdeflate-gunzip includes file handling and stdout. In particular the 1.187 library rate and 1.032 igzip tool rate do not form a pair. Dashes mark untested contracts.

The input also matters. On four CPUs with full process output, heldout-docs measured 0.609 GB/s for repaired M3a and 0.941 for default rapidgzip. Binary-32 measured 0.658 and 0.729. Those observations go in the opposite direction from the corresponding Wikidata means. The physical comparison stays open.

## Reproduction

From `bench/decoder_study` on `bench/decoder-study`, with the same frozen files, run

```sh
mkdir -p target
cp -R evidence/vm-20261229 target/replayed-vm
python3 report.py target/replayed-vm
diff -rq evidence/vm-20261229 target/replayed-vm
python3 readback/local.py target/replayed-vm target/gzip-study.html
```

Start with no existing target/replayed-vm. The [readback](readback/local.py) is a post-collection VM-only cross-check and viewer outside the frozen study. It recomputes all rates, ratios, intervals, timing dispersion, CPU and RSS summaries from raw records. It never scores an i9 attempt. The original scorer reproduced both generated files byte for byte from a clean checkout at f3074c1. The readback matched all 258 rows. The offline viewer was checked at 390 and 1,220 pixels across all 120 selections at each width.

The historical journal rechecks were also rerun on the pinned physical archives. Recomputed W3 spreads (80 rows), W6 comparisons (116) and repaired-M3a comparisons (44) matched their checked-in CSVs byte for byte. Maximum reported differences from archived scorers were 6.3e-14, 8.9e-16 and 8.9e-16 respectively. These are internal comparisons only.
