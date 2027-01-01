# Measurements on the four-CPU VM

[Method and commands](METHOD.md) · [summary and limits](README.md)

Ratios below one favor the candidate. Parentheses show 95% paired log intervals. All tables keep both halves of every mirrored pair. No i9 candidate measurements.

## Bounded streaming confirmation

[History API driver, 16 pairs](data/confirm.jsonl). The wall ratio covers the call. CPU and peak ratios cover the process. The last column compares the same baseline executable run twice.

| Layout | Workers | Call | CPU | Peak | Duplicate call |
|---|---:|---:|---:|---:|---:|
| D | 4 | 0.9099 (0.8573–0.9656) | 0.9213 (0.8853–0.9587) | 1.0004 | 0.9818 (0.9247–1.0423) |
| D | 10 | 0.9266 (0.8952–0.9590) | 0.9249 (0.8985–0.9521) | 0.9937 | 0.9909 (0.9505–1.0330) |
| D | 16 | 0.9292 (0.8985–0.9609) | 0.9342 (0.9078–0.9613) | 1.0049 | 0.9724 (0.9422–1.0036) |
| D | 20 | 0.9459 (0.9181–0.9746) | 0.9456 (0.9157–0.9764) | 0.9954 | 1.0312 (0.9996–1.0637) |
| J | 4 | 0.9500 (0.9090–0.9929) | 0.9353 (0.9111–0.9602) | 1.0007 | 0.9979 (0.9590–1.0383) |
| J | 10 | 0.9180 (0.8710–0.9677) | 0.9157 (0.8794–0.9536) | 0.9960 | 0.9905 (0.9368–1.0472) |
| J | 16 | 0.9131 (0.8681–0.9604) | 0.9190 (0.8851–0.9542) | 0.9972 | 0.9943 (0.9317–1.0611) |
| J | 20 | 0.9655 (0.9121–1.0220) | 0.9676 (0.9194–1.0183) | 1.0020 | 1.0109 (0.9634–1.0608) |

## Contracts and memory

[Qualification driver, eight pairs per cell](data/samples.jsonl) · [80 full outputs checked first](data/checks.jsonl)

For APIs the wall and CPU clocks cover the same decode call. For the CLI they cover the command process, including input and output. The peak is process maximum RSS. Per-arm numbers show geometric means in the order 0.1.5 → candidate. J is a diagnostic CLI layout. The raw API vectors include output drop time, faults, retention and load. The physical protocol uses a different sample count, controls and a median peak gate.

### Wikidata

