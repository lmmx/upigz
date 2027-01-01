# Unchanged single-worker path

Default one-worker calls bypass parallel tokens and replay. The [source check](data/scope.json) pins the direct file and verifies that no other production path changed. Below are independent checks on the exact screen executables. A layout effect is possible even with identical source. These are diagnostics only. [All cells and flags](GRID.md).

## Execution checks

Cachegrind sees no changed decoder or replay function on the 36 direct calls. The work comparison uses direct body and table-builder instruction counts, read and write references and conditional branches. It leaves cache and predictor results free to vary. The assembly comparison strips absolute instruction addresses and RIP displacements. Offsets are bytes modulo 64 in release, cursor, runway order. The first summary check expected the four-worker discovery partition to be zero at one worker. It stopped on the unchanged shared lit_entry callback. All 36 profiles include that callback and no other discovery function. The corrected check admits just this exact symbol and verifies its counts alongside the direct body and tables. No profile was replaced. [Normalized disassembly hashes and sizes](data/profiles/direct.json) · [dynamic events](data/profiles.json).

| Layout | Executable | Method | All normalized hashes agree | Offsets |
|---|---|---|---|---|
| D | CLI | body | yes | 48, 16, 48 |
| D | CLI | tables_opt | yes | 32, 0, 32 |
| D | API | body | yes | 0, 16, 32 |
| D | API | tables_opt | yes | 48, 0, 16 |
| J | CLI | body | yes | 0, 32, 32 |
| J | CLI | tables_opt | yes | 0, 32, 32 |
| J | API | body | yes | 0, 32, 32 |
| J | API | tables_opt | yes | 0, 32, 32 |

0 of 24 candidate comparisons differ in direct dynamic work.

## Guard observations

All 24 observations per arm in each of the one-worker cells with a wall interval wholly above one for either candidate. CPU shown alongside the longest wall time is for that same call. No removal or correction. [All single-worker summaries](data/singles.json).

| File / contract / layout | Arm | Wall min / median / max ms | CPU at max wall ms | Minor faults min / max |
|---|---|---|---:|---|
| silesia/fresh/D | 0.1.5 | 307.6 / 326.2 / 577.3 | 577.3 | 51751 / 51752 |
| silesia/fresh/D | duplicate | 305.8 / 331.0 / 839.3 | 838.2 | 51751 / 51752 |
| silesia/fresh/D | cursor | 307.7 / 348.7 / 803.0 | 803.0 | 51752 / 51753 |
| silesia/fresh/D | runway | 311.4 / 353.6 / 771.3 | 771.2 | 51751 / 51753 |
| wd-256/cli/D | 0.1.5 | 211.4 / 225.2 / 295.2 | 295.0 | 10059 / 10063 |
| wd-256/cli/D | duplicate | 215.3 / 229.1 / 297.6 | 297.4 | 10060 / 10063 |
| wd-256/cli/D | cursor | 209.4 / 230.1 / 283.0 | 282.3 | 10060 / 10062 |
| wd-256/cli/D | runway | 212.7 / 245.5 / 350.1 | 349.4 | 10060 / 10063 |
| wd-256/cli/J | 0.1.5 | 209.5 / 220.8 / 299.6 | 293.7 | 10060 / 10063 |
| wd-256/cli/J | duplicate | 213.5 / 229.2 / 321.0 | 317.0 | 10060 / 10064 |
| wd-256/cli/J | cursor | 213.4 / 234.9 / 298.8 | 298.5 | 10060 / 10062 |
| wd-256/cli/J | runway | 211.8 / 232.9 / 344.2 | 343.5 | 10060 / 10064 |

## Interpretation

The long Silesia fresh calls also cost process CPU time. Their minor fault counts differ by only a few pages. The identical release duplicate reaches 839 ms in D. Both J executables move the body and table builder by 32 bytes modulo 64, so a placement effect is plausible. These observations do not identify a cause. In particular they neither isolate alignment from VM frequency changes nor justify dropping a slow call. All guard flags stand.
