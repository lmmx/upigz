# Reproducing the VM study

The [host](data/host.txt), [decoder trees](data/scope.json), [build commands](build.sh) and [run order](grid.py) are pinned. This is local research. No step here registers a recipe, signals a machine, requests a review or changes a queue.

## Offline verification

The first two lines below start a new single-branch clone. Skip them if already at the research head. Fetch the extra objects once for the release, earlier experiments, direct decoder and #98. The exact #98 snapshot includes its earlier revision.

```sh
git clone --single-branch --branch research/015-parallel-front https://github.com/lmmx/upigz.git front-check
cd front-check
git fetch origin master research/group-successor research/direct-decode refs/pull/98/head
git fetch origin tag v0.1.5
git fetch origin 10d80c736490589e12625d4c8a3f99ad8dca9638 8010a06f316e0f77e3f6c04eae04d3ae2899ada1
export S="$(mktemp -d)"
export T="$S/receipts" G="$S/group"
git worktree add --detach "$T" 36319fbcd16c8531236ad18d2784dff86f743d81
git worktree add --detach "$G" 04b9c748844755eecd8cfa618b90923755ff3eda
bash research/front/audit.sh
```

The last command needs Git and Python 3.12 with its standard library. No corpus, compiler or network. It verifies archived bytes before re-evaluating the records. [Report checks](report_checks.py) compare the gain intervals, path estimates and storage tables with the recomputed values and check every intermediate commit for out-of-scope files. Negative performance, precision or safety findings are retained. A clean audit indicates agreement with the measurements, without making a safety or speed recommendation.

## Fresh local run

Use a separate disposable checkout of this research head. These collectors intentionally refuse to reuse many of their output paths. Set T and G as above, and S to a new absolute scratch directory. Use Linux x86-64-v3 with CPUs 0–3 available. Pin Rust and Cargo 1.99.1, GCC 14.2, binutils 2.44 and Valgrind 3.24. Install the matching Clippy and rustfmt components for the source checks. Start with RUSTFLAGS and ROUNDS unset. The release manifest uses fat LTO, one codegen unit and line tables. Use GNU tar, gzip and the release's Silesia builder. No special page settings.

```sh
export S="$(mktemp -d)"
source research/front/env.sh
git fetch origin bench-data
git fetch origin 9a76bfdeeed84de68fa05a8dd64de30a084acd74
bash "$R/prepare.sh"
mv "$R/data" "$S/original"
mkdir "$R/data"
cp "$S/original/host.txt" "$R/data/host.txt"
cp "$S/original/"*forecast.json "$R/data/"
python3 "$R/scope.py" > "$R/data/scope.json"
bash "$R/build.sh" 6c0ac33f586925d9012a4802794a25721fc17b98 332f94582a900d7c9b8258124e5525d2db51e9d5 > "$R/data/build.log" 2>&1
taskset -c 0-3 python3 "$R/grid.py" "$R/data/grid" collect
python3 "$R/score.py"
python3 "$R/confirm.py" collect
python3 "$R/chains.py" > "$R/data/chains.json"
```

Do not overwrite the original evidence or mix runs. The host file is the original comparator specification. The eight copied forecast files are fixed inputs for the development readback. The offline audit independently recalculates those forecasts. Record the new host, tool versions and corpus hashes separately. The commands move the archived data out of the disposable checkout. The published SHA256SUMS applies to the archived data only. The narrative and decisions describe the original observations. All source artifacts for the timed arms come from Git archives or the digest-checked crate. Rebuilt ELF digests can vary by host and paths. The current grid records the actual hashes before and after collection.

### Clocks, uncertainty and coverage

The published baseline is extracted from crates.io, with its VCS metadata, original manifest, source, tests, lockfile, compressed inputs and independent decompressions checked. The API caller, process CPU metrics and argv launcher are the existing [qualification sources](../../bench/qual_0_1_4_v2/). The [0.1.5 runner](../../bench/qual_0_1_5/run.py) supplies only command construction, the child environment, byte counts and single-sample clocks. This is a different, deliberately local schedule. D is x86-64-v3. J adds the LLVM 32-byte branch boundary for jcc, fused and jmp to the Rust library, executable and API caller. Both use the same C timing code. The duplicate is the identical release executable. Cursor has hard links in each layout's cursor directory so the original runner sees its expected filenames.

Every exact check compares the entire output with cmp. The API time is one public call, starting after the input is loaded. Its process CPU clock includes the threads. Time through drop, retained memory, memory after drop, faults, load and teardown are stored separately. CLI time and CPU cover the whole command. Peak RSS is from the process launcher. Timed output goes to /dev/null. [All rows](data/grid/samples.jsonl) contain the ordered samples, clock columns, source keys and digests.

Each block averages two natural-log arm/base ratios from a random order and its mirror. The displayed ratio is exp(mean of block logs), with endpoints exp(mean ± Student multiplier × sample SD / sqrt(blocks)). The multipliers use 11 or 23 degrees of freedom. The same reference observations serve both arm comparisons. Their results are correlated. Throughput gain is 100 × (1/ratio − 1). No observations are dropped. Controls describe drift or placement sensitivity. No correction uses their values. These exploratory intervals on a four-CPU quota cannot establish a physical-machine improvement.

### Isolated demand and exposed delays

