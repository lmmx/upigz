# Result: three changes together against published 0.1.7 on the i9

**VALID: PASS · 1 January 2027.** The candidate passes every gate and each change shows its gain, so by the [registered rule](registration.md) all three are released, as 0.1.8. This was the first run.

## Each change's own effect

The candidate's time over the candidate without that change. Below 1 is faster.

| change | cell | forecast | measured |
|---|---|---|---|
| 106 | `stream`, 20 workers, `wd-256` | 0.959 | 0.9521 [0.9426, 0.9618] |
| 106 | the same, `wd-race` | 0.943 | 0.9389 [0.9354, 0.9423] |
| 106 | the same, `silesia` | 0.984 | 0.9790 [0.9709, 0.9872] |
| 107 | `cli`, 4 workers, `wd-256` | 0.885 (0.84 to 0.92) | 0.8965 [0.8931, 0.8999] |
| 107 | `cli`, 10 workers, `wd-256` | 0.775 (0.73 to 0.82) | 0.7991 [0.7825, 0.8160] |
| 107 | the same, `silesia` | 0.76 (0.72 to 0.80) | 0.7860 [0.7706, 0.8018] |
| 110 | `stream`, 2 workers, `wd-256` | 0.87 | 0.8791 [0.8702, 0.8880] |
| 110 | `fresh`, 2 workers, `wd-256` | 0.84 | 0.8366 [0.8270, 0.8463] |

Every forecast holds. 107's three estimates lie in their ranges, and 106's and 110's are within 0.01 of theirs.

## Against 0.1.7

Time over 0.1.7's, in the crate's own build:

| workers | `wd-256` `stream` | `wd-256` `fresh` | `wd-256` `cli` | `silesia` `stream` | `silesia` `fresh` | `silesia` `cli` |
|---:|---|---|---|---|---|---|
| 1 | 0.9996 [0.9911, 1.0080] | 1.0088 [0.9991, 1.0185] | 1.0079 [0.9984, 1.0175] | 0.9929 [0.9852, 1.0007] | 1.0012 [0.9962, 1.0064] | 1.0093 [1.0021, 1.0166] |
| 2 | 0.8737 [0.8653, 0.8822] | 0.8346 [0.8264, 0.8429] | 0.8194 [0.8134, 0.8254] | 0.8195 [0.8116, 0.8276] | 0.7986 [0.7911, 0.8063] | 0.7975 [0.7912, 0.8039] |
| 4 | 0.9994 [0.9952, 1.0036] | 1.0017 [0.9973, 1.0062] | 0.8965 [0.8932, 0.8999] | 0.9982 [0.9956, 1.0008] | 1.0002 [0.9953, 1.0050] | 0.8799 [0.8774, 0.8825] |
| 10 | 0.9978 [0.9718, 1.0244] | 1.0004 [0.9761, 1.0253] | 0.7881 [0.7715, 0.8052] | 0.9963 [0.9824, 1.0104] | 1.0051 [0.9904, 1.0200] | 0.7939 [0.7796, 0.8085] |
| 16 | 1.0009 [0.9951, 1.0066] | 0.9901 [0.9791, 1.0011] | 0.7806 [0.7681, 0.7933] | 1.0001 [0.9938, 1.0065] | 0.9986 [0.9930, 1.0042] | 0.7957 [0.7803, 0.8113] |
| 20 | 0.9537 [0.9470, 0.9605] | 0.9988 [0.9919, 1.0057] | 0.7647 [0.7466, 0.7833] | 0.9777 [0.9715, 0.9838] | 0.9969 [0.9928, 1.0009] | 0.7574 [0.7451, 0.7699] |