| Call | Workers | Wall ms | Wall ratio | CPU ms | CPU ratio | Peak MiB | Peak ratio |
|---|---:|---:|---:|---:|---:|---:|---:|
| Stream | 1 | 214.98 → 213.99 | 0.9954 (0.9113–1.0872) | 214.13 → 213.67 | 0.9979 (0.9199–1.0824) | 39.57 → 39.57 | 1.0001 |
| Stream | 4 | 89.66 → 78.91 | 0.8801 (0.8486–0.9127) | 334.52 → 294.91 | 0.8816 (0.8588–0.9050) | 64.39 → 64.37 | 0.9998 |
| Stream | 10 | 107.82 → 104.83 | 0.9723 (0.8949–1.0565) | 359.08 → 340.91 | 0.9494 (0.8759–1.0291) | 59.72 → 59.57 | 0.9974 |
| Stream | 16 | 115.58 → 110.49 | 0.9559 (0.8464–1.0796) | 370.97 → 347.81 | 0.9375 (0.8306–1.0583) | 65.56 → 65.88 | 1.0049 |
| Stream | 20 | 130.79 → 126.78 | 0.9694 (0.8439–1.1134) | 426.74 → 393.99 | 0.9232 (0.8208–1.0385) | 68.66 → 68.90 | 1.0034 |
| Fresh | 1 | 308.08 → 303.64 | 0.9856 (0.8735–1.1120) | 307.64 → 303.10 | 0.9852 (0.8747–1.1098) | 295.32 → 295.32 | 1.0000 |
| Fresh | 4 | 122.23 → 122.18 | 0.9996 (0.8924–1.1196) | 465.11 → 469.61 | 1.0097 (0.9068–1.1242) | 305.60 → 306.05 | 1.0015 |
| Fresh | 10 | 145.04 → 142.05 | 0.9794 (0.8924–1.0749) | 506.36 → 495.73 | 0.9790 (0.8969–1.0687) | 303.58 → 303.60 | 1.0001 |
| Fresh | 16 | 135.27 → 141.90 | 1.0490 (0.9756–1.1279) | 455.79 → 474.75 | 1.0416 (0.9518–1.1398) | 307.98 → 307.96 | 0.9999 |
| Fresh | 20 | 154.01 → 147.08 | 0.9550 (0.8774–1.0394) | 516.41 → 496.58 | 0.9616 (0.8999–1.0275) | 310.85 → 310.76 | 0.9997 |
| CLI | 1 | 233.29 → 244.58 | 1.0484 (0.9796–1.1220) | 232.13 → 244.16 | 1.0518 (0.9861–1.1219) | 39.53 → 39.56 | 1.0007 |
| CLI | 4 | 112.31 → 107.83 | 0.9601 (0.8825–1.0444) | 362.66 → 343.78 | 0.9479 (0.8732–1.0291) | 64.38 → 64.43 | 1.0007 |
| CLI | 10 | 135.31 → 130.00 | 0.9607 (0.8691–1.0620) | 401.94 → 381.06 | 0.9480 (0.8820–1.0191) | 59.49 → 59.35 | 0.9977 |
| CLI | 16 | 150.16 → 145.12 | 0.9664 (0.8833–1.0574) | 434.89 → 415.40 | 0.9552 (0.8766–1.0409) | 65.88 → 65.91 | 1.0004 |
| CLI | 20 | 143.13 → 134.23 | 0.9378 (0.8373–1.0503) | 387.31 → 370.99 | 0.9578 (0.8962–1.0238) | 68.87 → 68.57 | 0.9957 |
| CLI J | 1 | 235.33 → 233.25 | 0.9911 (0.9214–1.0662) | 234.51 → 232.75 | 0.9925 (0.9270–1.0626) | 39.58 → 39.58 | 1.0000 |
| CLI J | 4 | 119.72 → 105.27 | 0.8793 (0.8169–0.9465) | 392.87 → 337.75 | 0.8597 (0.8030–0.9204) | 64.41 → 64.45 | 1.0005 |
| CLI J | 10 | 133.08 → 125.57 | 0.9436 (0.8968–0.9928) | 393.96 → 365.07 | 0.9266 (0.8824–0.9731) | 59.41 → 59.82 | 1.0069 |
| CLI J | 16 | 135.91 → 134.69 | 0.9910 (0.9289–1.0573) | 397.84 → 379.08 | 0.9528 (0.9175–0.9895) | 65.62 → 65.61 | 0.9999 |
| CLI J | 20 | 143.30 → 134.31 | 0.9373 (0.8582–1.0236) | 405.70 → 382.74 | 0.9434 (0.8880–1.0023) | 68.83 → 68.48 | 0.9949 |

### Silesia

