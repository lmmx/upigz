# Forecast before the first build

Published 0.1.5 on 1 January, 10:34 UTC. [Rule](RULE.md) · [counts and reference timings](data/before.json) · [forecast](data/forecast.json). This uses only the release and the deferred grouped work. Counts in instructions from the archived 4-worker driver, recalculated from the raw profiles.

| Change | First body | Outlined u16 overlap | Join | Other first | First total | Byte replay |
|---|---:|---:|---:|---:|---:|---:|
| Snapshot and packet vs release | −35,810,243 | +1,522,256 | 0 | 0 | −34,287,987 | −129,763,222 |
| Add paired literals to packet | +42,171,578 | 0 | +34,754,249 | −251,994 | +76,673,833 | +14,638 |
| Both vs release | +6,361,335 | +1,522,256 | +34,754,249 | −251,994 | +42,385,846 | −129,748,584 |

The 42M is a net charge, not the join loop. At ~14.99M literal actions, a roughly 30-instruction repeated capacity test, append, clamp, ring span, byte reorder, scalar widening and two cursor advances can outweigh 7.34M fewer lookups. The three dispatch branches barely change their simulated miss count. The later accumulation attempt added another 25,023,684 first-pass instructions. Most body instructions have no unique source line after inlining. Use function deltas rather than assigning unlabelled instructions to statements.

Here the new release 4-worker profile has 1.875G first-pass instructions, 16.78M first D-cache and 2.30M second-cache data misses on Wikidata, vs 2.900G / 26.11M / 3.88M on Silesia. Cachegrind simulates a shared 32 KiB and 256 KiB hierarchy with 64-byte lines, not DRAM or retired cycles. [Mirrored same-cut diagnostic](data/reference.log), six measured rounds per arm with both replays verified. Wikidata medians in ms are 202.878 first, 1.720 handoff, 62.708 worker or 60.383 striped including CRC. The prior combination gives 197.715, 1.690, 54.416 or 54.098. Silesia first pass is 294.993 vs 282.956 with substantial drift. Do not infer an improvement from that pair alone.

Recomputed the previous [ordered trace](https://github.com/lmmx/upigz/blob/04b9c748844755eecd8cfa618b90923755ff3eda/research/successor/data/exposure.txt) and [dependency paths](https://github.com/lmmx/upigz/blob/04b9c748844755eecd8cfa618b90923755ff3eda/research/successor/data/critical.json). At 16, only 22.74 of 119.77 VM ms elapse while the oldest unretired chunk is in discovery and 44.11 before writing. On the i9-anchored schedule the median release path contains 16.24 ms of discovery out of 20.71 ms, plus 4.48 ms unchanged residual. This includes worker availability. It is neither a stage measurement on Intel nor a claim that all waiting can be removed. 10.655 to 12 needs 2.823 ms saved, not simply 10% less work.

## One word for both destinations

Keep the independent snapshot and packet replay as a priced component. Use a new parallel root entry with a redundant literal byte, allowing one contiguous two-byte store to the tape and one masked four-byte store to 16-bit history. Encode the count above the shift in the low byte, so consuming needs no payload extraction. Keep only the low six count bits live across refills. Preserve canonical exceptions, no root enlargement. Use an initialized short runway within the existing fallible stripe reserve and advance a local cursor. Publish only its committed prefix. Retain the cold tail, exact overlap handling and real CRC. Avoid touching an unused 66 KiB at each block or extra allocation. Test a no-join ablation to distinguish loop savings from pair savings.

At 15M actions, deleting 10–15 instructions per action would save 150–225M. Charge the same 35M join and allow for cursor checks, initialization, packing and spills. Aim for under 1.70G first-pass instructions including setup, no more than 17.5M D1 misses there and a 15% reduction in first-pass time with no assumed branch win. This is a deliberately demanding hypothesis relative to the instruction saving. Replay 14% faster in elapsed service, both routes. Hold everything else fixed. Median predicted savings at 10/16/20 are 3.630/2.995/2.787 ms and rates 10.955/12.093/11.968 GB/s. Silesia has ~0.46M joins. Expect at best parity in the first pass there, check it directly.

Falsify this representation on the same boundaries, exact outputs first, then inspect the generated code. If below 10% shorter Wikidata first pass or if Silesia loses materially, pursue a distinct, separately priced reduction only if the observed costs justify one. No layout search or favorable-cell selection. Final end-to-end screen still follows RULE.md.
