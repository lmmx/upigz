# Single-member decoder study

[Local results and replay](LOCAL.md) · [Frozen protocol](PROTOCOL.md) · [Independent review and owner-only handoff](REVIEW.md)

**No physical run was dispatched.** The local test measured current libraries and tools under matched contracts. In 23 of 24 panels the identical control missed the stability band. The comparison supports no record claim.

## What the historical numbers answer

[Receipts](history.md) are regenerated from the repository root with

```sh
git fetch origin 9d39529146403dd95ab99f9babcebeff8c23f098
git fetch origin d669270d4873a3ba7db249c6c55794c9358200c3
git fetch origin 00ceb5ed5925921f3330d391d07e225b7eb6d5fe
python3 bench/decoder_study/recover.py | diff -Z - bench/decoder_study/history.md
```

* The shared 4-vCPU VM's [race](../../scripts/race.py) timed complete processes to /dev/null, 1,342,125,409 decoded bytes. Round zero excluded, unchecked P4 1 MiB gave 1.221 GB/s, rapidgzip -P4 --verify 0.844, igzip single 0.824. The [safe race](../../scripts/race_safe.py) omitted --verify. The [zbMATH run](../../docs/journal/2026-11-22-zbmath-corpus.md) used a different 10.77 GB single member. Its igzip single took close to the wall time of four upigz workers at much lower CPU cost. The sota tables are old in-memory kernel measurements on smaller inputs, including a different Wikidata cut. None establishes today's ordering. The rolling [CI comparison](../../docs/site/benchmarks/alternatives.md) also measures a different decoder and host.
* The November [external registration](../../docs/journal/2026-11-22-i9-race-registration.md) at 9b840c08 failed before measurement. Its console log names the missing isa-l/igzip_lib.h. There is **no physical external result** in the retrieved evidence.
* On the i9 the first screen failed A/A. [Overnight](../../docs/journal/2026-12-27-i9-qual-overnight-result.md) and [fresh-process W3](../../docs/journal/2026-12-27-i9-physical-result.md) qualified composed M3a against internal controls. The receipts show descriptive raw child means per layout and label (same is the A/A duplicate, cand and ctrl are local to each panel). They do not replace the registered scores. [W6](../../docs/journal/2026-12-27-i9-w6-result.md) did not displace it.
* [Repaired M3a](../../docs/journal/2026-12-28-i9-m3a-repaired-result.md) reached 8.61 / 8.16 decimal GB/s on wd-256 at 10 / 20 workers, **reused scratch, counting sink**, 256 KiB. The 10-worker cell was variable. The fresh guard lost on heldout-docs. Retain that file and show both W3 and repaired, including losses. Original W3 has malformed-input and liveness limitations. Neither is the shipped default. Exclude the unqualified false-end patch, [interrupted pay-once](../../docs/journal/2026-12-28-i9-pay-once-result.md) and [invalid calibration](../../docs/journal/2026-12-29-i9-independent-result.md). No partial contrasts.

## Building the comparison

Use a Linux x86-64-v3 checkout with Python 3.11+, Git, curl, tar/xz, GCC/G++ 12+ with C++20, CMake, NASM 2.16+, make, and the pinned Rust 1.99.1. Run as an ordinary user. Run these steps from the study directory.

```sh
python3 inputs.py fetch
./build.sh
sha256sum -c target/build.sha256
```

Only preparation needs the network. [inputs.json](inputs.json) pins data-only Git objects, lengths and both SHA-256 digests. [inputs.py](inputs.py) independently inflates with zlib gzip framing and rejects every tail, including another member. No index, BGZF, pre-split stream, pre-scan metadata or recompression enters the decode. A stale cached file fails closed.

[sources.lock](sources.lock) pins upstream archives, including rapidgzip 0.17.0 (PyPI sdist, native C++ CLI and API with its private ISA-L assembly fork, automatic backend, zlib 1.4 and system allocator), ISA-L 2.32.1 (NASM, library and igzip), libdeflate 1.27 (API and tool), zlib 1.4, native zlib-ng 2.3.3, GNU gzip 1.15 and pigz 2.8 linked to the pinned zlib. The igzip CMake binary prints “unknown version”, so identify it by source and executable digests. No distribution CLI or Python startup substitutes for these binaries. Dispatch-capable libraries can select host-specific instructions. The Rust build uses #34's exact W3 and repaired source trees, locked dependencies, release LTO and v3 settings. Production sources stay untouched.

The tooling builds both Rust candidates from the same research snapshot at d669270d4873a3ba7db249c6c55794c9358200c3. W5 supplies explicit dispatch to additional M1 and direct controls. [Historical receipts](history.md) also recover the separate W3 and W5 VM CLI summaries from that snapshot. For example, W3's bounded-input zcat stream at 4 workers gave 1.485 GB/s on wd-256 against rapidgzip 0.16.2 -P4 --verify at 0.749, with grouped runs to /dev/null. W5 CP4 reported 0.681 GB/s on another VM series where igzip itself moved from 1.005 to 0.626. Never divide across those runs. The 100 raw CI records for 979f81f are a third host and code path.

## Rehearsal and independent replay

Read [PROTOCOL.md](PROTOCOL.md) for exact contracts, routing and decision rules. A Linux host needs pidfd support, memfd, procfs, sysfs, lscpu, at least four allowed CPUs and several GB of free RAM. Use a clean study directory. From here run

```sh
python3 -m unittest -v test_study.py
python3 budget.py
python3 study.py local target/local-run
python3 report.py target/local-run
```

The budget calculation needs the evidence commit above. Each collection requires a new directory. Keep the entire directory together. Collection writes build log, host, commands, raw data, probes, file checksums and the report. Offline replay needs the frozen checkout, Python and the bundle only. It regenerates cells.csv and report.md in place. Checksums detect drift and accidental changes. They do not authenticate a third party's files. Use the published Git objects to identify the exact inputs and implementation.
