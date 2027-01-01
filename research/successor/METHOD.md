# Reproduce the 0.1.5 investigation

All programming and measurement lives on the research branch. No change to the published crate, the queue or its signals. Use Linux x86-64-v3, the pinned Rust toolchain (1.99.1), GCC, Python 3.12 with assertions, GNU tar/gzip, taskset and Valgrind 3.24.0. The VM was an EPYC 9V74 with four CPUs of quota, 16 GiB memory limit, timing affinity 0–3, single-service diagnostics on CPU 2. 10–20 workers oversubscribe this host. The only i9 evidence is prior published and paired data. The research harness is outside the published package.

The inputs are [the 0.1.5 registration's](../../bench/qual_0_1_5/protocol.py) exact gzip and decoded hashes. Get the release metadata and prior model from master through 36319fb, and the corpus object from bench-data at 9a76bfd. With this branch checked out, use an unused absolute S and keep all products there.

```sh
git fetch origin master bench-data
export S=/tmp/successor-run
R=research/successor
bash "$R/prepare.sh"
python3 "$R/binaries.py" "$S"
bash "$R/replay.sh" checks
bash "$R/replay.sh" screens
bash "$R/replay.sh" probes
bash "$R/replay.sh" cache
bash "$R/emission.sh" "$S/tools"
bash "$R/direct.sh" "$S/tools" > "$S/direct.json"
```

Each new VM run is diagnostic. Do not run diagnostics during timing. The measured exploration order was root, snapshot and packet, then paired literals and combination, with pre-data checkpoints. See [initial forecast](PLAN.md), [rejection](ROOT.md), [second forecast](PACKET.md), [combined forecast](BROADCAST.md) and [checks](CHECKS.md). Compare first-pass kernels on identical boundaries with head and worker replay as alternatives. The stages use a fresh ephemeral copy. The oracle and poison builds have no public use.

| Label | Program |
|---|---|
| base | unpacked 0.1.5 release |
| root | 0e17032 |
| over | ab86649 up to the end of the overlap copier, release replay loops |
| pack | ab86649 |
| pairs | 1c7f3cb tokens with release replay |
| combo | 1c7f3cb |
| emit | 5f8ba3d, rejected register accumulation |
| dup | the very same baseline binary run a second time |

The first screens use the prior History driver and process launcher. `call_ns` covers one API decode. `life_ns`, process CPU in microseconds, peak KiB and minor faults cover the process. Exact checks compare the full output to the verified reference before redirection to /dev/null. Each shuffled arm order is followed by its reversal. Average the two log ratios per pair, then exponentiate the mean and two-sided 95% Student limits. Confirmation uses 16 pairs and a duplicate in both D and J, the latter aligned at 32-byte branch boundaries. Duplicate intervals are noise diagnostics. They do not confer a physical validity verdict.

Breadth uses the 0.1.5 qualification launcher, instrumentation and binary build on the new source pair. Each of 40 cells is checked first on both executables. The raw vectors follow the return order of `sample` in [the qualification runner](../../bench/qual_0_1_5/run.py). Wall and CPU are nanoseconds over the same API call or CLI process. Peak KiB covers the process. Use eight mirrored pairs per cell. No trimming, replacement or use of these timings as a registered i9 gate. The sole [primary recheck](https://github.com/lmmx/upigz/pull/2#issuecomment-8268496115) uses the original executable hashes, 24 mirrored triples with a duplicate, and retains the earlier rows. No secondary timing repeats.

Recompute archived measurements without running a decoder, from this branch and the research tools at 36319fb (T). The forecast checker requires the earlier stage and physical receipt files in T. Recomputing the model also verifies every earlier saved subset. The last three columns per arm from the breadth checker are geometric wall ms, CPU ms and process peak MiB.

```sh
R=research/successor
T=/tmp/successor-tools
mkdir "$T"
git archive 36319fbcd16c8531236ad18d2784dff86f743d81 | tar xf - -C "$T"
python3 "$R/readback.py" "$T/research/decode_budget"
python3 "$R/verify.py" "$T"
python3 "$R/totals.py"
python3 "$R/compare.py" "$R/data/packet-stages.txt"
python3 "$R/compare.py" "$R/data/confirm-stages.txt"
python3 "$R/compare.py" "$R/data/emit-stages.txt"
python3 "$R/breadth.py" "$T" /tmp "$R/data" 8 905 verify
python3 "$R/flag.py" "$T" /tmp "$R/data" "$R/data/flags.log"
python3 "$R/exposure.py" "$R/data/trace.jsonl.gz"
```

The checks step covers private edge checks and surplus traffic. Render the tables and run the inherited CI checks below. The two scratch crates include appended test modules or counters only for their own invocation. The checks require the same candidate source as the measurements. The root/payload and packet assertions run under the checked profile. The tail line in the test harness carries an elapsed time, so compare the assertions and counts.

```sh
python3 "$R/tables.py" | cmp - "$R/RESULTS.md"
(cd research/resource_model && cargo run --release -- witnesses target/storage_effects.json && cmp evidence/storage_effects.json target/storage_effects.json)
(cd harness && cargo build --release --locked && target/release/upigz_harness spectest 50)
```

The last two commands use the existing CI targets. Run in a disposable copy with CMake, a C compiler and ISA-L development headers. The model lockfile follows the local crate version. Production checks use `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`.

The recheck selector reads the complete original 40-cell screen, with both the hashes and the ordered grid enforced before sampling. The historical command was `taskset -c 0-3 python3 "$R/flag.py" "$S/tools" "$S" "$S/guard" "$S/flags.log" collect`. Use the archived log for review. The recorded 24-pair follow-up is complete. Do not repeat it to obtain a different verdict.

The initial trace collector assumed 256 KiB input chunks even at 4T and refused its first 4T call before writing any samples. The corrected probe derives the expected row count from each checked build. The 4T route uses 1 MiB, the 10–20T routes 256 KiB. A relaxed timestamp store marks each boundary. The ordered attribution accounts for the horizon from the start of streaming to the retirement of the final chunk. It excludes trailing join and trailer work. A service in progress before its predecessor retires contributes only its remaining duration. Elapsed service sums include context switches, so use the native CPU clocks for CPU cost.

[Executable identities](data/binaries.json) cover the original nine screens and six contract binaries. The full SHA-256 values match the raw headers. Absolute debug paths can change whole-file digests. With the original tool versions and script, a new directory reproduced all fifteen executable text sections byte for byte. The first reconstruction used a longer API driver path which enlarged its embedded strings by eight bytes, moved both API bodies forward 16 bytes and changed relative displacements. The four CLI and nine History code sections already matched. The original driver root was `/tmp/latest`. The VM reconstruction uses a temporary eleven-byte prefix for that input so the original layout is reproducible. The workstation proposal uses its actual checkout path unchanged. No timing was taken to select a path.

The snapshot-only source was exported before rustfmt. The first regeneration was whitespace-equivalent and its text section already matched. The current generator restores those original spans as well and checks that file's SHA-256. No bench programs or transient binaries are tracked.
