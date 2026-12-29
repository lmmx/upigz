# M3a fresh-output qualification

[Registration](../../docs/journal/2026-12-29-m3a-fresh-qualification.md)
and [local results](../../docs/journal/2026-12-29-m3a-fresh-hillclimb.md).
One fresh-output guard on twelve panels. Both API metrics use
[the original scorer](../physical_m3a/m3a.py). No chunk comparison,
streaming or other fresh-output study.

The [pin](../i9-m3a-fresh.frozen) has status `frozen`. Louis authorized one
physical attempt under the frozen gates on 29 December 2026, as the
registration records. It is dispatched only through the shared workstation
queue, after an independent review of the exact commit and green checks.

## Local checks

Use a clean checkout at the reviewed revision. The Python checks use
synthetic data, including damaged and resealed receipts. The dry recipe
builds the two locked children from scratch, runs the inherited tests and
the two suites below, then exercises only docs 10T and binary 20T. It
uses Linux, rustup with the pinned Rust toolchain, the original corpus
fetchers, Python 3.10+, GNU binutils and coreutils, git, gzip and just.
It writes beneath `target/i9-m3a-fresh` and leaves a timestamped
directory and adjacent bundle. Never submit a dry bundle.

```sh
python3 -I bench/physical_fresh/test_receipt.py
python3 -I bench/physical_fresh/test_wrapper.py
python3 -I bench/physical_fresh/qualification.py check --dry
just bench-i9-m3a-fresh 1
```

To verify a dry bundle at its recorded git head, extract to an empty
directory and replay its original timestamped subdirectory.

```sh
python3 -I bench/physical_fresh/qualification.py replay /path/to/YYYYMMDDTHHMMSSZ --dry
```

- `plan.json` must equal the fresh draft's twelve panels with the new
  question and registration. The dry subset has four batches, 12 exact
  calls, 24 discarded warm calls and 288 timed calls.
- `qualification.py` binds source, machine, build commands, executable
  copies, disassembly, timestamps, outer process status, checksums and
  original reports. The attempt clock starts before preparation. Recording
  failures and archiving take place after measurement.
- `receipt.py` requires the original order, completion and exit checks.
  It adds cross-batch order, exactness, path, timing and identity checks
  around the existing decision. Dry runs tolerate missing clocks and CPU
  quotas and always report their dry identity.
- A failed attempt is retained. Replay checks the entire sealed directory
  against the original report, including the exact source head. It never
  launches the archived decoder. Checksums detect damage. Provenance
  still requires an owner-supplied archive and independently checked digest.

The [separate record branch](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence)
keeps the local checks and independent reviews. A dry check and the
method review there must identify the exact proposed code commit.
