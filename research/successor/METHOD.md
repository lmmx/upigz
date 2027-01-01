# Reproduce the 0.1.5 investigation

All programming and measurement lives on the research branch. No change to the published crate, the queue or its signals. Use Linux x86-64-v3, the pinned Rust toolchain (1.99.1), GCC, Python 3.12 with assertions, GNU tar/gzip, taskset and Valgrind 3.24.0. The VM was an EPYC 9V74 with four CPUs of quota, 16 GiB memory limit, timing affinity 0–3, single-service diagnostics on CPU 2. 10–20 workers oversubscribe this host. The only i9 evidence is prior published and paired data. The research harness is outside the published package.

The inputs are [the 0.1.5 registration's](../../bench/qual_0_1_5/protocol.py) exact gzip and decoded hashes. Get the release metadata and prior model from master through 36319fb, and the corpus object from bench-data at 9a76bfd. With this branch checked out, use an unused absolute S and keep all products there.

```sh
git fetch origin master bench-data
export S=/tmp/successor-run
R=research/successor
bash "$R/prepare.sh"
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