- **The command takes 10 to 24% less time on a long file from 4 workers up.** On 20 workers it decodes `wd-256` at 8.32 GB/s, from 6.36, and Silesia at 4.21, from 3.19. Streaming `wd-256` from memory takes 24.0 ms there and the command 32.3, so the gap is 8 ms, from 17.
- **Two workers take 13 to 20% less time,** in both contracts and both files, and stream in 13 to 15% less memory. An ordinary Cargo program gains 16 to 21%.
- **Streaming at the default of 20 workers** gains 4.6% on `wd-256`, 2.2% on Silesia and 6.1% on the longer `wd-race`, 13.15 GB/s from 12.35. 16 workers and fewer don't run that change.
- **A file outside the cache reads faster too,** which the cloud machine didn't show: 0.7209 [0.6749, 0.7701] on `wd-256` and 0.7737 [0.7287, 0.8214] on Silesia, on this machine's disk.
- **Files of 64 KiB members:** streaming on 2 workers is level, 1.0004 [0.9991, 1.0017] and 0.9998 [0.9985, 1.0011]. So 110's miss of its own limit by 0.002 on the cloud machine didn't carry over. The command on 4 workers takes 3 to 5% less.
- **One interval lies wholly above 1:** the command on one worker, Silesia, 1.0093 [1.0021, 1.0166]. One worker reads and decodes as before. The gate there is 1.05, and that cell's A/A control was 1.0078 [0.9999, 1.0157], so it says little.
- **Peak memory:** at most 1.007 of 0.1.7's.

## Provenance

