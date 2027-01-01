# From isolated work to the stream

**The service savings fall short.** At 16 workers the published 10.655 GB/s anchor takes 25.189 ms for 268,385,295 bytes. The 12 GB/s budget is 22.365 ms. The [first forecast](FORECAST.md) allowed 15% faster discovery by elapsed time and 14% shorter replay for 2.995 ms of modeled savings. The largest confirmed median saving was 2.387 ms. The smallest was 1.653 ms. All four combinations also missed the independent [whole-process gate](GRID.md).

## Same compressed cuts

Medians of ten measured whole-file service sums per layout, in milliseconds. Each run verified all windows, bytes and checksums. The replay columns are alternatives, each including CRC. Discovery includes table setup. Isolated handoff, standalone CRC, dispatch diagnostics and every cut remain in the [raw D](data/confirm-D.log) and [J](data/confirm-J.log) measurements and [service summary](data/chains.json). See [clocks and method](METHOD.md).

| Input | Layout | Source | Discovery | Handoff | Worker replay | Striped replay |
|---|---|---|---:|---:|---:|---:|
| Wikidata | D | 0.1.5 | 202.05 | 1.71 | 61.08 | 62.24 |
| Wikidata | D | cursor | 183.12 | 1.73 | 52.77 | 50.76 |
| Wikidata | D | runway | 187.56 | 1.70 | 54.12 | 51.15 |
| Wikidata | J | 0.1.5 | 211.13 | 1.76 | 62.20 | 63.76 |
| Wikidata | J | cursor | 195.12 | 1.75 | 56.15 | 53.26 |
| Wikidata | J | runway | 187.08 | 1.72 | 54.39 | 51.72 |
| Silesia | D | 0.1.5 | 281.70 | 3.00 | 85.28 | 78.61 |
| Silesia | D | cursor | 271.77 | 2.97 | 76.96 | 65.19 |
| Silesia | D | runway | 260.95 | 2.91 | 74.96 | 62.84 |
| Silesia | J | 0.1.5 | 279.81 | 2.96 | 84.25 | 76.12 |
| Silesia | J | cursor | 264.31 | 2.90 | 74.97 | 64.99 |
| Silesia | J | runway | 258.68 | 2.91 | 74.33 | 63.89 |

## Dependency path

The [fixed event simulation](model.py) gives the median release path 20.710 ms, including 16.237 ms for discovery through worker dependencies, and holds 4.479 ms of residual fixed. At each setting rerun the schedule for the specified change. Isolated columns describe separate experiments. They need not sum to the joint effect. Units for savings are ms at 16. Rates for 10, 16 and 20 are median decimal GB/s. The 54 cases at 16 represent calibration choices, with no sampling weights. No new Intel timing was collected.

| Source | Layout | P1 cut | P1 alone | Replay alone | Both | 10 | 16 | 20 | 16 range | ≥12 at 16 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|---:|
| cursor | D | 9.37% | 1.406 | 0.814 | 2.174 | 10.50 | 11.66 | 11.55 | 11.37–11.96 | 0 |
| cursor | J | 7.58% | 1.133 | 0.515 | 1.684 | 10.28 | 11.42 | 11.35 | 11.18–11.68 | 0 |
| runway | D | 7.17% | 1.041 | 0.571 | 1.653 | 10.27 | 11.40 | 11.36 | 11.19–11.70 | 0 |
| runway | J | 11.39% | 1.715 | 0.729 | 2.387 | 10.62 | 11.77 | 11.70 | 11.49–12.16 | 3 |

As [specified earlier](DIAGNOSTICS.md), split the two execution orders and also scale each job by its own median measured ratio. All medians still miss. The hurdle is the first whole percent reduction in release P1 service producing a 12 GB/s median with each arm’s measured replay. This is a conditional target, not a measured throughput.

| Source | Layout | First order | Reverse order | By chunk | P1 hurdle |
|---|---|---:|---:|---:|---:|
| cursor | D | 11.78 | 11.53 | 11.60 | 15% |
| cursor | J | 11.30 | 11.33 | 11.41 | 16% |
| runway | D | 11.51 | 11.28 | 11.54 | 15% |
| runway | J | 11.38 | 11.78 | 11.69 | 15% |

## What actually blocked retirement on the VM

[96 instrumented calls](data/trace.jsonl.gz) · [all intervals](data/exposure.txt). The mean 16-worker Wikidata release call took 115.67 ms. Its oldest outstanding job was in discovery for 16.92 ms, in replay for 41.31 ms and awaiting write for 45.31 ms. Cursor gave 26.20, 39.55 and 37.99 ms respectively over 115.59 ms. Runway gave 24.61, 30.62 and 34.78 over 103.53 ms. The remaining intervals include launch, ordered commit, replay admission and retirement. Even with shorter discovery service, the oldest job can spend longer in that state as other bottlenecks move. Charging all VM write wait as spare compute or dividing the sum of overlapping worker intervals by 16 would misprice this change. The uninstrumented mirrored screen remains the decision metric.
