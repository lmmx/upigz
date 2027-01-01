# Checks on direct and ordinary calls

[Interpretation and reproduction](CONTROLS.md) • [Exact source comparisons](REVIEW.md)

All contrasts use paired log ratios on the entire file in one recording. The first and duplicate controls are the identical #100 executable. Center weights those two equally on the log scale. The summary counts intervals wholly below / above parity against center. Peak memory and page fault ranges are the extremes of the point estimates against center. Process includes launch and input loading. For CLI this is also the wall measurement.

The warning table includes each duplicate elapsed estimate more than 3% away from parity. The last table includes each time or CPU interval wholly above one against any of the three references, with the two other estimates alongside. Intervals are 95% per cell with no adjustment across comparisons. No warmup deletion, outlier removal or repeated sampling on the basis of the signs. The ordinary G consumer is a separate build. C3 and C7 retain a known allocation problem irrespective of timing.

## c8-one

[Raw 12-pair study](data/c8-one.jsonl.gz) • [first control](data/c8-one-all-base.md) • [duplicate](data/c8-one-all-dup.md) • [center](data/c8-one-all-center.md) • [increment](data/c8-one-c8-r1.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| r1 | 12 | 0 / 0 | 0 / 0 | 0 / 0 | 0.9993–1.0002 | 0.9767–1.0002 |
| c8 | 12 | 0 / 0 | 0 / 0 | 0 / 0 | 0.9993–1.0005 | 0.9758–1.0023 |

Duplicate warnings in 8 of 12 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256 | stream | 1 | d | 0.9529 [0.8352, 1.0871] |
| wd-256 | stream | 1 | j | 0.9539 [0.8383, 1.0854] |
| wd-256 | fresh | 1 | d | 1.0582 [0.9713, 1.1529] |
| wd-256 | cli | 1 | d | 0.9619 [0.8532, 1.0844] |
| wd-256 | cli | 1 | j | 1.0402 [0.9350, 1.1572] |
| silesia | stream | 1 | d | 1.0315 [0.9395, 1.1324] |
| silesia | stream | 1 | j | 1.0507 [0.9699, 1.1383] |
| silesia | cli | 1 | d | 0.9500 [0.8682, 1.0394] |

| Input | Call | T | Layout | Arm | Metric | vs first | vs duplicate | vs center |
|---|---|---:|---|---|---|---:|---:|---:|
| silesia | stream | 1 | j | r1 | wall | 1.0627 [1.0083, 1.1202] | 1.0114 [0.9158, 1.1171] | 1.0368 [0.9680, 1.1105] |
| silesia | stream | 1 | j | r1 | cpu | 1.0518 [1.0011, 1.1050] | 1.0032 [0.9148, 1.1001] | 1.0272 [0.9641, 1.0944] |

## c8-members

[Raw 12-pair study](data/c8-members.jsonl.gz) • [first control](data/c8-members-all-base.md) • [duplicate](data/c8-members-all-dup.md) • [center](data/c8-members-all-center.md) • [increment](data/c8-members-c8-r1.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| r1 | 12 | 0 / 0 | 0 / 0 | 0 / 0 | 0.9994–1.0017 | 0.9780–1.0002 |
| c8 | 12 | 0 / 0 | 0 / 0 | 1 / 0 | 0.9992–1.0001 | 0.9794–1.0002 |

Duplicate warnings in 6 of 12 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256-64k | stream | 1 | d | 1.0399 [0.9478, 1.1409] |
| wd-256-64k | stream | 1 | j | 1.0692 [0.9983, 1.1450] |
| wd-256-64k | fresh | 1 | d | 1.0505 [0.9396, 1.1746] |
| wd-256-64k | cli | 1 | d | 0.9458 [0.8774, 1.0194] |
| silesia-64k | stream | 1 | d | 1.0351 [0.9900, 1.0822] |
| silesia-64k | cli | 1 | j | 0.9509 [0.8844, 1.0225] |

No adverse wall, CPU or process interval against either control or their center.

## c8-ordinary

[Raw 8-pair study](data/c8-ordinary.jsonl.gz) • [first control](data/c8-ordinary-all-base.md) • [duplicate](data/c8-ordinary-all-dup.md) • [center](data/c8-ordinary-all-center.md) • [increment](data/c8-ordinary-c8-r1.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| r1 | 20 | 5 / 0 | 5 / 0 | 4 / 0 | 0.9951–1.0026 | 0.9679–1.0108 |
| c8 | 20 | 2 / 0 | 2 / 1 | 0 / 0 | 0.9992–1.0096 | 0.9933–1.0335 |

Equal-weight parallel elapsed / CPU ratios across 4, 10, 16 and 20 workers, for this recording only.

| Input | API | r1 / center | c8 / center | c8 / r1 |
|---|---|---:|---:|---:|
| wd-256 | stream | 0.9474 / 0.9470 | 0.9892 / 0.9832 | 1.0440 / 1.0382 |
| wd-256 | fresh | 0.9483 / 0.9418 | 0.9789 / 0.9780 | 1.0322 / 1.0385 |
| silesia | stream | 0.9637 / 0.9548 | 1.0137 / 1.0050 | 1.0519 / 1.0526 |
| silesia | fresh | 0.9755 / 0.9782 | 1.0302 / 1.0338 | 1.0561 / 1.0569 |

Duplicate warnings in 10 of 20 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256 | stream | 16 | g | 1.0630 [0.9058, 1.2476] |
| silesia | stream | 16 | g | 1.0359 [0.9937, 1.0799] |
| silesia | fresh | 16 | g | 1.0411 [0.9572, 1.1322] |
| wd-256 | stream | 20 | g | 1.0383 [0.9374, 1.1500] |
| wd-256 | fresh | 20 | g | 1.0706 [1.0074, 1.1378] |
| wd-256 | fresh | 10 | g | 0.9357 [0.8348, 1.0488] |
| silesia | fresh | 10 | g | 1.0398 [0.9432, 1.1462] |
| wd-256 | stream | 1 | g | 1.0907 [0.9309, 1.2779] |
| silesia | stream | 1 | g | 0.9523 [0.8558, 1.0597] |
| wd-256 | fresh | 1 | g | 0.8468 [0.7158, 1.0016] |

| Input | Call | T | Layout | Arm | Metric | vs first | vs duplicate | vs center |
|---|---|---:|---|---|---|---:|---:|---:|
| silesia | stream | 16 | g | c8 | cpu | 1.0465 [1.0108, 1.0834] | 0.9962 [0.9648, 1.0287] | 1.0211 [0.9961, 1.0466] |
| silesia | fresh | 16 | g | c8 | wall | 1.0628 [1.0099, 1.1185] | 1.0209 [0.9401, 1.1086] | 1.0416 [0.9867, 1.0996] |
| silesia | fresh | 16 | g | c8 | cpu | 1.0785 [1.0347, 1.1241] | 1.0351 [0.9498, 1.1280] | 1.0566 [1.0005, 1.1158] |
| silesia | fresh | 20 | g | c8 | process | 1.0995 [1.0155, 1.1904] | 1.1001 [0.9760, 1.2401] | 1.0998 [0.9982, 1.2118] |
| silesia | fresh | 10 | g | c8 | cpu | 1.0404 [1.0038, 1.0783] | 0.9992 [0.8976, 1.1124] | 1.0196 [0.9553, 1.0882] |

## c7-one

[Raw 12-pair study](data/c7-one.jsonl.gz) • [first control](data/c7-one-all-base.md) • [duplicate](data/c7-one-all-dup.md) • [center](data/c7-one-all-center.md) • [increment](data/c7-one-c7-c3.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| c3 | 12 | 1 / 1 | 1 / 1 | 1 / 1 | 0.9994–1.0000 | 0.9803–1.0005 |
| c7 | 12 | 1 / 0 | 1 / 0 | 1 / 0 | 0.9993–1.0002 | 0.9767–1.0037 |

Duplicate warnings in 6 of 12 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256 | stream | 1 | d | 1.0356 [0.9445, 1.1356] |
| wd-256 | fresh | 1 | d | 1.1024 [0.9337, 1.3016] |
| wd-256 | cli | 1 | d | 1.0444 [0.9842, 1.1083] |
| wd-256 | cli | 1 | j | 1.0621 [0.9259, 1.2183] |
| silesia | stream | 1 | d | 0.9398 [0.8887, 0.9939] |
| silesia | stream | 1 | j | 0.9624 [0.9083, 1.0197] |

| Input | Call | T | Layout | Arm | Metric | vs first | vs duplicate | vs center |
|---|---|---:|---|---|---|---:|---:|---:|
| wd-256 | fresh | 1 | d | c3 | wall | 1.0859 [1.0034, 1.1752] | 0.9850 [0.8293, 1.1700] | 1.0342 [0.9311, 1.1488] |
| wd-256 | fresh | 1 | d | c3 | cpu | 1.0838 [1.0031, 1.1711] | 0.9846 [0.8310, 1.1666] | 1.0330 [0.9321, 1.1449] |
| wd-256 | fresh | 1 | d | c3 | process | 1.0811 [1.0057, 1.1620] | 0.9830 [0.8382, 1.1527] | 1.0309 [0.9368, 1.1343] |
| wd-256 | cli | 1 | d | c3 | wall | 1.1332 [1.0391, 1.2359] | 1.0851 [0.9655, 1.2194] | 1.1089 [1.0049, 1.2236] |
| wd-256 | cli | 1 | d | c3 | cpu | 1.1318 [1.0432, 1.2280] | 1.0820 [0.9674, 1.2101] | 1.1066 [1.0074, 1.2156] |
| silesia | stream | 1 | d | c3 | wall | 0.9710 [0.9117, 1.0341] | 1.0332 [1.0018, 1.0656] | 1.0016 [0.9614, 1.0435] |
| silesia | stream | 1 | d | c3 | cpu | 0.9748 [0.9203, 1.0325] | 1.0309 [1.0011, 1.0616] | 1.0025 [0.9655, 1.0409] |
| silesia | stream | 1 | d | c3 | process | 0.9949 [0.9311, 1.0632] | 1.0484 [1.0022, 1.0967] | 1.0213 [0.9716, 1.0736] |

## c7-members

[Raw 12-pair study](data/c7-members.jsonl.gz) • [first control](data/c7-members-all-base.md) • [duplicate](data/c7-members-all-dup.md) • [center](data/c7-members-all-center.md) • [increment](data/c7-members-c7-c3.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| c3 | 12 | 0 / 0 | 0 / 0 | 0 / 0 | 0.9980–1.0000 | 0.9817–1.0009 |
| c7 | 12 | 0 / 1 | 0 / 1 | 0 / 0 | 0.9995–1.0001 | 0.9807–1.0009 |

Duplicate warnings in 3 of 12 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256-64k | stream | 1 | d | 0.9502 [0.8540, 1.0572] |
| wd-256-64k | cli | 1 | d | 1.0677 [0.9625, 1.1846] |
| silesia-64k | stream | 1 | d | 0.9558 [0.8964, 1.0192] |

| Input | Call | T | Layout | Arm | Metric | vs first | vs duplicate | vs center |
|---|---|---:|---|---|---|---:|---:|---:|
| silesia-64k | stream | 1 | j | c7 | wall | 1.0594 [1.0004, 1.1219] | 1.0553 [0.9938, 1.1205] | 1.0573 [1.0021, 1.1156] |
| silesia-64k | stream | 1 | j | c7 | cpu | 1.0567 [0.9990, 1.1179] | 1.0543 [0.9938, 1.1185] | 1.0555 [1.0014, 1.1127] |

## c7-ordinary

[Raw 8-pair study](data/c7-ordinary.jsonl.gz) • [first control](data/c7-ordinary-all-base.md) • [duplicate](data/c7-ordinary-all-dup.md) • [center](data/c7-ordinary-all-center.md) • [increment](data/c7-ordinary-c7-c3.md)

| Source | Cells | Wall ↓ / ↑ | CPU ↓ / ↑ | Process ↓ / ↑ | Peak ratios | Fault ratios |
|---|---:|---:|---:|---:|---:|---:|
| c3 | 20 | 2 / 0 | 4 / 0 | 2 / 1 | 1.0001–1.0061 | 0.9936–1.0344 |
| c7 | 20 | 15 / 0 | 15 / 0 | 8 / 0 | 0.9996–1.0046 | 0.9890–1.0558 |

Equal-weight parallel elapsed / CPU ratios across 4, 10, 16 and 20 workers, for this recording only.

| Input | API | c3 / center | c7 / center | c7 / c3 |
|---|---|---:|---:|---:|
| wd-256 | stream | 0.9563 / 0.9558 | 0.8451 / 0.8381 | 0.8837 / 0.8769 |
| wd-256 | fresh | 0.9854 / 0.9821 | 0.8716 / 0.8770 | 0.8845 / 0.8929 |
| silesia | stream | 1.0140 / 1.0062 | 0.9223 / 0.9066 | 0.9095 / 0.9011 |
| silesia | fresh | 0.9793 / 0.9769 | 0.8872 / 0.9037 | 0.9059 / 0.9251 |

Duplicate warnings in 14 of 20 cells.

| Input | Call | T | Layout | Duplicate / first release, wall [95%] |
|---|---|---:|---|---:|
| wd-256 | stream | 4 | g | 1.0626 [0.9042, 1.2488] |
| silesia | stream | 4 | g | 1.0467 [0.9750, 1.1236] |
| wd-256 | fresh | 4 | g | 0.9676 [0.8799, 1.0642] |
| silesia | fresh | 4 | g | 1.0310 [0.8988, 1.1825] |
| silesia | stream | 16 | g | 1.0464 [0.9762, 1.1217] |
| wd-256 | fresh | 16 | g | 0.9422 [0.8287, 1.0712] |
| silesia | fresh | 16 | g | 0.9680 [0.8519, 1.0999] |
| wd-256 | fresh | 20 | g | 1.0667 [0.9290, 1.2249] |
| wd-256 | stream | 10 | g | 1.0743 [1.0069, 1.1462] |
| wd-256 | fresh | 10 | g | 1.0895 [0.9682, 1.2260] |
| silesia | fresh | 10 | g | 1.0400 [0.9908, 1.0917] |
| wd-256 | stream | 1 | g | 1.0749 [0.9762, 1.1836] |
| wd-256 | fresh | 1 | g | 1.0749 [0.8621, 1.3403] |
| silesia | fresh | 1 | g | 0.9565 [0.9022, 1.0140] |

| Input | Call | T | Layout | Arm | Metric | vs first | vs duplicate | vs center |
|---|---|---:|---|---|---|---:|---:|---:|
| silesia | stream | 10 | g | c3 | wall | 1.0664 [1.0151, 1.1202] | 1.0674 [0.9650, 1.1806] | 1.0669 [0.9968, 1.1418] |
| silesia | stream | 10 | g | c3 | cpu | 1.0421 [1.0013, 1.0847] | 1.0554 [0.9559, 1.1653] | 1.0488 [0.9847, 1.1170] |
| silesia | stream | 10 | g | c3 | process | 1.1051 [1.0267, 1.1896] | 1.0908 [0.9618, 1.2372] | 1.0980 [1.0055, 1.1989] |
| wd-256 | fresh | 10 | g | c3 | wall | 1.0688 [1.0231, 1.1165] | 0.9810 [0.8735, 1.1018] | 1.0240 [0.9596, 1.0926] |
| wd-256 | fresh | 10 | g | c3 | cpu | 1.0552 [1.0105, 1.1020] | 0.9778 [0.8685, 1.1009] | 1.0158 [0.9450, 1.0919] |
| wd-256 | fresh | 10 | g | c3 | process | 1.1051 [1.0236, 1.1931] | 0.9735 [0.7971, 1.1889] | 1.0372 [0.9128, 1.1786] |

## Memory and output release

[24-pair target comparison](data/c8-targets.jsonl.gz) • [Caller](../../bench/qual_0_1_4_v2/driver.rs) • [Pressure limits](C8.md#growth-check-stopped-on-c8)

A retrospective resource check of the same timed processes. Each difference is in the original units. Average both halves of one mirrored pair for each source. Subtract the indicated reference in that pair. Center uses the arithmetic mean of the two identical release labels for the absolute differences. Duplicate / base compares the identical binaries directly. Report the mean difference and a Student interval over 24 pairs. These are per-cell 95% intervals. Positive differences indicate more use.

Peak is the launcher's process maximum RSS in KiB. Retained is process VmRSS in KiB sampled by the caller after releasing any fresh output, with the input and decoder still live. These are different Linux measurements. Neither isolates allocator bytes. Faults are minor faults during the API call. The last column is a time ratio to the indicated reference, including output drop for fresh, still excluding input loading and decoder teardown. Center in the ratio column uses the same geometric mean as the main timing tables. On stream it is the call ratio.

| Input | Call | T | Layout | Arm / ref | Peak Δ KiB | Retained Δ KiB | Faults Δ | Time through drop [95%] |
|---|---|---:|---|---|---:|---:|---:|---:|
| wd-256 | stream | 16 | d | dup / base | +27.8 [-224.2, +279.9] | +21.9 [-225.1, +269.0] | -63.1 [-268.4, +142.2] | 0.9661 [0.9231, 1.0111] |
| wd-256 | stream | 16 | d | r1 / center | -39.3 [-240.5, +161.8] | -47.1 [-252.8, +158.5] | -81.6 [-265.5, +102.4] | 0.9910 [0.9450, 1.0393] |
| wd-256 | stream | 16 | d | s1 / center | +136.2 [-132.7, +405.0] | +125.5 [-142.4, +393.5] | -2.0 [-153.7, +149.6] | 0.9941 [0.9441, 1.0467] |
| wd-256 | stream | 16 | d | c8 / center | +59.7 [-125.5, +244.8] | +55.5 [-117.6, +228.7] | -65.2 [-197.1, +66.7] | 0.9322 [0.8912, 0.9751] |
| wd-256 | stream | 16 | d | c8 / r1 | +99.0 [-159.4, +357.4] | +102.7 [-153.6, +358.9] | +16.4 [-168.1, +200.8] | 0.9406 [0.8769, 1.0090] |
| wd-256 | stream | 16 | d | c8 / s1 | -76.5 [-372.5, +219.5] | -70.0 [-358.4, +218.4] | -63.1 [-261.5, +135.2] | 0.9377 [0.8918, 0.9859] |
| wd-256 | stream | 16 | j | dup / base | -103.8 [-438.3, +230.8] | -83.6 [-410.9, +243.8] | -98.8 [-275.4, +77.8] | 1.0225 [0.9727, 1.0748] |
| wd-256 | stream | 16 | j | r1 / center | -61.8 [-328.4, +204.8] | -80.8 [-346.8, +185.2] | -19.3 [-185.2, +146.6] | 0.9273 [0.8943, 0.9616] |
| wd-256 | stream | 16 | j | s1 / center | +144.1 [-275.2, +563.4] | +150.2 [-268.2, +568.7] | -28.0 [-237.8, +181.8] | 0.9554 [0.9165, 0.9960] |
| wd-256 | stream | 16 | j | c8 / center | +196.6 [-83.9, +477.1] | +203.7 [-70.4, +477.9] | +77.9 [-50.3, +206.1] | 0.9048 [0.8659, 0.9454] |
| wd-256 | stream | 16 | j | c8 / r1 | +258.4 [-71.7, +588.5] | +284.5 [-45.3, +614.3] | +97.2 [-91.4, +285.7] | 0.9757 [0.9335, 1.0198] |
| wd-256 | stream | 16 | j | c8 / s1 | +52.5 [-417.7, +522.7] | +53.5 [-414.0, +521.0] | +105.9 [-109.6, +321.3] | 0.9470 [0.9082, 0.9875] |
| wd-256 | fresh | 20 | d | dup / base | +50.0 [-15.4, +115.4] | +27.6 [-24.6, +79.8] | +24.2 [+1.7, +46.8] | 0.9981 [0.9639, 1.0336] |
| wd-256 | fresh | 20 | d | r1 / center | -12.0 [-60.4, +36.4] | -6.3 [-42.3, +29.7] | -9.8 [-33.7, +14.0] | 0.9750 [0.9548, 0.9956] |
| wd-256 | fresh | 20 | d | s1 / center | +180.2 [+139.5, +221.0] | +201.8 [+167.3, +236.3] | +44.6 [+25.8, +63.4] | 1.0015 [0.9689, 1.0352] |
| wd-256 | fresh | 20 | d | c8 / center | +176.7 [+124.6, +228.7] | +191.0 [+153.9, +228.2] | +38.9 [+15.5, +62.3] | 1.0152 [0.9619, 1.0715] |
| wd-256 | fresh | 20 | d | c8 / r1 | +188.7 [+114.6, +262.7] | +197.3 [+139.5, +255.2] | +48.7 [+8.9, +88.5] | 1.0413 [0.9881, 1.0973] |
| wd-256 | fresh | 20 | d | c8 / s1 | -3.6 [-61.6, +54.4] | -10.8 [-56.1, +34.6] | -5.7 [-29.6, +18.2] | 1.0137 [0.9582, 1.0724] |
| wd-256 | fresh | 20 | j | dup / base | -63.9 [-126.1, -1.8] | -46.2 [-98.7, +6.3] | -23.9 [-54.1, +6.2] | 1.0264 [0.9590, 1.0986] |
| wd-256 | fresh | 20 | j | r1 / center | +17.4 [-26.9, +61.6] | +26.1 [-1.0, +53.1] | +7.4 [-18.0, +32.8] | 0.9618 [0.9002, 1.0277] |
| wd-256 | fresh | 20 | j | s1 / center | +173.2 [+132.3, +214.2] | +168.5 [+138.1, +198.9] | +44.4 [+21.4, +67.5] | 0.9809 [0.9246, 1.0406] |
| wd-256 | fresh | 20 | j | c8 / center | +135.5 [+82.5, +188.6] | +133.5 [+83.2, +183.8] | +26.8 [+3.0, +50.7] | 0.9125 [0.8773, 0.9492] |
| wd-256 | fresh | 20 | j | c8 / r1 | +118.2 [+69.2, +167.1] | +107.4 [+59.0, +155.9] | +19.4 [-8.0, +46.8] | 0.9487 [0.8940, 1.0069] |
| wd-256 | fresh | 20 | j | c8 / s1 | -37.7 [-95.5, +20.2] | -35.0 [-90.2, +20.2] | -17.6 [-49.1, +13.9] | 0.9303 [0.8833, 0.9800] |
| silesia | stream | 16 | d | dup / base | +204.3 [-35.7, +444.4] | +213.0 [-31.9, +457.9] | +261.4 [+53.2, +469.5] | 1.0250 [0.9741, 1.0786] |
| silesia | stream | 16 | d | r1 / center | +47.0 [-123.1, +217.1] | +53.7 [-116.1, +223.5] | -76.3 [-232.3, +79.7] | 1.0015 [0.9618, 1.0428] |
| silesia | stream | 16 | d | s1 / center | +179.6 [+12.6, +346.6] | +205.8 [+35.4, +376.1] | +92.3 [-32.5, +217.1] | 1.0102 [0.9567, 1.0666] |
| silesia | stream | 16 | d | c8 / center | +156.2 [-31.8, +344.1] | +171.2 [-15.4, +357.7] | -34.4 [-185.9, +117.2] | 0.9875 [0.9438, 1.0332] |
| silesia | stream | 16 | d | c8 / r1 | +109.2 [-65.0, +283.3] | +117.5 [-50.6, +285.6] | +42.0 [-145.4, +229.3] | 0.9860 [0.9339, 1.0410] |
| silesia | stream | 16 | d | c8 / s1 | -23.4 [-204.3, +157.5] | -34.6 [-206.9, +137.8] | -126.6 [-274.9, +21.6] | 0.9775 [0.9202, 1.0384] |
| silesia | stream | 16 | j | dup / base | -92.8 [-241.0, +55.4] | -110.6 [-242.7, +21.6] | -194.0 [-327.2, -60.9] | 0.9962 [0.9418, 1.0537] |
| silesia | stream | 16 | j | r1 / center | -81.8 [-210.2, +46.7] | -60.5 [-190.2, +69.1] | +28.3 [-131.8, +188.4] | 0.9615 [0.9166, 1.0086] |
| silesia | stream | 16 | j | s1 / center | -44.8 [-201.2, +111.6] | -24.4 [-179.2, +130.5] | -60.9 [-193.6, +71.8] | 0.9709 [0.9202, 1.0244] |
| silesia | stream | 16 | j | c8 / center | +59.7 [-146.9, +266.2] | +84.5 [-123.7, +292.7] | -0.3 [-181.8, +181.1] | 0.9186 [0.8806, 0.9582] |
| silesia | stream | 16 | j | c8 / r1 | +141.4 [-57.4, +340.3] | +145.1 [-51.2, +341.3] | -28.6 [-204.4, +147.1] | 0.9553 [0.9076, 1.0056] |
| silesia | stream | 16 | j | c8 / s1 | +104.5 [-82.6, +291.6] | +108.9 [-79.1, +296.9] | +60.6 [-91.8, +213.0] | 0.9461 [0.8991, 0.9955] |
| silesia | fresh | 20 | d | dup / base | +31.2 [-21.6, +84.0] | +26.3 [-48.0, +100.7] | +12.9 [-11.9, +37.8] | 1.0287 [0.9782, 1.0818] |
| silesia | fresh | 20 | d | r1 / center | +93.7 [+19.8, +167.6] | +102.7 [+33.9, +171.4] | +26.8 [+0.1, +53.4] | 0.9429 [0.9082, 0.9789] |
| silesia | fresh | 20 | d | s1 / center | +128.6 [+57.7, +199.5] | +144.8 [+73.1, +216.4] | +29.9 [+3.1, +56.7] | 0.9844 [0.9463, 1.0239] |
| silesia | fresh | 20 | d | c8 / center | +194.1 [+135.8, +252.4] | +208.4 [+159.3, +257.6] | +41.1 [+18.3, +63.9] | 0.9342 [0.8939, 0.9763] |
| silesia | fresh | 20 | d | c8 / r1 | +100.4 [+3.7, +197.1] | +105.8 [+25.8, +185.7] | +14.3 [-16.0, +44.7] | 0.9907 [0.9553, 1.0275] |
| silesia | fresh | 20 | d | c8 / s1 | +65.5 [-16.9, +147.9] | +63.7 [-10.8, +138.1] | +11.2 [-17.4, +39.8] | 0.9490 [0.9046, 0.9956] |
| silesia | fresh | 20 | j | dup / base | +82.6 [-14.0, +179.1] | +94.0 [-1.8, +189.8] | +30.2 [-0.5, +60.9] | 1.0394 [0.9877, 1.0938] |
| silesia | fresh | 20 | j | r1 / center | +45.5 [-11.6, +102.5] | +25.4 [-34.3, +85.1] | +8.1 [-11.8, +28.0] | 0.9856 [0.9461, 1.0268] |
| silesia | fresh | 20 | j | s1 / center | +161.5 [+96.6, +226.4] | +178.9 [+110.6, +247.2] | +43.0 [+19.7, +66.3] | 0.9655 [0.9259, 1.0069] |
| silesia | fresh | 20 | j | c8 / center | +218.0 [+141.6, +294.3] | +231.9 [+170.6, +293.2] | +63.5 [+44.9, +82.2] | 0.9754 [0.9183, 1.0360] |
| silesia | fresh | 20 | j | c8 / r1 | +172.5 [+97.2, +247.8] | +206.5 [+133.1, +279.9] | +55.4 [+30.9, +80.0] | 0.9896 [0.9199, 1.0645] |
| silesia | fresh | 20 | j | c8 / s1 | +56.5 [-40.2, +153.2] | +53.0 [-37.7, +143.7] | +20.6 [-8.9, +50.0] | 1.0102 [0.9503, 1.0738] |

## CLI controls with identical machine code

[Linked sections](data/direct-offsets.txt) • [Interpretation](CONTROLS.md)

Each pairing changes fresh scheduling. Every listed pair has the same CLI .text bytes, size and address within its layout. The full files differ. Compare only calls made in the same rounds. The range shows the smallest and largest elapsed point estimates among the named cells. Treat these as a diagnostic of instability. Never subtract one of these shifts from a different measurement.

| Recording | Contrast | Cells | Wall range | Over 3% either way | Wall ↓ / ↑ | CPU ↓ / ↑ |
|---|---|---:|---:|---:|---:|---:|
| [c7-grid](data/c7-grid.jsonl.gz) | f1 / base | 20 | 0.9288–1.0868 | 7 | 1 / 0 | 0 / 0 |
| [c7-grid](data/c7-grid.jsonl.gz) | c7 / c3 | 20 | 0.8630–1.1221 | 11 | 1 / 0 | 0 / 0 |
| [c7-one](data/c7-one.jsonl.gz) | c7 / c3 | 4 | 0.8814–1.0276 | 2 | 2 / 0 | 2 / 0 |
| [c7-members](data/c7-members.jsonl.gz) | c7 / c3 | 4 | 0.9616–1.0098 | 1 | 0 / 0 | 0 / 0 |
| [c9-grid](data/c9-grid.jsonl.gz) | f2 / base | 20 | 0.8755–1.1708 | 14 | 0 / 1 | 0 / 1 |
| [c9-grid](data/c9-grid.jsonl.gz) | c9 / c8 | 20 | 0.9033–1.1087 | 12 | 0 / 0 | 0 / 1 |
| [c9-grid](data/c9-grid.jsonl.gz) | r9 / r1 | 20 | 0.8952–1.0984 | 15 | 0 / 0 | 0 / 0 |
