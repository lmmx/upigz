# Selected decoder, local controls

All value pairs give **successor / named control**, in that order. PO is
the original code rebuilt locally. No observation comes from a workstation
attempt. Timings are diagnostics on a CPU-limited VM.

## Constructor and full kernel

Each row uses identical compressed cuts, output length and token payload.
Each value is a whole Cachegrind process divided by the decoded size.
Build includes construction and teardown. Full includes construction,
window resolution, actual output, CRC, trailer and release. Counts include
setup. Ir counts instructions, Dw counts write references and Bcm counts
simulated conditional branch misses. A write reference can span many bytes.

| Input | T | Cut KiB | Stage vs PO | Ir/B | Dw/B | Bcm/B |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 10 | 192 | build | 6.9241 / 8.0423 | 0.7012 / 0.9429 | 0.0702 / 0.0717 |
| wd-256 | 10 | 192 | full | 10.1545 / 11.2792 | 0.9371 / 1.1825 | 0.0979 / 0.0988 |
| wd-256 | 20 | 160 | build | 6.9248 / 8.0437 | 0.7014 / 0.9433 | 0.0702 / 0.0717 |
| wd-256 | 20 | 160 | full | 10.1915 / 11.3174 | 0.9430 / 1.1892 | 0.0989 / 0.0997 |
| wd-64 | 10 | 192 | build | 7.0215 / 8.1638 | 0.7114 / 0.9577 | 0.0711 / 0.0726 |
| wd-64 | 10 | 192 | full | 10.2995 / 11.4530 | 0.9512 / 1.2018 | 0.0990 / 0.0999 |
| wd-64 | 20 | 160 | build | 7.0223 / 8.1652 | 0.7117 / 0.9582 | 0.0711 / 0.0726 |
| wd-64 | 20 | 160 | full | 10.3338 / 11.4899 | 0.9570 / 1.2086 | 0.1003 / 0.1011 |

## Complete decode processes

Medians of three simulations per descriptor, including reading and padding
the input, worker startup, allocation, finding splits, decoding and drop.
No consumer. W3 provides its requested descriptor only. PO comparisons
are withheld on any split variation. The final column asks whether all
three successor instruction counts fall below all three control counts.
This is a stability check, without statistical significance.

| Input | T | Control | Ir/B | Dw/B | Bcm/B | Ir ranges separated |
| --- | --- | --- | --- | --- | --- | --- |
| wd-256 | 10 | `w3_m3a_lin_composed:10:1024` | 10.4488 / 12.0236 | 0.9405 / 1.9897 | 0.1039 / 0.0963 | yes |
| wd-256 | 10 | `po:10:1024` | split changed | — | — | — |
| wd-256 | 20 | `w3_m3a_lin_composed:20:1024` | 10.6108 / 12.0286 | 0.9513 / 1.9936 | 0.1069 / 0.0963 | yes |
| wd-256 | 20 | `po:20:1024` | split changed | — | — | — |
| wd-64 | 10 | `w3_m3a_lin_composed:10:1024` | 10.5423 / 12.4236 | 0.9463 / 2.1768 | 0.1043 / 0.0970 | yes |
| wd-64 | 10 | `po:10:1024` | split changed | — | — | — |
| wd-64 | 20 | `w3_m3a_lin_composed:20:1024` | 10.8210 / 12.3823 | 0.9691 / 2.1363 | 0.1091 / 0.0970 | yes |
| wd-64 | 20 | `po:20:1024` | split changed | — | — | — |
| wd-64 | 10 | `w3_m3a_lin_composed:10:256` | 10.5423 / 12.9327 | 0.9463 / 2.2967 | 0.1043 / 0.1054 | yes |
| wd-64 | 20 | `w3_m3a_lin_composed:20:256` | 10.8210 / 12.8758 | 0.9691 / 2.2394 | 0.1091 / 0.1054 | yes |
| binary | 10 | `w3_m3a_lin_composed:10:256` | 19.3172 / 23.1915 | 1.6598 / 3.0760 | 0.1480 / 0.1573 | yes |
| binary | 20 | `w3_m3a_lin_composed:20:256` | 19.3937 / 23.3103 | 1.6130 / 3.1841 | 0.1511 / 0.1575 | yes |
| heldout-docs | 10 | `w3_m3a_lin_composed:10:1024` | 21.7134 / 21.4349 | 2.0645 / 3.5141 | 0.1644 / 0.1040 | no |

## Native resources and time

Fifteen independent calls per descriptor. Values are medians. The API
starts with padded input. Life is each process's API plus immediate
release, with no intervening consumer. CPU and minor faults run through
release. Peak memory includes setup. The same candidate observations
appear once for each applicable control. Each control is named with its
own thread count and requested chunk size in KiB. There is no pooling.

