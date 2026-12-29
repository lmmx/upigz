# Historical receipts

VM logs at f20085fb36548b2eea1a71e66838c68d4dc462b2 • decimal GB/s from decoded bytes / mean wall time, excluding round zero.

| log | arm | n | GB/s |
|---|---|---:|---:|
| race-big4 | igzip-1t | 6 | 0.824 |
| race-big4 | rapidgzip-P4 | 6 | 0.827 |
| race-big4 | rapidgzip-P4-verify | 6 | 0.844 |
| race-big4 | upigz-P2-2M | 6 | 0.678 |
| race-big4 | upigz-P3-2M | 6 | 0.958 |
| race-big4 | upigz-P4-1M | 6 | 1.221 |
| race-big4 | upigz-P4-2M | 6 | 1.162 |
| race-safe | rapidgzip-P4 | 6 | 0.874 |
| race-safe | upigz-P4-safe | 6 | 1.165 |
| race-safe | upigz-P4-unchecked | 6 | 1.209 |
| zbmath-race | igzip-1t | 6 | 1.448 |
| zbmath-race | rapidgzip-P1 | 6 | 1.227 |
| zbmath-race | rapidgzip-P4 | 6 | 1.140 |
| zbmath-race | upigz-P4 | 6 | 1.490 |
| zbmath-race | upigz-unchecked-P4 | 6 | 1.640 |
| sota-wikidata.json | fast | 11 | 0.937 |
| sota-wikidata.json | isal | 11 | 0.896 |
| sota-wikidata.json | libdeflate | 11 | 1.053 |
| sota-wikidata.json | libdeflate-aa | 11 | 1.060 |
| sota-wikidata.json | zlib-rs | 11 | 0.771 |
| sota-binary.tar | fast | 11 | 0.513 |
| sota-binary.tar | isal | 11 | 0.465 |
| sota-binary.tar | libdeflate | 11 | 0.535 |
| sota-binary.tar | libdeflate-aa | 11 | 0.542 |
| sota-binary.tar | zlib-rs | 11 | 0.385 |
| sota-source.tar | fast | 11 | 0.596 |
| sota-source.tar | isal | 11 | 0.572 |
| sota-source.tar | libdeflate | 11 | 0.651 |
| sota-source.tar | libdeflate-aa | 11 | 0.647 |
| sota-source.tar | zlib-rs | 11 | 0.462 |

Separate wd-256 VM summaries at d669270d4873a3ba7db249c6c55794c9358200c3, output to /dev/null. Sequential arm groups. W3 median of 5 and W5 CP4 median of 3 after one warm-up. The original W3 stream CLI uses a sliding compressed input window.

| file | arm | median ms | GB/s |
|---|---|---:|---:|
| cli_baselines.csv | igzip 2.31.0 | 267.02 | 1.005 |
| cli_baselines.csv | libdeflate-gunzip 1.19 | 366.92 | 0.731 |
| cli_baselines.csv | rapidgzip 0.16.2 -P1 --verify | 372.04 | 0.721 |
| cli_baselines.csv | rapidgzip 0.16.2 -P4 --verify | 358.51 | 0.749 |
| cli_baselines.csv | upigz unmod zcat 1T | 532.76 | 0.504 |
| cli_baselines.csv | upigz unmod zcat 4T | 246.52 | 1.089 |
| cli_baselines.csv | candidate zcat stream 1T | 483.84 | 0.555 |
| cli_baselines.csv | candidate zcat stream 4T | 180.78 | 1.485 |
| cli_baselines.csv | candidate zcat fresh 1T | 566.23 | 0.474 |
| cli_baselines.csv | candidate zcat fresh 4T | 225.44 | 1.19 |
| cp4_cli.json | igzip | 428.519 | 0.626 |
| cp4_cli.json | libdeflate-gunzip | 501.988 | 0.535 |
| cp4_cli.json | w5_zcat_stream_1t | 429.03 | 0.626 |
| cp4_cli.json | w5_zcat_stream_2t | 508.825 | 0.527 |
| cp4_cli.json | w5_zcat_stream_4t | 394.384 | 0.681 |

