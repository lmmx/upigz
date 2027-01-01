# Published upigz 0.1.5 beside the same gzip decoders, at every worker count from 1 to 20: the result

**1 January 2027. COMPLETE, and every control held.** One attempt, under its [registration](registration.md), at
`358d72d71258e69b07b603220b6e1e771c6ac1ce`. It ran from 23:24 UTC on 31 December to 03:30.

- **Receipt:** `i9-compete-0-1-5/20261231T232454Z.tar.gz` on `evidence` at
  `4bc2730a799e22d4bca6ed25a292f116414dfcad`, SHA-256
  `4b57e360082863793819327b5d9cf13e5c003a027f16649dac135f7fe2a88121`.
- **Readback:** the archive, and each file in it that has a recorded digest, matches. All 906 outputs were exact. The report was recomputed from the raw rows, and is
  identical. The plan is the frozen one.
- **The machine:** 86 °C at most, against a limit of 90. No throttle counter rose.
- **The control:** the two copies of upigz, at 10 workers, differed by 1.6% at most, and every interval is within 5%.
- **Every figure, interval and verdict** is on [the site](https://lmmx.github.io/upigz/benchmarks/alternatives/). Each build
  recomputes them from the receipt's raw rows ([competition.py](../../../docs/scripts/competition.py)).

upigz's throughput over the fastest rival's, at the same requested workers, for six of the twenty counts. **Bold** is a verdict of ahead.
"~" is unresolved, and the rest are behind.

| | 1 | 2 | 4 | 5 | 10 | 20 |
|---|---:|---:|---:|---:|---:|---:|
| CLI, wd-256 | −11% gzippy | **+25%** gzippy | **+46%** rapidgzip-rust | **+54%** rapidgzip-rust | **+93%** gzippy | **+87%** gzippy |
| CLI, wd-race | −12% gzippy | **+21%** rapidgzip | **+35%** rapidgzip-rust | **+41%** rapidgzip-rust | **+77%** gzippy | **+86%** gzippy |
| CLI, Silesia | −18% ISA-L | −17% rapidgzip | −14% rapidgzip | −10% rapidgzip | −5% rapidgzip | ~ −3% gzippy |
| Fresh, wd-256 | −17% libdeflate | **+27%** rapidgzip | **+91%** rapidgzip-rust | **+130%** rapidgzip-rust | **+297%** gzippy | **+377%** gzippy |
| Fresh, wd-race | −16% libdeflate | **+22%** rapidgzip | **+80%** rapidgzip-rust | **+118%** rapidgzip-rust | **+268%** gzippy | **+408%** rapidgzip |
| Fresh, Silesia | −19% libdeflate | −8% rapidgzip | **+13%** rapidgzip | **+23%** rapidgzip | **+63%** rapidgzip | **+101%** rapidgzip |
| Streaming, wd-256 | −7% gzippy | **+38%** gzippy | **+75%** rapidgzip-rust | **+94%** rapidgzip-rust | **+175%** gzippy | **+171%** gzippy |
| Streaming, wd-race | −8% gzippy | **+38%** rapidgzip | **+66%** rapidgzip-rust | **+81%** rapidgzip-rust | **+170%** gzippy | **+200%** gzippy |
| Streaming, Silesia | −11% ISA-L | −9% rapidgzip | ~ +3% rapidgzip | **+11%** rapidgzip | **+25%** rapidgzip | **+29%** rapidgzip |

- **On Wikidata, from 2 workers up, upigz 0.1.5 was ahead of the fastest rival** in every contract, at every count.
- **On Silesia,** whole output was ahead from 4 workers and streaming from 5. The command was behind rapidgzip up to 12 workers, apart from 9, and unresolved at
  9 and from 13 up.
- **At 1 worker it was behind** the fastest rival everywhere, by 7 to 19%.
- **Where each stops gaining.** On Wikidata, streaming upigz goes on rising to 19 workers and is lower at 20: 10.65 then 10.21 GB/s on wd-256, 12.96 then 12.21 on wd-race. Whole output
  was still rising at 20. rapidgzip-rust gains nothing after 7, and gzippy at most 13% after 10.
- **gzippy** used one CPU on both Wikidata files up to 5 workers, and changed to parallel decoding at 6.

It is not a measurement of what changed since 0.1.0: the two are separate runs.
