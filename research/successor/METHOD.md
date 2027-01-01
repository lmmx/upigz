# Reproduce the 0.1.5 investigation

This branch holds the code and all measurements. No change to the published crate, the queue or its signals. Use Linux x86-64-v3, the pinned Rust toolchain (1.99.1), GCC, Python 3.12 with assertions, GNU tar/gzip, taskset and Valgrind 3.24.0. The VM was an EPYC 9V74 with four CPUs of quota, 16 GiB memory limit, timing affinity 0–3, single-service diagnostics on CPU 2. 10–20 workers oversubscribe this host. The only i9 evidence is prior published and paired data. The research harness is outside the published package.

The inputs are [the 0.1.5 registration's](../../bench/qual_0_1_5/protocol.py) exact gzip and decoded hashes. Get the release metadata and prior model from master through 36319fb, and the corpus object from bench-data at 9a76bfd. With this branch checked out, use an unused absolute S and keep all products there.

```sh
git fetch origin master bench-data
export S=/tmp/successor-run
R=research/successor
bash "$R/prepare.sh"
bash "$R/replay.sh" checks
bash "$R/replay.sh" screens
bash "$R/replay.sh" probes
bash "$R/replay.sh" cache
bash "$R/emission.sh" "$S/tools"
bash "$R/direct.sh" "$S/tools" > "$S/direct.json"
```

These commands describe the original VM experiment. For an audit use the offline commands below. The screens are diagnostic. Do not run diagnostics during timing. The measured exploration order was root, snapshot and packet, then paired literals and combination, with pre-data checkpoints. See [initial forecast](PLAN.md), [rejection](ROOT.md), [second forecast](PACKET.md), [combined forecast](BROADCAST.md) and [checks](CHECKS.md). Compare first-pass kernels on identical boundaries with head and worker replay as alternatives. The stages use a fresh ephemeral copy. The oracle and poison builds have no public use.

| Label | Program |
|---|---|
| base | unpacked 0.1.5 release |
| root | 0e17032 |
| over | ab86649 up to the end of the overlap copier, release replay loops |
| pack | ab86649 |
| pairs | 1c7f3cb tokens with release replay |
| combo | 1c7f3cb |
| emit | 5f8ba3d, rejected register accumulation |
| review | 7e6f521, same executable sections with private tests and proof corrections |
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
python3 "$R/crosscheck.py"
python3 "$R/account.py" "$T/research/decode_budget/evidence" | cmp - "$R/data/account.json"
python3 "$R/critical.py" "$T/research/decode_budget" | cmp - "$R/data/critical.json"
python3 "$R/sensitivity.py" "$T/research/decode_budget" | cmp - "$R/data/sensitivity.json"
python3 "$R/pressure.py" "$R/data/pressure"
python3 "$R/totals.py"
python3 "$R/compare.py" "$R/data/packet-stages.txt"
python3 "$R/compare.py" "$R/data/confirm-stages.txt"
python3 "$R/compare.py" "$R/data/emit-stages.txt"
python3 "$R/breadth.py" "$T" /tmp "$R/data" 8 905 verify
python3 "$R/flag.py" "$T" /tmp "$R/data" "$R/data/flags.log"
python3 "$R/exposure.py" "$R/data/trace.jsonl.gz" | cmp - "$R/data/exposure.txt"
```

The checks step covers private edge checks and surplus traffic. Render the tables and run the inherited CI checks below. The two scratch crates include appended test modules or counters only for their own invocation. The checks require the same candidate source as the measurements. The root/payload and packet assertions run under the checked profile. The tail line in the test harness carries an elapsed time, so compare the assertions and counts.

```sh
python3 "$R/tables.py" | cmp - "$R/RESULTS.md"
(cd research/resource_model && cargo run --release -- witnesses target/storage_effects.json && cmp evidence/storage_effects.json target/storage_effects.json)
(cd harness && cargo build --release --locked && target/release/upigz_harness spectest 50)
```

The last two commands use the existing CI targets. Run in a disposable copy with CMake, a C compiler and ISA-L development headers. The model lockfile follows the local crate version. Production checks use `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps`.

[crosscheck.py](crosscheck.py) independently forms a geometric mean for each arm of each mirrored pair and recomputes the Student limits from the log ratios. It recovers all 350 point estimates with their limits in the five screens and contract grid at the original table precision. Full-precision quantiles change the archived ratios or limits by at most 0.000058. The only comparison with one sensitive to rounding is the lower RSS limit for Wikidata fresh 1T, 1.00000 vs 1.00000268. Its point estimate of 1.00002 is far inside the memory bound. No timing flag changes. The script also prints the primary recheck with the more precise quantiles. All main tables retain the original scores.

The breadth verifier checks all 40 cells, their order and their scores. The recheck selector uses the 40 summaries and verifies the corpus and executable hashes before sampling. The historical command was `taskset -c 0-3 python3 "$R/flag.py" "$S/tools" "$S" "$S/guard" "$S/flags.log" collect`. Use the archived log for review. The recorded 24-pair follow-up is complete. Do not repeat it to obtain a different verdict.

The initial trace collector assumed 256 KiB input chunks even at 4T and refused its first 4T call before writing any samples. The corrected probe derives the expected row count from each checked build. The 4T route uses 1 MiB, the 10–20T routes 256 KiB. A relaxed timestamp store marks each boundary. The ordered attribution accounts for the horizon from the start of streaming to the retirement of the final chunk. It excludes trailing join and trailer work. A service in progress before its predecessor retires contributes only its remaining duration. Elapsed service sums include context switches, so use the native CPU clocks for CPU cost.

[Executable identities](data/binaries.json) cover the original nine screens and six contract binaries. The full SHA-256 values match the raw headers. Absolute debug paths can change whole-file digests. With the original tool versions and script, a new directory reproduced all fifteen executable text sections byte for byte. The first reconstruction used a longer API driver path which enlarged its embedded strings by eight bytes, moved both API bodies forward 16 bytes and changed relative displacements. The four CLI and nine History code sections already matched. A same-length temporary name reproduced both API code sections once but on the next rebuild three RIP-relative references in the API baseline differed by 42 bytes. The linker can order strings differently. [check.sh](check.sh) now uses rustc's source path remap on the standalone VM driver alone to restore its exact original filename under `/tmp/latest`. The workstation proposal uses its actual checkout path unchanged. No timing was taken to select a path.

The snapshot-only source was exported before rustfmt. The first regeneration was whitespace-equivalent and its text section already matched. The current generator restores those original spans as well and checks that file's SHA-256. No generated benchmark executables or transient binaries are tracked.

[identity.py](identity.py) compares 1c7f3cb and 7e6f521 within each of the five candidate layouts and compares each rebuild to the [original record](data/identity.json). It checks file hashes against the timing headers for the original binaries. It requires equal addresses, lengths and SHA-256 values of `.text`, `.rodata` and `.data.rel.ro`. It also checks all four ELF load segments after clearing only the 8-byte section table file offset at 0x28 and the 20-byte GNU build ID. Section headers follow variable-length debug data. No other loaded code or data are masked. The original and clean rebuild comparisons passed. An earlier uncommitted draft of the proof moved the relevant lines by six. Its History D text and read-only data matched but 42 bytes in `.data.rel.ro` differed in location metadata. That draft received no timing. The final proof preserves the original line positions. This compares specific x86-64 builds and says nothing about other linkers or the workstation's driver pathname.

[account.py](account.py) re-sums each function in [eleven raw Cachegrind profiles](data/cache), checks the process totals and the direct kernels and verifies the dry output transcript against the frozen recipe. The profiles have only the home Cargo path abbreviated to `$CARGO_HOME` and gzip compression. To regenerate a full count summary, use `python3 "$R/counts.py" <(gzip -dc "$R/data/cache/combo.cg.gz") | cmp - "$R/data/combo.json"` in Bash. Simulated instruction and cache counts in new parallel runs can vary with worker assignment. The [derived account](data/account.json) uses only the old ledger's stream-invariant fields. It checks the chunk geometry and marker counts against every round of the shipped decoder's m1 samples, and uses the new surplus counters. The model's original scheduling, zero-fill and capacity figures describe older releases.

For local safety and packaging checks use a clean checkout. The package command writes a local verification product. It does not publish anything.

```sh
cargo test --locked --release
UPIGZ_SEED=197 UPIGZ_CASES=3000 cargo test --locked --profile checked --test parity random_input -- --exact --nocapture
python3 bench/release.py package --out target/release-package-review
sha256sum -c --quiet bench/i9-qual-group.frozen
python3 -I bench/qual_group/test_qual_group.py
just bench-i9-qual-group 1
```

For the minimum Rust build, export `src`, `Cargo.toml`, `Cargo.lock`, `README.md` and `.cargo` from 7e6f521 to a new directory outside the checkout, then run `cargo +1.80.0 build --locked` there. The driver dry run needs only the untimed mode shown above. Preserve the dry marker.

## What determines the modeled finish time

[critical.py](critical.py) runs the previous `price.py` unchanged. It attaches a vector to every service time. Addition appends work to its enabling event, scaling multiplies its component, and a comparison retains the vector of the winning timestamp, including the old tie break. Each worker write costs the original one microsecond. At completion the components sum to the finish time. For both sources the finish time and head count must match the scalar simulation exactly. The script also checks the saved ranges of residuals and savings against [updated.json](data/updated.json). All 90 accepted cases across 10, 16 and 20 workers passed.

For each case the script multiplies first-pass and replay time on the original chain by their respective fractional savings. It compares that fixed-chain calculation with a full run under the new service ratios. A changed enabling event can move the bottleneck. [critical.json](data/critical.json) gives minimum, median and maximum separately for each quantity. Do not sum medians or add the path change to the fully simulated saving. Each chain excludes the unchanged residual by construction. A chain of carried timestamps is distinct from the observed state of the oldest outstanding chunk in the diagnostic trace.

## Portable checks

Use pinned Rust 1.99.1 and QEMU user mode (Debian `1:10.0.13+ds-0+deb13u1` here). Extract a copy outside the repository so the native x86-64-v3 flags in `.cargo/config.toml` do not override target settings. The [test receipts](data/tests/) start at the first test count. Paths and times can vary.

```sh
mkdir "$S/portable-check"
git archive 7e6f5214d44bc61c26e9f1a74f3c7d019be71d46 src tests Cargo.toml Cargo.lock README.md |
  tar xf - -C "$S/portable-check"
(
  cd "$S/portable-check"
  rustup target add i686-unknown-linux-musl powerpc64-unknown-linux-musl aarch64-unknown-linux-musl
  export CARGO_TARGET_I686_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
  export CARGO_TARGET_I686_UNKNOWN_LINUX_MUSL_RUNNER=qemu-i386
  cargo test --offline --target i686-unknown-linux-musl --locked --lib
  cargo test --offline --target i686-unknown-linux-musl --locked --test parity
  export CARGO_TARGET_POWERPC64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
  export CARGO_TARGET_POWERPC64_UNKNOWN_LINUX_MUSL_RUNNER=qemu-ppc64
  export CARGO_TARGET_POWERPC64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static -C link-self-contained=yes"
  cargo test --offline --target powerpc64-unknown-linux-musl --locked --lib
  export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
  export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUNNER=qemu-aarch64
  cargo test --offline --target aarch64-unknown-linux-musl --locked --lib
)
```

The complete-member diagnostic `bash research/successor/members.sh` uses `S` from `prepare.sh` and an unused `$S/paired-members`. It never samples time. See [CHECKS.md](CHECKS.md#complete-members-at-the-join-and-replay-boundaries) for the coverage and file hashes.
