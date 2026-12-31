# Published upigz 0.1.0 beside current gzip decoders on the i9-10900K: the result

**30 December 2026. COMPLETE, and every control held.** One attempt, under its
[registration](registration.md), at `e4221aebfaeeb0a8d9a22b226acd6351104bd735`. It started at 15:06 UTC and was
submitted at 16:06.

- **Receipt:** `i9-compete-0-1-0/20261230T150616Z.tar.gz` on `evidence` at
  `879f632d9ed7e9dfacb3c0c161d2f4c6962a6c37`, SHA-256
  `b315c2e80a449e223a476ea79aff2a2ced7625c5b4dca3d30f2fd0dad9eaf189`.
- **Every file was there,** wd-race included. Every output was exact.
- **Every figure, interval and verdict** is on [the site](https://lmmx.github.io/upigz/benchmarks/alternatives/). Each build
  recomputes them from the receipt's raw rows ([competition.py](../../../docs/scripts/competition.py)).

upigz's throughput over the fastest rival's, at the same requested workers. **Bold** is a verdict of ahead.
"~" is unresolved, and the rest are behind.

| | 1 | 4 | 10 | 20 |
|---|---:|---:|---:|---:|
| CLI, wd-256 | −41% gzippy | **+24%** rapidgzip-rust | **+72%** gzippy | **+39%** gzippy |
| CLI, wd-race | −42% gzippy | | **+55%** gzippy | **+47%** gzippy |
| CLI, Silesia | −48% ISA-L | −20% rapidgzip | −13% rapidgzip | −13% gzippy |
| Fresh, wd-256 | −29% libdeflate | **+52%** rapidgzip-rust | **+50%** gzippy | **+40%** gzippy |
| Fresh, wd-race | −27% libdeflate | | **+37%** gzippy | **+38%** rapidgzip |
| Fresh, Silesia | −40% libdeflate | **+8%** rapidgzip | ~ +0.4% rapidgzip | ~ −2% rapidgzip |
| Streaming, wd-256 | −40% gzippy | **+47%** rapidgzip-rust | **+123%** gzippy | **+79%** gzippy |
| Streaming, wd-race | −40% gzippy | | **+119%** gzippy | **+107%** gzippy |
| Streaming, Silesia | −46% ISA-L | −6% rapidgzip | **+11%** rapidgzip | **+10%** rapidgzip |

- **On Wikidata, from 4 workers up, upigz 0.1.0 was ahead of every rival** in every contract.
- **On Silesia it was not:** rapidgzip was ahead from the command line at 4, 10 and 20 workers, and gzippy at 10 and 20.
- **At 1 worker it was behind** the best rival everywhere, by 27 to 48%.

It says nothing of later releases. 0.1.3 has [its own registration](../2026-12-31-compete-0.1.3/registration.md).