| Call | Workers | Wall ms | Wall ratio | CPU ms | CPU ratio | Peak MiB | Peak ratio |
|---|---:|---:|---:|---:|---:|---:|---:|
| Stream | 1 | 265.60 → 265.95 | 1.0013 (0.9504–1.0549) | 265.00 → 265.62 | 1.0024 (0.9545–1.0526) | 66.34 → 66.42 | 1.0012 |
| Stream | 4 | 156.49 → 153.95 | 0.9838 (0.9266–1.0445) | 580.27 → 575.91 | 0.9925 (0.9486–1.0385) | 100.71 → 100.74 | 1.0003 |
| Stream | 10 | 193.07 → 180.90 | 0.9370 (0.8661–1.0137) | 646.69 → 611.26 | 0.9452 (0.8806–1.0146) | 93.57 → 93.73 | 1.0018 |
| Stream | 16 | 213.22 → 211.38 | 0.9914 (0.9289–1.0580) | 699.01 → 690.55 | 0.9879 (0.9134–1.0685) | 101.64 → 101.78 | 1.0014 |
| Stream | 20 | 197.04 → 199.12 | 1.0105 (0.9521–1.0725) | 652.09 → 660.63 | 1.0131 (0.9643–1.0644) | 105.15 → 105.13 | 0.9998 |
| Fresh | 1 | 336.77 → 385.21 | 1.1438 (0.9047–1.4462) | 336.60 → 384.95 | 1.1437 (0.9050–1.4453) | 268.32 → 268.33 | 1.0000 |
| Fresh | 4 | 169.39 → 158.30 | 0.9345 (0.8681–1.0060) | 642.78 → 601.63 | 0.9360 (0.8739–1.0025) | 282.65 → 282.97 | 1.0011 |
| Fresh | 10 | 234.29 → 235.91 | 1.0069 (0.9276–1.0931) | 817.74 → 813.83 | 0.9952 (0.9282–1.0671) | 279.60 → 279.65 | 1.0002 |
| Fresh | 16 | 222.06 → 212.70 | 0.9578 (0.8816–1.0407) | 736.41 → 718.71 | 0.9760 (0.9031–1.0547) | 284.91 → 285.01 | 1.0003 |
| Fresh | 20 | 216.56 → 223.37 | 1.0314 (1.0023–1.0615) | 725.99 → 744.66 | 1.0257 (0.9858–1.0672) | 288.56 → 288.52 | 0.9998 |
| CLI | 1 | 291.92 → 304.70 | 1.0438 (0.9794–1.1123) | 290.90 → 303.35 | 1.0428 (0.9804–1.1091) | 66.34 → 66.33 | 0.9998 |
| CLI | 4 | 189.74 → 195.00 | 1.0277 (0.9794–1.0784) | 597.75 → 630.66 | 1.0551 (1.0141–1.0977) | 100.49 → 100.70 | 1.0021 |
| CLI | 10 | 253.58 → 247.89 | 0.9776 (0.8957–1.0669) | 772.22 → 765.50 | 0.9913 (0.9176–1.0709) | 93.51 → 93.71 | 1.0022 |
| CLI | 16 | 233.97 → 228.59 | 0.9770 (0.9185–1.0393) | 682.39 → 660.23 | 0.9675 (0.9156–1.0224) | 101.68 → 101.59 | 0.9991 |
| CLI | 20 | 242.27 → 249.09 | 1.0281 (0.9484–1.1146) | 713.38 → 738.94 | 1.0358 (0.9750–1.1005) | 104.91 → 104.97 | 1.0005 |
| CLI J | 1 | 299.67 → 319.39 | 1.0658 (0.9967–1.1397) | 298.46 → 317.19 | 1.0628 (0.9961–1.1339) | 66.34 → 66.38 | 1.0005 |
| CLI J | 4 | 168.42 → 169.71 | 1.0076 (0.9316–1.0898) | 535.19 → 526.91 | 0.9845 (0.9267–1.0459) | 100.75 → 100.72 | 0.9998 |
| CLI J | 10 | 224.84 → 223.80 | 0.9954 (0.9336–1.0613) | 681.20 → 670.31 | 0.9840 (0.9250–1.0468) | 93.45 → 93.57 | 1.0013 |
| CLI J | 16 | 230.99 → 223.99 | 0.9697 (0.9327–1.0081) | 671.25 → 654.73 | 0.9754 (0.9470–1.0046) | 101.64 → 101.62 | 0.9999 |
| CLI J | 20 | 265.61 → 257.36 | 0.9689 (0.8628–1.0882) | 770.50 → 740.02 | 0.9604 (0.8790–1.0494) | 105.06 → 104.82 | 0.9977 |

## Guard attribution

