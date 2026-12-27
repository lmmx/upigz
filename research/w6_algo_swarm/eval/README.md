# W6 evaluation receipts (CP5)

These are the scripts that produced the frozen-candidate evaluation. They were run from a
scratch directory and are copied here byte for byte. Nothing was edited after the runs.

| File | SHA-256 | Produced |
|---|---|---|
| `cal_cg.py` | `fdc074e03b28abd8f0cb799b67d9d0bebb09ea224a187956834fd2e3e070643b` | `../CALIBRATION_W6_CG.json` (calibration corpora only, pre-freeze) |
| `eval_unseen.py` | `79998fe80c77a3b0a6910d55d09174a6fb4cb23f18e2ad53dd184a266ce6e8c3` | `../UNSEEN_EVAL_RESULTS.json`, `../UNSEEN_EVAL_SUMMARY.txt` |
| `../UNSEEN_EVAL_RESULTS.json` | `bfea1b03600cd1769fb005abdaa7deb3604148f45ab37bb4224529f5932457c5` | |
| `../UNSEEN_EVAL_SUMMARY.txt` | `bc29cc48c058a18d391fddd35efce010650c03eecb850d830317ab4858c2128a` | |
| `../CALIBRATION_W6_CG.json` | `e9d5ab9a84f6e943961cf79600b3820d8466bc8542ff8dffdcd91efc16f0869e` | |

## Binaries used

| Arm | Source commit | Binary SHA-256 (VM build) | Built (UTC) |
|---|---|---|---|
| W3 `upigz_integration_candidate` | `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d` | `6b336aee2a50f8301c3bc62563a00c3591fce9ff1372213da276196d5f97e437` | 2026-12-27 08:55:32 |
| W5 `upigz_w5_candidate` | `cc8d264347bedfdbda8453a08cd823c16d9fecdf` | `a8c0b8b10e16103aebfbc53d3ff6aa66226a8890a31cb223a5bf2b587a4108f9` | 2026-12-27 08:55:48 |
| W6 `upigz_w6_candidate` | `c90c559761ae90a319c90d8e42732aa94c77a5c6` (CP4) | `884ce67641d22bcab842c9af681a9364a6ab00319fbd4a393cc526ded365e941` | 2026-12-27 10:50:41 |

CP4 was committed at 2026-12-27 10:51:01 UTC. The unseen corpora were written between
10:51:14 and 10:51:59 UTC (file mtimes in `~/upigz-perf-corpora-v2/` and
`~/upigz-perf-corpora-val1/`), so they postdate the freeze.

## Caveats

- Paths in both scripts are absolute and specific to this VM. They are kept as run.
- The unseen exactness gate, reported as "170/170", was run inline before timing and **no
  script or log was saved**. Its exact matrix was not recorded either: the full
  17 corpora × 4 arms × t∈{1,2,4} × {stream, fresh} product would be 408 cases, not 170. So the
  170 figure cannot be reconstructed. `../audit/` re-runs the full product from a committed
  script, and the audit's result is the receipt of record.
- The Adv 3 synthetic workloads (`../adversaries/adv3_worstcase_corpora/synthetic/`) were
  generated in CP3, before the freeze, and the red-team tests were written against them. They
  are stress tests, **not** holdout data.
- Wall-time numbers come from a 4-vCPU cloud VM (Xeon 8581C) and only indicate direction.