The private stage builds verify both replays against the reference, verify windows and CRC, then collect per-chunk service on the real 256 KiB input cuts. One untimed verification plus five measured rounds per invocation on CPU 2. Each layout uses the locked [order](SCREEN.md). Worker and caller replay are alternatives. They already include their CRC. Use all ten rounds per arm per layout. The primary service ratio divides the two medians of whole-file sums. Per-cut measurements, including the standalone CRC diagnostic, are in [D](data/cuts-D.jsonl.gz) and [J](data/cuts-J.jsonl.gz). The row schema is the header in [stages.rs](https://github.com/lmmx/upigz/blob/36319fbcd16c8531236ad18d2784dff86f743d81/research/decode_budget/stages.rs).

The [trace](data/trace.jsonl.gz) timestamps a scratch copy of the ordinary scheduler. All successful launches check there were no recoveries. Each ordered retirement gap is partitioned by the state of the oldest outstanding chunk, starting from the previous retirement. Earlier work hidden by a predecessor is free on this clock. [Exposure](data/exposure.txt) uses means over four complete calls per arm and cell. Descheduling, caller competition and work on other chunks can dominate elapsed times on this VM. The sum of overlapping worker intervals is not CPU time.

[model.py](model.py) replays the inherited 153-job event simulation, anchored to published times and the original calibration cases. At 16, cross the three occupancy estimates with productive fractions 0.83, 0.91 and 0.96, replay weights 0.9, 1 and 1.2 and the two head-priority choices. Each case preserves the original token and output caps, worker availability, commits, replay ordering and residual. Only scale P1, worker replay and striped replay. Price the elapsed difference from re-running the scheduler. The binding chain can change. Do not sum isolated savings. Counts at 12 are sensitivity counts with no assigned probabilities. [chains.py](chains.py) checks order sensitivity, per-chunk ratios and the counterfactual P1 hurdle independently.

## Development and additional checks

In the same fresh-run directory above, use the following commands after the independent native timings. In the original investigation the development probes preceded the grid. Their exact source versions and clocks are separate. The procedure below also works with new data, with the caveat that a repeated error test may reveal a new result.

```sh
bash "$R/replay_probes.sh"
python3 "$R/precursors.py" > "$R/data/development.json"
python3 "$R/ablation.py"
python3 "$R/work.py" all
python3 "$R/clock_report.py" "$R/data/clocks.log"
bash "$R/test.sh"
python3 "$R/check_symbols.py" > "$R/data/symbols.txt"
python3 "$R/retention.py" > "$R/data/retention.txt"
python3 "$R/admission.py" collect > "$R/data/admission.txt"
python3 "$R/witness.py" "$R/data/witness" collect > "$R/data/witness.json"
python3 "$R/errors.py" collect > "$R/data/errors.json"
python3 "$R/headers.py" collect > "$R/data/header-results.txt"
python3 "$R/guards.py" collect > "$R/data/guards.json"
python3 "$R/prefix.py" collect > "$R/data/prefix.txt"
python3 "$R/profiles.py" collect
python3 "$R/profiles.py" > "$R/data/profiles.json"
python3 "$R/singles.py"
python3 "$R/traffic.py"
```

* The old 4-worker History driver builds are used for the development decomposition. [replay_probes.sh](replay_probes.sh) restores each source, including the controls discovered along the way. The original length diagnostic may have overlapped the error test, so it was repeated in full. Both observations are kept. Reproduction need not recreate the interference.
* The post-selection ablation uses fresh scratch copies of cursor and the confirm probes, with only one branch or join removed. For the exact executable counter checks, each [Cachegrind run](profiles.py) uses branch simulation, 32 KiB 8-way D1 and 256 KiB 4-way last cache, both 64-byte lines. Each output is checked with cmp. The uploaded Cachegrind text is compressed with local Cargo registry prefixes normalized. One process per cell. The model serializes threads into shared caches. Data misses × 64 are line-fill proxies, excluding writebacks. Neither physical cycle nor DRAM counters are available. Report references and logical overcopy separately.
* [witness.py](witness.py) emits a framed file of per-chunk literal and command lengths, literal bytes, command bytes and full u16 window. Compare to release via cmp before retaining SHA-256 and per-chunk summaries. Independent scalar expansion preserves marker origins. The scratch reference uses far more memory than the decoder and never supplies RSS results. [retention.py](retention.py) runs a synthetic two-body test with the unchanged pool admission function extracted verbatim. The follow-up [admission.py](admission.py) checks complete dynamic blocks, a new start and four positions around the reuse boundary. Its plain blocks are independently checked with zlib at offset zero.
* [check_symbols.py](check_symbols.py) uses the checked harness reference and table helper subset on 512 streams with all DEFLATE levels. Each speculative start stops at a block boundary, resumes if needed, then finalizes the commands. Compare every output symbol and history entry. The separate 50-stream smoke test of the existing harness alone is ancillary.
* For seeded [parity](errors.py), the original miniz_oxide and trailer oracle is retained, with an added 16-worker route. The skipped headers have separate release comparisons. The second header comparison uses a scratch copy of the declared parity test target. It regenerates the inputs once and compares all framed bytes. The extra CLI pass compares the complete prefix on rejection. [guards.py](guards.py) uses the earlier whole-member generator and checked public driver, a writer that forces short writes, interruption and terminal errors, the exact CLI, and Linux RLIMIT_AS. No address-space limit is ever applied to a timing run. The low-limit probe can elicit a child failure in the unmodified release runtime. Core dumps are disabled. Keep the first outcome at every setting.

No collector above uses the workstation, its queue, a readiness marker, a thread-start fix or any other pending decoder source.