[One primary recheck](data/flags.log), 24 mirrored triples. These observations supplement the original rows. The rule on [#2](https://github.com/lmmx/upigz/pull/2#issuecomment-8268496115) identified Wikidata 1T CLI and 16T fresh. No secondary cell was re-timed to settle a flag.

| Contract | First wall | Recheck wall | Recheck CPU | Duplicate wall |
|---|---:|---:|---:|---:|
| CLI 1T | 1.0484 (0.9796–1.1220) | 1.0083 (0.9740–1.0437) | 1.0097 | 0.9910 (0.9624–1.0204) |
| Fresh 16T | 1.0490 (0.9756–1.1279) | 0.9598 (0.9237–0.9973) | 0.9749 | 0.9781 (0.9370–1.0210) |

The **Silesia fresh 1T** point exceeded 1.10. The three largest candidate calls were 828.3, 760.6, 752.0 ms. Their call CPU times were 827.4, 760.5, 751.2 ms. They were in the first and last pairs. Each incurred 51,752 minor faults, with a range of 51,751–51,753 across all 32 calls. Their separately measured input loads took 34.9, 94.4, 28.5 ms. The extra CPU was charged inside the call and the page counts barely moved. These records cannot distinguish placement, slower memory service and VM effects. The largest baseline call was 475.5 ms. Medians were 324.2 and 328.9 ms. All observations enter the geometric means and intervals. A median comparison cannot clear the guard. The 1T J CLI point also exceeded 1.05, and 20T ordinary fresh had a lower wall limit above parity. The 4T Silesia CLI CPU increase also warrants attention.

With default chunk size, [fresh](../../src/lib.rs#L238) and [streaming](../../src/lib.rs#L286) use the direct decoder for one worker, bypassing both changed modules. [Direct diagnostic](data/direct.json) on the exact guard files. No TokenDecoder, replay or commit symbols executed. In each pair the normalized assembly hashes of both the direct body and table builder agree. Their instruction, load, store and branch counts also agree. Differences in simulated cache and branch misses remain. Addresses are offsets modulo 64 for the hot body. Dynamic counts below cover the process, in millions.

| 1T case | Offset | Instructions | D1 misses | Simulated L2 data misses | Conditional misses |
|---|---:|---:|---:|---:|---:|
| Wikidata CLI | 48 → 32 | 1786.35794 → 1786.35810 | 13.01952 → 13.02268 | 0.91145 → 0.90172 | 16.44071 → 16.45640 |
| Silesia fresh | 48 → 32 | 2612.03769 → 2612.04002 | 11.53875 → 11.53173 | 4.41274 → 4.41244 | 17.51311 → 17.50491 |
| Silesia CLI J | 0 → 0 | 2757.71589 → 2757.71604 | 13.10102 → 13.09988 | 1.47268 → 1.47199 | 17.90130 → 17.91500 |

This narrows the source of risk. It does not measure the native cost of placement or exclude effects outside the two matched functions. No sample is discarded and the 1T result remains unresolved.

## Logical traffic

[Counter build](data/traffic.json), decimal MB. Surplus counts both reads and writes for matches and replay literals. First-pass literal surplus counts only stores into the byte tape and two-byte symbolic history. Rewinds count both directions. The last column counts commands accepted in packets. Worker and striped are alternative schedules of the same commands.

| File | Stage | Match surplus | Literal surplus | Rewind traffic | Grouped commands |
|---|---|---:|---:|---:|---:|
| wd-256 | p1 | 1800.09 → 1880.58 | 0.00 → 22.95 | 528.74 | 0 |
| wd-256 | worker | 836.92 → 921.23 | 118.21 → 257.02 | 0.00 | 8,861,120 |
| wd-256 | striped | 853.78 → 939.81 | 120.60 → 260.99 | 129.17 | 8,961,884 |
| silesia | p1 | 3832.29 → 3929.08 | 0.00 → 81.38 | 409.86 | 0 |
| silesia | worker | 1736.62 → 1871.16 | 234.95 → 503.56 | 0.00 | 16,938,248 |
| silesia | striped | 1821.79 → 1962.98 | 245.66 → 524.61 | 97.45 | 17,594,068 |
