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

## 31 December 2026, 18:34 UTC

**VALID: PASS** on the [registered recheck](https://github.com/lmmx/upigz/blob/093c6dd4060f833d9cd312fd464e4a6b7091ac9a/i9-qual-0-1-5/20261231T183427Z.tar.gz) at `93b7bd72664d5cea92e48c000855d65183cd3566`. No gate exception. The [first verdict](#31-december-2026-1711-utc) is unchanged. There was no third attempt.

| Matched ordinary calls | Published 0.1.4 (GB/s) | d529610 (GB/s) | Candidate time / 0.1.4 time (95% interval) |
| --- | ---: | ---: | ---: |
| Wikidata stream 20T | 9.3819 | 10.5848 | 0.8864 (0.8782–0.8946) |
| Wikidata stream 10T | 8.3349 | 9.5692 | 0.8710 (0.8515–0.8909) |
| Wikidata fresh 20T | 8.5001 | 9.2352 | 0.9204 (0.9107–0.9302) |
| Silesia stream 20T | 4.2196 | 4.7092 | 0.8960 (0.8915–0.9006) |
| Silesia fresh 20T | 4.2220 | 4.6458 | 0.9088 (0.9032–0.9144) |
| Wikidata command 1T | 1.4675 | 1.4666 | 1.0006 (0.9951–1.0061) |

**10.5848462495 GB/s** (95% interval 10.5057770679–10.6645105261) through `Decoder::decode_to`. Wall time fell from 28.6066 to 25.3556 ms, saving 3.2510 ms (11.36%). CPU ratio 0.8774, occupancy 15.84 vs 15.68. Including recorded load, output drop and teardown gives 0.9224 (0.9158–0.9292). The entire 20T command took 0.9068 of baseline and its alternate layout took 0.9209. The target call's peak was 67.895 vs 67.793 MiB. The peak ratios across all 34 cells were 0.99819–1.00264. The 26 cells with more than one worker all had upper time limits below one.

[All 34 recheck cells](evidence/recheck.json) reproduced from the unfiltered schedule. Again, all 16 frozen files and 16 manifest entries matched. All 68 exact outputs, 4,301 health rows (41–88 °C, no throttle increment), 4,300 timings and eight A/A controls checked out. The unrestricted i9 had the same identity and settings. The [binary comparison](evidence/guard-combined.json) checked all bytes of the seven executables across attempts. The launcher matched exactly. The remaining six differed only in GNU build IDs and non-loaded debug information. Their code, data and section layout matched byte for byte.

The earlier ordinary command loss at 1T did not repeat beyond noise. Across both runs the descriptive wall time ratio is 1.00338 (0.99957–1.00720). [Calculation](pair_guard.py) uses all 128 post-warmup log ratios in chronological order and the wider interval from 64 mirrored pairs or 32 adjacent batches. The midpoint is the geometric mean of the two run estimates. Only the registered gates on the separate runs decide qualification. The [conditional release disposition](https://github.com/lmmx/upigz/blob/608bb072e522416f62f3668cac98d35da6a69c1c/docs/journal/2026-12-31-i9-qual-0.1.5/disposition.md) for a repeated loss was never needed.

## Recount

Fetch the immutable recipe, candidate and evidence commits in the local clone. Set `REVIEWED` to the reviewed qualification checkout. The script checks the local scorer against the frozen digest before importing it. It reads the archive from Git by commit and verifies both its external digest and its manifest.

```sh
P=research/decode_budget
python3 "$P/recount.py" 4511411893d3c8ed9e5bf76482ba6068354a39b8 i9-qual-0-1-5/20261231T171113Z.tar.gz e5a9833639a5276ec800d5075c95d4dcc11d784fe94c4b60be71e144b0b6b228 "$REVIEWED" | cmp - "$P/evidence/qualification.json"
python3 "$P/recount.py" 093c6dd4060f833d9cd312fd464e4a6b7091ac9a i9-qual-0-1-5/20261231T183427Z.tar.gz e532f7f206844b16ca2b8538697f934717db0c7b183a06c00347a48c76a285db "$REVIEWED" | cmp - "$P/evidence/recheck.json"
python3 "$P/pair_guard.py" "$P/evidence/qualification.json" "$P/evidence/recheck.json" | cmp - "$P/evidence/guard-combined.json"
```
