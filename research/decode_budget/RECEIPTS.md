# Fixed-span decoder on the physical i9-10900K

[Registered recipe](https://github.com/lmmx/upigz/blob/6e6fa5ef8153a17510926176ffb036bb8eee908c/docs/journal/2026-12-31-i9-qual-0.1.5/registration.md) · [candidate d529610](https://github.com/lmmx/upigz/commit/d529610426e4a6118775b05aa6e3724a9680f25a) · [VM ablations](ABLATION.md) · [policy recheck](https://github.com/lmmx/upigz/blob/93b7bd72664d5cea92e48c000855d65183cd3566/docs/journal/2026-12-31-i9-qual-0.1.5/rerun.md)

## 31 December 2026, 17:11 UTC

**VALID: FAIL (primary_no_loss)** on the [first attempt](https://github.com/lmmx/upigz/blob/4511411893d3c8ed9e5bf76482ba6068354a39b8/i9-qual-0-1-5/20261231T171113Z.tar.gz). The 20-thread speed target was met with room to spare. The 1-thread Wikidata command failed its separate guard. This receipt remains the [first observation](../resource_model/evidence/decode_i9_observed_cells.json) against the [two forecasts](https://github.com/lmmx/upigz/blob/ebecd6a76ab449a23badca78e44a8486c916b066/research/resource_model/evidence/decode_i9_forecast_cells.json), whatever the recheck decides.

| Matched ordinary calls | Published 0.1.4 (GB/s) | d529610 (GB/s) | Candidate time / 0.1.4 time (95% interval) |
| --- | ---: | ---: | ---: |
| Wikidata stream 20T | 9.3254 | 10.6304 | 0.8772 (0.8690–0.8856) |
| Wikidata stream 10T | 8.3259 | 9.5359 | 0.8731 (0.8555–0.8911) |
| Wikidata fresh 20T | 8.4852 | 9.2347 | 0.9188 (0.9076–0.9302) |
| Silesia stream 20T | 4.2091 | 4.7214 | 0.8915 (0.8854–0.8976) |
| Silesia fresh 20T | 4.2263 | 4.6404 | 0.9108 (0.9042–0.9174) |
| Wikidata command 1T | 1.4733 | 1.4642 | 1.0062 (1.0003–1.0120) |

The public bounded call delivered 268,385,295 bytes in 25.2470 ms against 28.7800 ms paired, saving 3.5330 ms. Candidate 95% interval **10.5433–10.7181 GB/s**. The historical 9.3542 GB/s implied a 1.8528 ms budget. At the time of this run the matched baseline needed 1.9415 ms. The measured saving is close to the 3.59 ms full-transfer sensitivity estimate and larger than the half-transfer prediction. The forecast erred by +6.24 and +5.57 percentage points of baseline time at 10T and 20T. We cannot use this end-to-end measurement to apportion gains uniquely to stages.

Total call CPU fell to 0.8797 of baseline. Occupancy (total CPU / total wall) was 15.69 vs 15.74. The sum of recorded input load, call through output drop and decoder teardown still fell to 0.9179 (0.9118–0.9241). This phase sum excludes process startup and instrumentation gaps. The entire ordinary 20T Wikidata command took 0.9077 of baseline and the branch-alignment control took 0.9183. The median peak fell from 67.996 to 67.902 MiB for the target. All 34 peak ratios lay between 0.9974 and 1.0047. Buffer bounds and delivery are unchanged.

[All 34 cells](evidence/qualification.json) include point estimates followed by lower and upper limits. The scorer replay and separate interval calculations agree on every ratio, throughput, CPU ratio, memory check and gate. All eight A/A controls, 68 output checks, 4,301 health records and 4,300 timed rows were present and valid. Both arms used the same physical machine with all CPUs 0–19 allowed, no quota, stable powersave governor and temperatures of 42–75 °C.

## The single-thread guard

The Wikidata command increased from 182.170 to 183.292 ms. The 1T stream, fresh and alternative CLI layout all have intervals including parity. The public command with one worker takes the direct path. Only the parallel path changed.

A separate [Cachegrind 3.24 diagnostic](evidence/cli-1t.json) on the VM used the archived physical CLI binaries. For each executable, first check the full decoded output with `cmp`. From equally named executables in equal-length base and cand directories, run `valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --fair-sched=yes --cachegrind-out-file=counts ./upigz -p 1 "$S/corpus/wd-256.gz" >/dev/null`. Then run `python3 research/decode_budget/cli_guard.py "$S/cg"`, with the directories under `$S/cg`.

The direct body and tables each executed identical instruction, read, write and branch counts in the two runs (1,498,749,655 and 119,044,282 instructions respectively). Their normalized assembly and start offsets within cache lines matched. Absolute addresses differ. The modified parallel functions did not appear in the counts. Across the entire process the difference was +1,575 instructions in 1.786 billion. A simulator on another CPU cannot resolve an i9 layout effect, establish the cause of the guard loss or change its verdict.

## Recount

Fetch the immutable recipe, candidate and evidence commits in the local clone. Set `REVIEWED` to the reviewed qualification checkout. The script checks the local scorer against the frozen digest before importing it. It reads the archive from Git by commit and verifies both its external digest and its manifest.

```sh
P=research/decode_budget
python3 "$P/recount.py" 4511411893d3c8ed9e5bf76482ba6068354a39b8 i9-qual-0-1-5/20261231T171113Z.tar.gz e5a9833639a5276ec800d5075c95d4dcc11d784fe94c4b60be71e144b0b6b228 "$REVIEWED" | cmp - "$P/evidence/qualification.json"
```