| Panel | Input | Candidate T | Control | API ms | Life ms | CPU ms | Faults | Peak KiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| p00 | wd-256 | 4 | `w3_m3a_lin_composed:4:1024` | 112.08 / 135.58 | 119.66 / 150.83 | 432.53 / 497.83 | 66644 / 82275 | 306924 / 366524 |
| p01 | wd-256 | 10 | `w3_m3a_lin_composed:10:1024` | 123.36 / 115.56 | 131.18 / 125.47 | 483.36 / 465.34 | 66938 / 82491 | 307964 / 367048 |
| p02 | wd-256 | 10 | `po:10:1024` | 123.36 / 108.28 | 131.18 / 118.56 | 483.36 / 467.36 | 66938 / 68962 | 307964 / 315996 |
| p03 | wd-256 | 20 | `w3_m3a_lin_composed:20:1024` | 140.36 / 119.39 | 148.30 / 127.15 | 473.20 / 444.27 | 68033 / 83352 | 312356 / 368428 |
| p04 | wd-256 | 20 | `po:20:1024` | 140.36 / 124.31 | 148.30 / 131.85 | 473.20 / 476.60 | 68033 / 69648 | 312356 / 318820 |
| p05 | wd-64 | 4 | `w3_m3a_lin_composed:4:1024` | 28.72 / 32.06 | 30.88 / 34.75 | 108.24 / 100.81 | 17489 / 22138 | 81040 / 99500 |
| p06 | wd-64 | 10 | `w3_m3a_lin_composed:10:1024` | 31.27 / 30.64 | 33.59 / 32.59 | 123.90 / 97.25 | 17782 / 22041 | 82156 / 98988 |
| p07 | wd-64 | 10 | `po:10:1024` | 31.27 / 31.09 | 33.59 / 34.29 | 123.90 / 126.13 | 17782 / 18589 | 82156 / 85316 |
| p08 | wd-64 | 20 | `w3_m3a_lin_composed:20:1024` | 37.57 / 29.98 | 40.13 / 32.04 | 125.16 / 100.02 | 18852 / 22185 | 86404 / 99500 |
| p09 | wd-64 | 20 | `po:20:1024` | 37.57 / 35.91 | 40.13 / 37.99 | 125.16 / 125.43 | 18852 / 20072 | 86404 / 91176 |
| p10 | wd-64 | 10 | `w3_m3a_lin_composed:10:256` | 31.27 / 31.57 | 33.59 / 33.40 | 123.90 / 112.82 | 17782 / 22305 | 82156 / 100144 |
| p11 | wd-64 | 20 | `w3_m3a_lin_composed:20:256` | 37.57 / 32.81 | 40.13 / 34.78 | 125.16 / 108.41 | 18852 / 22758 | 86404 / 101828 |
| p12 | binary | 4 | `w3_m3a_lin_composed:4:256` | 13.57 / 15.58 | 14.23 / 16.15 | 48.54 / 33.97 | 5126 / 7104 | 26516 / 34124 |
| p13 | binary | 10 | `w3_m3a_lin_composed:10:256` | 14.01 / 14.67 | 14.80 / 15.23 | 50.20 / 37.15 | 6205 / 7351 | 30792 / 35016 |
| p14 | binary | 20 | `w3_m3a_lin_composed:20:256` | 15.73 / 15.83 | 16.71 / 16.46 | 53.03 / 42.00 | 6940 / 7791 | 33604 / 36928 |
| p15 | heldout-docs | 4 | `w3_m3a_lin_composed:4:1024` | 25.63 / 32.59 | 26.89 / 33.66 | 81.94 / 72.39 | 9906 / 15168 | 57180 / 77976 |
| p16 | heldout-docs | 10 | `w3_m3a_lin_composed:10:1024` | 29.66 / 30.84 | 31.05 / 31.90 | 121.29 / 76.31 | 11103 / 15789 | 61872 / 80560 |
| p17 | source | 4 | `w3_m3a_lin_composed:4:64` | 2.72 / 5.35 | 2.85 / 5.41 | 6.93 / 4.75 | 743 / 926 | 4508 / 5036 |
| p18 | wd-64 | 2 | `w5_split_direct_2t:2:1024` | 46.19 / 52.12 | 48.10 / 54.29 | 84.02 / 82.34 | 18375 / 18719 | 84696 / 85956 |
| p19 | wd-64 | 2 | `w3_m3a_lin_composed:2:1024` | 46.19 / 51.43 | 48.10 / 53.91 | 84.02 / 93.33 | 18375 / 21146 | 84696 / 95276 |
| p20 | wd-256 | 2 | `w5_split_direct_2t:2:1024` | 192.66 / 213.46 | 199.64 / 220.94 | 359.79 / 338.13 | 70570 / 71543 | 322824 / 326396 |
| p21 | mm-lead2b-wd64 | 4 | `w3_m3a_lin_composed:4:1024` | 28.69 / 62.12 | 30.68 / 64.34 | 108.15 / 155.21 | 17485 / 24615 | 80960 / 109232 |
| p22 | mm-lead2b-wd64 | 10 | `w3_m3a_lin_composed:10:1024` | 31.80 / 60.58 | 34.56 / 63.03 | 121.34 / 154.03 | 17778 / 23588 | 82108 / 105288 |
| p23 | mm-10x-wd | 4 | `w3_m3a_lin_composed:4:1024` | 21.50 / 146.93 | 23.79 / 149.02 | 72.82 / 277.66 | 16443 / 23850 | 76880 / 106200 |
| p24 | mm-10x-wd | 10 | `w3_m3a_lin_composed:10:1024` | 19.14 / 138.82 | 21.42 / 141.26 | 71.28 / 263.77 | 16498 / 24343 | 76924 / 108276 |
| p25 | mm-bgzf-64k | 4 | `w5_direct_1t:1:1024` | 2.99 / 8.00 | 3.22 / 8.17 | 7.71 / 8.18 | 2115 / 2314 | 10892 / 11720 |

[Native quartiles and changes](comparisons.json) · [Split ranges](routes.json) ·
[All fixed cuts and profile ranges](summary.txt) · [Native records](raw.jsonl)