- **Bundle:** [`i9-qual-0-1-8/20270101T174931Z.tar.gz`](https://github.com/lmmx/upigz/blob/08cf941acb23feeae2287541bb5f7b238dfeb369/i9-qual-0-1-8/20270101T174931Z.tar.gz), 11,845,780 bytes, SHA-256
  `4e1470df17a9aa20f6227dc6ed57a26dd3ad30b9f24db476f73bb9020155f8cd`, [posted](https://github.com/lmmx/upigz/pull/2#issuecomment-8287636469) at 18:13 UTC.
- **Head:** `742b0b1e49be6925e6a0c8474bbad605e4af5adc`. The run started at 17:49 UTC and took 24 minutes.
- **Read again from the archive:** the digest, every manifest entry, 119 of 119 exact outputs, 9,621 health records (43 to 77 °C, no throttling during the run), and the frozen scorer, which gives `report.json` exactly from the 9,620 rows. All 23 A/A controls pass, the `cold` two included.

| control | ratio [95% CI] |
|---|---|
| wd-256 stream d 1T | 1.0026 [0.9947, 1.0106] |
| wd-256 stream d 10T | 0.9812 [0.9579, 1.0051] |
| silesia stream d 1T | 0.9999 [0.9925, 1.0072] |
| silesia stream d 10T | 1.0003 [0.9859, 1.0150] |
| wd-256 fresh d 1T | 1.0010 [0.9925, 1.0095] |
| wd-256 fresh d 10T | 0.9975 [0.9792, 1.0162] |
| silesia fresh d 1T | 0.9986 [0.9899, 1.0074] |
| silesia fresh d 10T | 0.9983 [0.9813, 1.0155] |
| wd-256 cli d 1T | 0.9986 [0.9909, 1.0064] |
| wd-256 cli d 10T | 0.9966 [0.9815, 1.0120] |
| silesia cli d 1T | 1.0078 [0.9999, 1.0157] |
| silesia cli d 10T | 1.0124 [1.0025, 1.0224] |
| wd-256 stream g 2T | 0.9917 [0.9814, 1.0020] |
| silesia stream g 2T | 0.9978 [0.9909, 1.0048] |
| wd-256 fresh g 2T | 0.9997 [0.9962, 1.0032] |
| silesia fresh g 2T | 1.0016 [0.9947, 1.0085] |
| wd-race stream d 20T | 1.0030 [0.9981, 1.0079] |
| wd-256-64k stream d 2T | 1.0000 [0.9989, 1.0012] |
| wd-256-64k cli d 4T | 0.9982 [0.9969, 0.9994] |
| silesia-64k stream d 2T | 0.9999 [0.9982, 1.0016] |
| silesia-64k cli d 4T | 0.9991 [0.9971, 1.0011] |
| wd-256 cold d 10T | 0.9953 [0.9848, 1.0059] |
| silesia cold d 10T | 0.9981 [0.9910, 1.0053] |

## All cells

Times are over 0.1.7's, so below 1 is faster. `no106` is the candidate without 106, and so on.

| build | file | contract | workers | source | GB/s | time over 0.1.7's | CPUs busy | peak memory, MiB |
|---|---|---|---:|---|---:|---|---:|---:|
| `d` | wd-256 | stream | 1 | 0.1.7 | 1.933 |  | 1.00 | 40.3 |
| `d` | wd-256 | stream | 1 | cand | 1.934 | 0.9996 [0.9911, 1.0080] | 1.00 | 40.5 |
| `d` | wd-256 | stream | 2 | 0.1.7 | 2.392 |  | 2.01 | 53.9 |
| `d` | wd-256 | stream | 2 | cand | 2.737 | 0.8737 [0.8653, 0.8822] | 1.94 | 45.9 |
| `d` | wd-256 | stream | 2 | no110 | 2.406 | 0.9939 [0.9851, 1.0028] | 2.01 | 53.9 |
| `d` | wd-256 | stream | 4 | 0.1.7 | 4.322 |  | 3.80 | 65.2 |
| `d` | wd-256 | stream | 4 | cand | 4.324 | 0.9994 [0.9952, 1.0036] | 3.80 | 65.2 |
| `d` | wd-256 | stream | 10 | 0.1.7 | 9.517 |  | 9.36 | 59.5 |
| `d` | wd-256 | stream | 10 | cand | 9.539 | 0.9978 [0.9718, 1.0244] | 9.36 | 59.5 |
| `d` | wd-256 | stream | 16 | 0.1.7 | 10.723 |  | 14.25 | 65.3 |
| `d` | wd-256 | stream | 16 | cand | 10.714 | 1.0009 [0.9951, 1.0066] | 14.21 | 65.4 |
| `d` | wd-256 | stream | 20 | 0.1.7 | 10.663 |  | 15.70 | 68.0 |
| `d` | wd-256 | stream | 20 | cand | 11.181 | 0.9537 [0.9470, 0.9605] | 16.41 | 67.3 |
| `d` | wd-256 | stream | 20 | no106 | 10.645 | 1.0017 [0.9914, 1.0120] | 15.65 | 68.1 |
| `d` | silesia | stream | 1 | 0.1.7 | 1.293 |  | 1.00 | 67.2 |
| `d` | silesia | stream | 1 | cand | 1.303 | 0.9929 [0.9852, 1.0007] | 1.00 | 67.3 |
| `d` | silesia | stream | 2 | 0.1.7 | 1.395 |  | 2.07 | 86.1 |
| `d` | silesia | stream | 2 | cand | 1.702 | 0.8195 [0.8116, 0.8276] | 1.95 | 74.8 |
| `d` | silesia | stream | 2 | no110 | 1.386 | 1.0068 [0.9982, 1.0154] | 2.07 | 86.1 |
| `d` | silesia | stream | 4 | 0.1.7 | 2.439 |  | 3.83 | 101.6 |
| `d` | silesia | stream | 4 | cand | 2.443 | 0.9982 [0.9956, 1.0008] | 3.83 | 101.5 |
| `d` | silesia | stream | 10 | 0.1.7 | 4.884 |  | 9.24 | 94.2 |
| `d` | silesia | stream | 10 | cand | 4.902 | 0.9963 [0.9824, 1.0104] | 9.24 | 94.1 |
| `d` | silesia | stream | 16 | 0.1.7 | 5.223 |  | 13.61 | 101.9 |
| `d` | silesia | stream | 16 | cand | 5.222 | 1.0001 [0.9938, 1.0065] | 13.61 | 101.9 |
| `d` | silesia | stream | 20 | 0.1.7 | 5.321 |  | 15.41 | 105.3 |
| `d` | silesia | stream | 20 | cand | 5.442 | 0.9777 [0.9715, 0.9838] | 15.61 | 104.3 |
| `d` | silesia | stream | 20 | no106 | 5.328 | 0.9986 [0.9900, 1.0074] | 15.38 | 105.3 |
| `d` | wd-256 | fresh | 1 | 0.1.7 | 1.434 |  | 1.00 | 296.1 |
| `d` | wd-256 | fresh | 1 | cand | 1.422 | 1.0088 [0.9991, 1.0185] | 1.00 | 296.2 |
| `d` | wd-256 | fresh | 2 | 0.1.7 | 1.923 |  | 1.98 | 301.7 |
| `d` | wd-256 | fresh | 2 | cand | 2.304 | 0.8346 [0.8264, 0.8429] | 1.97 | 301.4 |
| `d` | wd-256 | fresh | 2 | no110 | 1.928 | 0.9977 [0.9877, 1.0077] | 1.98 | 301.7 |
| `d` | wd-256 | fresh | 4 | 0.1.7 | 3.559 |  | 3.84 | 307.0 |
| `d` | wd-256 | fresh | 4 | cand | 3.553 | 1.0017 [0.9973, 1.0062] | 3.84 | 307.0 |
| `d` | wd-256 | fresh | 10 | 0.1.7 | 7.730 |  | 9.35 | 303.9 |
| `d` | wd-256 | fresh | 10 | cand | 7.727 | 1.0004 [0.9761, 1.0253] | 9.34 | 303.9 |
| `d` | wd-256 | fresh | 16 | 0.1.7 | 8.522 |  | 14.30 | 307.8 |
| `d` | wd-256 | fresh | 16 | cand | 8.608 | 0.9901 [0.9791, 1.0011] | 14.36 | 307.8 |
| `d` | wd-256 | fresh | 20 | 0.1.7 | 9.328 |  | 17.77 | 310.5 |
| `d` | wd-256 | fresh | 20 | cand | 9.339 | 0.9988 [0.9919, 1.0057] | 17.75 | 310.5 |
| `d` | silesia | fresh | 1 | 0.1.7 | 1.022 |  | 1.00 | 269.2 |
| `d` | silesia | fresh | 1 | cand | 1.021 | 1.0012 [0.9962, 1.0064] | 1.00 | 269.4 |
| `d` | silesia | fresh | 2 | 0.1.7 | 1.202 |  | 1.97 | 277.1 |
| `d` | silesia | fresh | 2 | cand | 1.505 | 0.7986 [0.7911, 0.8063] | 1.96 | 276.6 |
| `d` | silesia | fresh | 2 | no110 | 1.203 | 0.9993 [0.9891, 1.0095] | 1.97 | 276.7 |
| `d` | silesia | fresh | 4 | 0.1.7 | 2.195 |  | 3.82 | 283.6 |
| `d` | silesia | fresh | 4 | cand | 2.195 | 1.0002 [0.9953, 1.0050] | 3.82 | 283.6 |
| `d` | silesia | fresh | 10 | 0.1.7 | 4.365 |  | 9.16 | 280.0 |
| `d` | silesia | fresh | 10 | cand | 4.343 | 1.0051 [0.9904, 1.0200] | 9.14 | 280.0 |
| `d` | silesia | fresh | 16 | 0.1.7 | 4.828 |  | 13.93 | 285.0 |
| `d` | silesia | fresh | 16 | cand | 4.835 | 0.9986 [0.9930, 1.0042] | 13.90 | 285.0 |
| `d` | silesia | fresh | 20 | 0.1.7 | 5.252 |  | 17.30 | 288.3 |
| `d` | silesia | fresh | 20 | cand | 5.269 | 0.9969 [0.9928, 1.0009] | 17.33 | 288.2 |
| `d` | wd-256 | cli | 1 | 0.1.7 | 1.788 |  | 1.00 | 40.3 |
| `d` | wd-256 | cli | 1 | cand | 1.775 | 1.0079 [0.9984, 1.0175] | 1.00 | 40.3 |
| `d` | wd-256 | cli | 2 | 0.1.7 | 2.088 |  | 1.88 | 53.8 |
| `d` | wd-256 | cli | 2 | cand | 2.548 | 0.8194 [0.8134, 0.8254] | 1.92 | 45.8 |
| `d` | wd-256 | cli | 2 | no107 | 2.439 | 0.8561 [0.8497, 0.8625] | 1.81 | 45.8 |
| `d` | wd-256 | cli | 2 | no110 | 2.179 | 0.9584 [0.9509, 0.9659] | 1.97 | 53.8 |
| `d` | wd-256 | cli | 4 | 0.1.7 | 3.410 |  | 3.20 | 64.8 |
| `d` | wd-256 | cli | 4 | cand | 3.804 | 0.8965 [0.8932, 0.8999] | 3.63 | 65.0 |
| `d` | wd-256 | cli | 4 | no107 | 3.410 | 1.0000 [0.9973, 1.0028] | 3.20 | 64.8 |
| `d` | wd-256 | cli | 10 | 0.1.7 | 6.032 |  | 6.25 | 59.4 |
| `d` | wd-256 | cli | 10 | cand | 7.654 | 0.7881 [0.7715, 0.8052] | 8.18 | 59.4 |
| `d` | wd-256 | cli | 10 | no107 | 6.116 | 0.9863 [0.9711, 1.0018] | 6.27 | 59.4 |
| `d` | wd-256 | cli | 16 | 0.1.7 | 6.398 |  | 8.87 | 65.3 |
| `d` | wd-256 | cli | 16 | cand | 8.196 | 0.7806 [0.7681, 0.7933] | 11.69 | 65.3 |
| `d` | wd-256 | cli | 16 | no107 | 6.407 | 0.9986 [0.9926, 1.0047] | 8.89 | 65.3 |
| `d` | wd-256 | cli | 20 | 0.1.7 | 6.359 |  | 9.73 | 67.9 |
| `d` | wd-256 | cli | 20 | cand | 8.315 | 0.7647 [0.7466, 0.7833] | 12.97 | 67.2 |
| `d` | wd-256 | cli | 20 | no106 | 8.038 | 0.7911 [0.7736, 0.8091] | 12.54 | 67.9 |
| `d` | wd-256 | cli | 20 | no107 | 6.578 | 0.9668 [0.9618, 0.9718] | 10.08 | 67.2 |
| `d` | silesia | cli | 1 | 0.1.7 | 1.136 |  | 1.00 | 67.2 |
| `d` | silesia | cli | 1 | cand | 1.125 | 1.0093 [1.0021, 1.0166] | 1.00 | 67.2 |
| `d` | silesia | cli | 2 | 0.1.7 | 1.194 |  | 1.91 | 86.0 |
| `d` | silesia | cli | 2 | cand | 1.497 | 0.7975 [0.7912, 0.8039] | 1.92 | 74.7 |
| `d` | silesia | cli | 2 | no107 | 1.424 | 0.8380 [0.8317, 0.8443] | 1.80 | 74.7 |
| `d` | silesia | cli | 2 | no110 | 1.255 | 0.9512 [0.9443, 0.9582] | 2.04 | 86.1 |
| `d` | silesia | cli | 4 | 0.1.7 | 1.885 |  | 3.18 | 101.4 |
| `d` | silesia | cli | 4 | cand | 2.142 | 0.8799 [0.8774, 0.8825] | 3.67 | 101.6 |
| `d` | silesia | cli | 4 | no107 | 1.880 | 1.0024 [0.9995, 1.0053] | 3.18 | 101.5 |
| `d` | silesia | cli | 10 | 0.1.7 | 3.083 |  | 6.17 | 94.0 |
| `d` | silesia | cli | 10 | cand | 3.883 | 0.7939 [0.7796, 0.8085] | 8.13 | 94.0 |
| `d` | silesia | cli | 10 | no107 | 3.052 | 1.0101 [0.9998, 1.0205] | 6.17 | 94.1 |
| `d` | silesia | cli | 16 | 0.1.7 | 3.177 |  | 8.69 | 101.7 |
| `d` | silesia | cli | 16 | cand | 3.993 | 0.7957 [0.7803, 0.8113] | 11.13 | 101.8 |
| `d` | silesia | cli | 16 | no107 | 3.147 | 1.0097 [1.0040, 1.0154] | 8.66 | 101.8 |
| `d` | silesia | cli | 20 | 0.1.7 | 3.186 |  | 9.60 | 105.2 |
| `d` | silesia | cli | 20 | cand | 4.207 | 0.7574 [0.7451, 0.7699] | 12.93 | 104.2 |
| `d` | silesia | cli | 20 | no106 | 4.106 | 0.7760 [0.7615, 0.7908] | 12.66 | 105.3 |
| `d` | silesia | cli | 20 | no107 | 3.227 | 0.9873 [0.9808, 0.9938] | 9.72 | 104.3 |
| `g` | wd-256 | stream | 2 | 0.1.7 | 2.085 |  | 2.01 | 53.9 |
| `g` | wd-256 | stream | 2 | cand | 2.471 | 0.8437 [0.8376, 0.8497] | 1.92 | 46.1 |
| `g` | wd-256 | stream | 2 | no110 | 2.178 | 0.9573 [0.9485, 0.9661] | 2.02 | 53.9 |
| `g` | silesia | stream | 2 | 0.1.7 | 1.207 |  | 2.07 | 86.2 |
| `g` | silesia | stream | 2 | cand | 1.502 | 0.8036 [0.7980, 0.8092] | 1.95 | 75.0 |
| `g` | silesia | stream | 2 | no110 | 1.270 | 0.9508 [0.9455, 0.9561] | 2.08 | 86.3 |
| `g` | wd-256 | fresh | 2 | 0.1.7 | 1.755 |  | 1.98 | 301.7 |
| `g` | wd-256 | fresh | 2 | cand | 2.143 | 0.8189 [0.8140, 0.8238] | 1.98 | 301.7 |
| `g` | wd-256 | fresh | 2 | no110 | 1.814 | 0.9673 [0.9628, 0.9719] | 1.98 | 301.7 |
| `g` | silesia | fresh | 2 | 0.1.7 | 1.070 |  | 1.97 | 277.0 |
| `g` | silesia | fresh | 2 | cand | 1.352 | 0.7913 [0.7880, 0.7946] | 1.95 | 276.7 |
| `g` | silesia | fresh | 2 | no110 | 1.110 | 0.9639 [0.9593, 0.9685] | 1.97 | 277.0 |
| `d` | wd-race | stream | 20 | 0.1.7 | 12.349 |  | 17.24 | 217.4 |
| `d` | wd-race | stream | 20 | cand | 13.149 | 0.9391 [0.9361, 0.9422] | 18.41 | 216.6 |
| `d` | wd-race | stream | 20 | no106 | 12.345 | 1.0003 [0.9950, 1.0056] | 17.21 | 217.4 |
| `d` | wd-256-64k | stream | 2 | 0.1.7 | 1.524 |  | 1.00 | 42.7 |
| `d` | wd-256-64k | stream | 2 | cand | 1.523 | 1.0004 [0.9991, 1.0017] | 1.00 | 42.8 |
| `d` | wd-256-64k | stream | 2 | no110 | 1.525 | 0.9991 [0.9979, 1.0004] | 1.00 | 42.7 |
| `d` | wd-256-64k | cli | 4 | 0.1.7 | 1.473 |  | 1.00 | 42.7 |
| `d` | wd-256-64k | cli | 4 | cand | 1.523 | 0.9674 [0.9654, 0.9694] | 1.07 | 43.0 |
| `d` | wd-256-64k | cli | 4 | no107 | 1.470 | 1.0025 [1.0011, 1.0039] | 1.00 | 42.7 |
| `d` | silesia-64k | stream | 2 | 0.1.7 | 1.048 |  | 1.00 | 69.5 |
| `d` | silesia-64k | stream | 2 | cand | 1.048 | 0.9998 [0.9985, 1.0011] | 1.00 | 69.7 |
| `d` | silesia-64k | stream | 2 | no110 | 1.047 | 1.0009 [0.9996, 1.0021] | 1.00 | 69.5 |
| `d` | silesia-64k | cli | 4 | 0.1.7 | 0.946 |  | 1.00 | 69.5 |
| `d` | silesia-64k | cli | 4 | cand | 0.997 | 0.9487 [0.9457, 0.9518] | 1.10 | 69.5 |
| `d` | silesia-64k | cli | 4 | no107 | 0.945 | 1.0005 [0.9987, 1.0023] | 1.00 | 69.5 |
| `d` | wd-256 | cold | 10 | 0.1.7 | 4.493 |  | 4.94 | 59.4 |
| `d` | wd-256 | cold | 10 | cand | 6.232 | 0.7209 [0.6749, 0.7701] | 6.89 | 59.4 |
| `d` | wd-256 | cold | 10 | no107 | 4.481 | 1.0026 [0.9908, 1.0145] | 4.92 | 59.4 |
| `d` | silesia | cold | 10 | 0.1.7 | 2.186 |  | 4.68 | 94.1 |
| `d` | silesia | cold | 10 | cand | 2.826 | 0.7737 [0.7287, 0.8214] | 6.14 | 94.0 |
| `d` | silesia | cold | 10 | no107 | 2.186 | 0.9999 [0.9942, 1.0057] | 4.70 | 94.1 |