Separate [CI run](https://github.com/lmmx/upigz/actions/runs/45063041276) on AMD EPYC 9V74 80-Core Processor, raw/979f81f38970157dcb88e7cc4975870a527dc46e.jsonl at 00ceb5ed5925921f3330d391d07e225b7eb6d5fe, decoded GB/s over mean wall time.

rustc 1.99.1, rapidgzip 0.16.2, igzip 2.31.1, libdeflate 1.23, pigz 2.8, gzip 1.14

| arm | requested | n | GB/s |
|---|---:|---:|---:|
| gzip | 1 | 10 | 0.635 |
| igzip | 1 | 10 | 1.369 |
| libdeflate | 1 | 10 | 0.990 |
| pigz | 1 | 10 | 0.603 |
| rapidgzip | 1 | 10 | 1.039 |
| rapidgzip | 2 | 10 | 0.739 |
| rapidgzip | 4 | 10 | 0.870 |
| upigz | 1 | 10 | 0.536 |
| upigz | 2 | 10 | 0.960 |
| upigz | 4 | 10 | 1.151 |

Physical archives at 9d39529146403dd95ab99f9babcebeff8c23f098 • SHA-256 checked against that tree and internal run sums where present.

- i9-independent/20261229T003531Z.tar.gz `8307b11a4dbbca760d7002584f6892d3560791d47d8265ca5d3eaafa5fac2adb` (0 inner checks) INVALID or incomplete, attempt spent
- i9-m3a/20261228T083714Z.tar.gz `73099cb45e3d38d540443b452b9f6579f5b419cab36f1afbc7ef5e2200801a0c` (9 inner checks) VALID: 4 of 4 decided: chunk10 stream PASS; chunk20 stream PASS; guard oneshot LOSS; guard stream PASS
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-D • 96 children • 8.675 GB/s
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-J • 96 children • 8.541 GB/s
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-D • 96 children • 6.649 GB/s
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-J • 96 children • 6.597 GB/s
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-D • 96 children • 8.669 GB/s
  - chunk10-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-J • 96 children • 8.555 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-D • 72 children • 8.193 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-J • 72 children • 8.137 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-D • 72 children • 6.272 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-J • 72 children • 6.232 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-D • 72 children • 8.177 GB/s
  - chunk20-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-J • 72 children • 8.144 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-D • 144 children • 5.767 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-J • 144 children • 5.778 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-D • 144 children • 5.853 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-J • 144 children • 5.786 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-D • 144 children • 5.802 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-J • 144 children • 5.751 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-D • 96 children • 7.202 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-J • 96 children • 7.106 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-D • 96 children • 7.243 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-J • 96 children • 7.124 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-D • 96 children • 7.201 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-J • 96 children • 7.092 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-D • 72 children • 6.615 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-J • 72 children • 6.590 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-D • 72 children • 6.642 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-J • 72 children • 6.601 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-D • 72 children • 6.604 GB/s
  - guard-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-J • 72 children • 6.598 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-D • 72 children • 6.278 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-J • 72 children • 6.250 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-D • 72 children • 6.275 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-J • 72 children • 6.231 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-D • 72 children • 6.282 GB/s
  - guard-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-J • 72 children • 6.247 GB/s
- i9-pay-once/20261228T102458Z.tar.gz `dda5e078c0feb5008ea57e4e9925b7298245b72ca5182fb59efeee9be5bcdece` (0 inner checks) INVALID (MACHINERY): workstation became unresponsive; rebooted 2026-12-29 around 00:17 UTC. 61/167 batches and 8784 timed samples preserved. Cause unknown.
- i9-physical/20261227T055836Z.tar.gz `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb` (9 inner checks) VALID: oneshot calloc_4k api PASS; oneshot calloc_4k drop_inc PASS; oneshot madv_hugepage api PASS; oneshot madv_hugepage drop_inc PASS; stream api PASS. Candid
  - oneshot-calloc_4k-wd-256-10 / cand-D • 168 children • 5.764 GB/s
  - oneshot-calloc_4k-wd-256-10 / cand-J • 168 children • 5.705 GB/s
  - oneshot-calloc_4k-wd-256-10 / ctrl-D • 168 children • 1.941 GB/s
  - oneshot-calloc_4k-wd-256-10 / ctrl-J • 168 children • 1.936 GB/s
  - oneshot-calloc_4k-wd-256-10 / same-D • 168 children • 5.780 GB/s
  - oneshot-calloc_4k-wd-256-10 / same-J • 168 children • 5.695 GB/s
  - oneshot-calloc_4k-wd-256-20 / cand-D • 144 children • 7.136 GB/s
  - oneshot-calloc_4k-wd-256-20 / cand-J • 144 children • 7.079 GB/s
  - oneshot-calloc_4k-wd-256-20 / ctrl-D • 144 children • 1.975 GB/s
  - oneshot-calloc_4k-wd-256-20 / ctrl-J • 144 children • 1.971 GB/s
  - oneshot-calloc_4k-wd-256-20 / same-D • 144 children • 7.115 GB/s
  - oneshot-calloc_4k-wd-256-20 / same-J • 144 children • 7.066 GB/s
  - oneshot-madv_hugepage-wd-256-10 / cand-D • 144 children • 5.315 GB/s
  - oneshot-madv_hugepage-wd-256-10 / cand-J • 144 children • 5.330 GB/s
  - oneshot-madv_hugepage-wd-256-10 / ctrl-D • 144 children • 1.843 GB/s
  - oneshot-madv_hugepage-wd-256-10 / ctrl-J • 144 children • 1.843 GB/s
  - oneshot-madv_hugepage-wd-256-10 / same-D • 144 children • 5.341 GB/s
  - oneshot-madv_hugepage-wd-256-10 / same-J • 144 children • 5.311 GB/s
  - oneshot-madv_hugepage-wd-256-20 / cand-D • 432 children • 5.208 GB/s
  - oneshot-madv_hugepage-wd-256-20 / cand-J • 432 children • 5.187 GB/s
  - oneshot-madv_hugepage-wd-256-20 / ctrl-D • 432 children • 1.738 GB/s
  - oneshot-madv_hugepage-wd-256-20 / ctrl-J • 432 children • 1.738 GB/s
  - oneshot-madv_hugepage-wd-256-20 / same-D • 432 children • 5.211 GB/s
  - oneshot-madv_hugepage-wd-256-20 / same-J • 432 children • 5.198 GB/s
  - stream-8+8-wd-256-10 / cand-D • 96 children • 6.639 GB/s
  - stream-8+8-wd-256-10 / cand-J • 96 children • 6.601 GB/s
  - stream-8+8-wd-256-10 / ctrl-D • 96 children • 2.375 GB/s
  - stream-8+8-wd-256-10 / ctrl-J • 96 children • 2.373 GB/s
  - stream-8+8-wd-256-10 / same-D • 96 children • 6.615 GB/s
  - stream-8+8-wd-256-10 / same-J • 96 children • 6.583 GB/s
  - stream-8+8-wd-256-20 / cand-D • 96 children • 6.270 GB/s
  - stream-8+8-wd-256-20 / cand-J • 96 children • 6.222 GB/s
  - stream-8+8-wd-256-20 / ctrl-D • 96 children • 2.580 GB/s
  - stream-8+8-wd-256-20 / ctrl-J • 96 children • 2.581 GB/s
  - stream-8+8-wd-256-20 / same-D • 96 children • 6.271 GB/s
  - stream-8+8-wd-256-20 / same-J • 96 children • 6.216 GB/s
- i9-qual-overnight/20261227T013206Z.tar.gz `4ae1d2df8426e400504bf38d60be90d236cbcee154254f296ae8bca9baebf907` (997 inner checks) VALID: Track B's registered rule: PASS. Track B (streaming) VALID_PASS; Track A (fresh) VALID_PASS. M3a's own variability: PERSISTS, in 8 of 48 cells over each 
- i9-qual/20261227T002842Z.tar.gz `679d950ef4713801564b0e90049f2f16ad1d2fe7ff77f938e1dba657bb0660dc` (0 inner checks) INVALID: Track B (streaming) INVALID_AA_NOISE_GATE; Track A (fresh) INVALID_AA_NOISE_GATE
- i9-race/20261122T160855Z.tar.gz `12902a786ad8428f960b7a53af7f4f7c2dfe2b14e15b8fe2ecc0b2f0af1a5162` (0 inner checks) REFUSED: the safe build failed
- i9-w6/20261227T123656Z.tar.gz `52b59060e9989c3eb4ac5747ab5f97d6e01711209a6a87be4dc8366f8fa52e5d` (9 inner checks) VALID: 3 of 4 decided: stream stream LOSS; single stream LOSS; stored oneshot INVALID; guard oneshot LOSS
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-D • 168 children • 5.621 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-J • 168 children • 5.481 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-D • 168 children • 5.830 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-J • 168 children • 5.824 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-D • 168 children • 5.604 GB/s
  - guard-oneshot-calloc_4k-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-J • 168 children • 5.518 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-D • 96 children • 7.014 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-J • 96 children • 6.867 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-D • 96 children • 7.155 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-J • 96 children • 7.207 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-D • 96 children • 7.005 GB/s
  - guard-oneshot-calloc_4k-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-J • 96 children • 6.861 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-D • 72 children • 6.270 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / cand-J • 72 children • 6.217 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-D • 72 children • 6.631 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / ctrl-J • 72 children • 6.602 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-D • 72 children • 6.305 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_1024 / same-J • 72 children • 6.205 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / cand-D • 96 children • 7.380 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / cand-J • 96 children • 7.354 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / ctrl-D • 96 children • 8.650 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / ctrl-J • 96 children • 8.651 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / same-D • 96 children • 7.392 GB/s
  - stream-stream-8+8-wd-256-10-vs-w3_m3a_lin_composed_10_256 / same-J • 96 children • 7.336 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / cand-D • 72 children • 6.263 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / cand-J • 72 children • 6.250 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / ctrl-D • 72 children • 5.689 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / ctrl-J • 72 children • 5.606 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / same-D • 72 children • 6.284 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_1024 / same-J • 72 children • 6.245 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / cand-D • 96 children • 7.391 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / cand-J • 96 children • 7.302 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / ctrl-D • 96 children • 7.111 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / ctrl-J • 96 children • 7.016 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / same-D • 96 children • 7.388 GB/s
  - stream-stream-8+8-wd-256-10-vs-w5_highthread_10_256 / same-J • 96 children • 7.286 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-D • 72 children • 6.106 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / cand-J • 72 children • 6.091 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-D • 72 children • 6.273 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / ctrl-J • 72 children • 6.230 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-D • 72 children • 6.108 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_1024 / same-J • 72 children • 6.094 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / cand-D • 72 children • 7.867 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / cand-J • 72 children • 7.798 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / ctrl-D • 72 children • 8.137 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / ctrl-J • 72 children • 8.087 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / same-D • 72 children • 7.881 GB/s
  - stream-stream-8+8-wd-256-20-vs-w3_m3a_lin_composed_20_256 / same-J • 72 children • 7.814 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / cand-D • 72 children • 6.106 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / cand-J • 72 children • 6.084 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / ctrl-D • 72 children • 5.408 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / ctrl-J • 72 children • 5.373 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / same-D • 72 children • 6.109 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_1024 / same-J • 72 children • 6.092 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / cand-D • 72 children • 7.888 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / cand-J • 72 children • 7.822 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / ctrl-D • 72 children • 6.420 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / ctrl-J • 72 children • 6.390 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / same-D • 72 children • 7.873 GB/s
  - stream-stream-8+8-wd-256-20-vs-w5_highthread_20_256 / same-J • 72 children • 7.844 GB/s
