# Parallel decoder experiments, January 2027

**[Current handoff](HANDOFF.md)** • [Source and results index](RESULTS.md) • [Review notes](REVIEW.md) • [Actual guest rates](C8-rates.md) • [Same rounds, all five comparisons](C8-intervals.svg)

**Review [R1 first](REVIEW.md) after the [ordinary Cargo comparison](CONTROLS.md#ordinary-consumer-on-c8-and-r1).** [C8](C8.md#independent-target-repeat) has the strongest retained streaming result in the specialized builds. The [safety record](CONTROLS.md#completed-safety-matrices) keeps both on hold. The dated handoff and raw outputs stay on this research branch. The cycle entries below preserve the successive forecasts, even where later evidence changed the decision. The [same-binary readback](CONSISTENCY.md) separates replicated changes from individual screens.

See [programme and C1 freeze](PLAN.md) for the release qualification, evidence, resource prices, constraints and decision rules. This branch records experiments. No admission, performance-policy pass or change to the i9 queue is implied.

## Cycle 1 result

[Frozen at cb33a69](PLAN.md). C1 is `9490d5dc2a899642f71b67ceea654e5a84e60893`, src `58b5eeee7977aeaf8879153d8fe43a1d32b18665`. Shared direct builder, dual destinations, paired literals and leading literals with matches, piggybacked next lookup and checked single-code tail. Only two visibility changes in direct.rs. No change to replay, thread creation or the finder.

**Reject C1 as a standalone change.** [Every cell and interval](data/c1.md), [raw checks, hashes and timings](data/c1-grid.jsonl.gz). 120 byte comparisons passed. 960 cold processes after checks, seed 1601. Four mirrored observations per cell are an exploratory screen. No elapsed interval below parity. Two above, Silesia J fresh 20T 1.087 [1.027, 1.150] and CLI 1T 1.027 [1.003, 1.052]. The latter uses unchanged direct logic and warrants a control if advancing a candidate. Peak ratios 0.992–1.009. No multiplicity correction. Uneven VM load, including unchanged 1T, makes a single point a weak signal.

| Wikidata, D / J | Predicted vs #100 | Measured elapsed | Measured CPU |
|---|---:|---:|---:|
| stream 4T | 0.90 | 0.958 / 0.928 | 0.957 / 0.941 |
| stream 16T | 0.90 | 1.030 / 1.050 | 1.034 / 1.029 |
| fresh 20T | 0.92 | 0.985 / 0.961 | 0.964 / 0.948 |

Across 4/10/16/20, equal-weight geometric means within each file, layout and contract are descriptive. WD stream 1.025 / 1.005, fresh 0.968 / 0.997, CLI 0.956 / 0.993. Silesia stream 1.018 / 1.040, fresh 1.040 / 1.035, CLI 1.036 / 0.992. Its smaller packing yield made it especially sensitive to extra work. Release remains the leader.

[Serial diagnostics](data/) include exact per-piece output, history and CRC. First pass 198.63 → 217.49 ms WD, 266.01 → 292.96 ms Silesia, median summed times. Unchanged worker replay also rose 60.56 → 62.56 and 80.93 → 87.08. These runs were sequential. Do not infer the difference is all due to P1. The forecast overvalued fewer table lookups. The D binary still repeatedly loads the literal index via the stack, handles Vec length and capacity in the loop, checks ring and vector destinations, and saves the live decoder state during command emission. See `objdump -Cd --no-show-raw-insn` on the archived build, TokenDecoder::body offsets +0x26c, +0x359 and +0x6bc through +0x807. A shorter dependency chain has to pay for the new stores and checks.

## Reproduction

Use a separate absolute scratch directory. Linux x86-64, rustc 1.99.1, cargo fetch --locked first. Pin to four allowed CPUs on this guest. Rebuild in a new directory per named arm. The original baseline used a detached #100 worktree. Its src, manifests, compiler settings and caller match the export below. Temporary paths may affect binary hashes. No checked-in library instrumentation. The raw header pins machine, affinity, quota, all binary and input SHA-256s. Script names are local to this directory.

```sh
P=research/compound_tokens
S=$(mktemp -d)
mkdir -p "$S"/{bin,results,corpus,silesia}
git show 9a76bfdeeed84de68fa05a8dd64de30a084acd74:wd-256.json.gz > "$S/corpus/wd-256.gz"
bash bench/qual_0_1_4_v2/silesia.sh https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip "$S/silesia" "$S/corpus/silesia.gz"
for f in wd-256 silesia; do gzip -cd "$S/corpus/$f.gz" > "$S/corpus/$f.raw"; done
bash "$P/build.sh" "$S" base 8e0b991e24758fcd5c908270e6d4a004c84fb09d
bash "$P/build.sh" "$S" c1 9490d5dc2a899642f71b67ceea654e5a84e60893
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/results/c1-grid.jsonl" base c1 --seed 1601 --pairs 4
python3 "$P/score.py" "$P/data/c1-grid.jsonl.gz" --grid all | diff -u "$P/data/c1.md" -
python3 "$P/summary.py" "$P/data/c1-grid.jsonl.gz"
python3 "$P/check.py" "$S" base c1
```

For other cycles substitute the exact revision, names, seed, grid and pairs recorded in the raw header. `dup` invokes the identical baseline executable. Score with `--ref NAME` for an incremental comparison. The same shuffled observations support both contrasts. API process time includes opening the input. API wall_ns starts after loading it. CLI charges launch to exit. Guard checks run separately. Ratios below 1 favor the numerator. A one-worker path with unchanged logic can still vary due to layout and host load. Use raw measurements for inference at each thread count.

```sh
rustc --edition=2021 -O -C target-cpu=x86-64-v3 research/direct_decode/direct_census.rs -o "$S/bin/census"
for f in wd-256 silesia; do "$S/bin/census" "$S/corpus/$f.gz"; done
mkdir "$S/full-base"
git archive 8e0b991 | tar -xC "$S/full-base"
taskset -c 2 python3 "$P/table_cost.py" "$S/full-base" "$S/table-cost" "$S/corpus"
for a in base c1; do
  bash research/decode_budget/stages.sh "$S/artifacts/$a" "$S/stage-$a" "$S/bin/stage-$a"
  for f in wd-256 silesia; do
    taskset -c 2 "$S/bin/stage-$a" "$S/corpus/$f.gz" "$S/corpus/$f.raw" 6 > "$S/results/$a-$f.csv" 2> "$S/results/$a-$f.log"
  done
done
```

C1 passed 38 library tests. [Checked transcript](data/c1-check.jsonl) matched the release byte for byte across all 26,712 rejected calls. The independent oracle retained 1,043 valid and 1,908 refused cases of 3,000 generated, seed 8129, skipping headers outside its scope. Both calls at 1/2/3/4/10/16/20. The warm / malformed / recover test from 7f82fe84 kept exactly the live lengths on all 32 trials. Both versions retained the 8,544,256-byte tape at delta 0 and +1 only. Ineligible on speed, so no independent adoption or workstation request.

## Next cycles

* [Cycle 2](C2.md) measured a bounded batch on C1 in the same calls as the release and C1, then repeated with a duplicate release. Provisional parent for further tests, no i9 admission.
* [Cycle 3](C3.md) tests one independent replay change alone and in composition with C2.
* C3 retained after the five-arm confirmation, with the fresh result still uncertain. [Cycle 4](C4.md) tests the residual short-distance cost without changing match primitives.

## Latest physical reference

After the qualification, the [release scaling readback at dac1d7c](https://github.com/lmmx/upigz/blob/dac1d7c5fc7789d246a2eb28591a9e323e908bdb/docs/journal/2027-01-01-i9-release-0.1.6/result.md) became available. [Budget](data/release.json) from evidence 5d2ff94, with the bundle and manifest hashes checked and the registered scoring function replayed on 8,208 rows. All three control gates pass. This is the published release only.

* WD stream 16T 10.636 GB/s, 25.233 ms. Need 2.868 ms less for 12. At 20T it is essentially level, 10.639.
* WD fresh 20T 9.290 GB/s, 28.890 ms. Need 4.492 ms less for 11.
* CLI has a different maximum at 16T, 6.433 GB/s. A core decoder change still has to clear input and startup overhead.

With the evidence ref fetched, run `python3 "$P/curve.py" | diff -u "$P/data/release.json" -`. No candidate VM ratio is applied to these physical times. The i9 model recipe at 81cdae5 is a registration, with no new fitted result yet.

[Cycle 4](C4.md) lost its incremental comparison. Keep the exact negative in history and the C3 source on the branch. [Cycle 5](C5.md) returns to the first pass, using the new price of carrying multiple positions through a match.

## Afternoon readback and additional controls

Read [the afternoon ledger at c4a532d](https://github.com/lmmx/upigz/blob/c4a532da40ec6ee771b84fe50b4302c1ec8d0623/docs/journal/2027-01-01-performance-research/afternoon-readback-and-successors.md) and the follow-up review 82da8d5. The combined branch b2ca02d changes the low-worker and CLI paths. Neither it, the separate default worker proposal nor 0.1.7 is a source or comparator in this programme. The VM model here is the newer scored #100 readback. An actual physical price set still takes priority when available.

A finalist must separately check the short-member repair. Use the two 65,280-byte member compositions of the #100 qualification, checked against its gzip digests as well as decoded bytes. Run both layouts and all three contracts at one worker. Use 12 mirrored pairs with a baseline duplicate on the main and member files, seeds 31601 and 31602. Flag a 3% duplicate movement and investigate any slower interval. A timing failure is reported even if the non-inlined direct functions match. These are additional controls beyond the parallel comparison.

```sh
python3 "$P/members.py" "$S"
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/results/$A-one.jsonl" base "$A" dup --grid one --seed 31601 --pairs 12
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/results/$A-members.jsonl" base "$A" dup --grid members --seed 31602 --pairs 12
```

[Cycle 5](C5.md) missed the compiler and call forecasts. [Cycle 6](C6.md) prices the choice of when to test a match length from actual C3 sequences in both files. Its question is mainly Silesia, with WD as a guard.

For [C6](C6.md) retain both exact implementations, including an unexpected compiler call on 55c5a6c. The second implementation at 170106f is under a separate matched repeat with an additional fresh guard. C3 at b4faa65 is the last confirmed parent.

The [repeat](C6.md#repeat-outcome) rejected both C6 increments. [Cycle 7](C7.md) tests work-dependent wake-ups in fresh. Same C3 source restored before the new experiment.

[Six runs of C3 through C6](C3.md#consistency-through-cycle-6) contain an adverse one-worker signal in addition to the repeatable parallel gains. [Cycle 7](C7.md) cut most no-job wakes on the guest but has mixed timing results. Retain both C7 source heads pending a duplicate factorial and additional direct controls. Run `python3 "$P/audit.py"` to check the included raw grids, build pins and tabulated contrasts.

**New hold.** The [C8 allocation probe](C8.md) invalidates C3 and C7 as leads until the reservation change is dealt with. [R1](C3.md) keeps #100's entire first pass. C8 tests a smaller staging change on that fallback. A [new two-caller fresh test](C7.md#memory-recovery-and-the-adverse-control) has intermittent clean refusals on #100 as well as the variants. Preserve the failed check.

The [C7 duplicate factorial](C7.md#second-factorial-verdict) rejects the wake change. The [public C3 witness](C8.md#an-observable-failure-in-the-former-lead) now shows ten clean allocation failures on C3 alone when declining just its extra growth. C8 (`1f1d916`) and replay-only R1 (`75d97a6`) pass. S1 (`8bfbe67`) is the independent staging arm. The new comparison keeps C3 as a measured control. C8 is under test. At the 15:17 ref refresh, c8c2f15 clarified price applicability, 0497cdd handed off separate CLI research and 5085fa5 corrected the separate 0.1.7 registration. No use of a quarantined run or of that release's source.

[C8's grid and follow-ups](C8.md#factorial-screen) include the initial 840 MiB refusal as well as 108 strict growth reruns and a matched 384-call repeat. The repeat's only refusal was on #100. [Cycle 9](C9.md) uses the new dispatch measurements to price available work on the fresh API. No merge or lab admission of this research.

The [six-source C8 repeat](C8.md#six-arm-repeat) supports a cumulative WD streaming gain. See the [exact review surfaces](REVIEW.md) for independent replay R1, staging S1 and their combination C8. The [one-worker check of the earlier C3 and C7](C7.md#default-one-worker-route-regular-files) reports an adverse CLI result. The C9 job choice passes the mechanistic counts but increases replay delays. The [third-symbol census](C10.md) measures opportunities for an independent pass-one experiment.

For an independent check of the pressure series run `python3 "$P/pressure_audit.py"`. It ties each set of comparisons to the grid's source identities. An intact archive reports the original strict failures explicitly, even when the subsequent repetitions were successful.

[Cycle 9](C9.md#six-source-screen) declines priority changes on all three parents. [C10](C10.md#exact-heads-and-checks) tests a width lookup for only the third position. The counterexamples now cover both the public refusal and invalid distances after joined lengths near the rewind. The release, C8 and C10 have identical hot-turn transcripts on both files. This branch is still pinned to the published 0.1.6, even after the separate 0.1.7 qualification readback.

[C10 / C8](C10.md#full-call-evidence-on-the-parallel-routes) loses on both WD 16T layouts. [C8 replication table](C8-repeats.md) preserves each matched comparison separately. [Cycle 11](C11.md) prices the small fraction of turns near a limit.

[Hourly reassessment after C8](REASSESS.md) records what the boundary correction bought and why the measured worker prefix or shorter distance checks alone cannot support another large increment.

The [eight-source comparison](C11.md#eight-source-result) rejects the interior grouping despite strict agreement at the reserve boundaries. [The source and results index](RESULTS.md) pins each freeze to its measured revision and both primary calls. Regenerate it with `python3 "$P/scorecard.py"`.

[The new #100 hardware measurements](C12.md#new-physical-evidence-on-the-exact-release) rule out the cursor and price a separate decision inside symbolic decoding. [Cycle 12](C12.md) uses the original turn boundaries, replacing two literal decisions with table lookups.

[C12 lost](C12.md#six-source-result). The [24-pair C8 repeat](C8.md#independent-target-repeat) supports a real replay increment on staging at WD 16T stream. [C13](C13.md) uses a [measured subset](PREFIX.md#selection-result) of length and distance decisions.

[Cycle 13](C13.md#six-source-result) rejected a selective length and distance lookup despite 12.51 million Silesia hits. The [compiled paths](C13.md#compiled-paths-before-measurement) show the extra cost on skipped blocks. At this point the raw comparison and source audit covers 20 experiments on 24 exact sources including #100, 870 cells, 3,986 byte comparisons and 40,704 timed calls. The [separate controls](CONTROLS.md) include the ordinary-consumer listings for C8 and R1.

## Completed archive

[Final handoff](HANDOFF.md) • [All control details](CONTROL-DETAIL.md) • [Resource differences on the target calls](REVIEW.md#memory-during-the-complete-api-call) • [Stopping decision](REASSESS.md#decision-at-approximately-1820-utc).

The remaining five control recordings bring the total to **25** on 23 experimental sources plus the release. The 13 full screens include Wikidata WD-256 and Silesia, both specialized layouts, 1/4/10/16/20 workers, streaming, fresh output and CLI. The confirmations and controls have their own declared scope. In all, 946 cells, 4,214 untimed byte comparisons and 46,720 timed processes. The 588 stage decodes are separate. The ordinary consumer controls measure both APIs on both files and all five worker counts. No timing from a failed source is removed.

## Rebuilding a complete comparison

For a source audit use a full checkout of this branch with the `v0.1.6` tag, the published crate archive and Python 3.11 or newer. Fetch the full `master` and `evidence` histories for the external release and price checks. The Wikidata input commit is on `bench-data`. [The receipt](data/published.json) covers the original Cargo manifest and lock, source, tests and packaged documents. Cargo also supplies its own rewritten publish manifest. The audit checks its package name and version. The qualified combined source, published package and tag all resolve to the same source. The timing scripts use the release checkout manifest.

```sh
P=research/compound_tokens
bash "$P/verify_archive.sh" /path/to/upigz-0.1.6.crate
```

The [offline verifier](verify_archive.sh) checks commit and file identities, the published archive, release evidence and prices, all recorded trials, retention and pressure results, instruction comparisons, paired tables, the diagram and the syntax of the complete rebuild script. It needs no crate cache or corpus to check the records. Without the archive argument it checks only the guest records and sources. The failed capacity and pressure criteria are part of the expected record. An altered failure would also fail verification.

To regenerate build commands for any named comparison, prepare a **new** scratch directory with the two original inputs and raw outputs as shown above. Stop the setup before the first build command. The generated recipe creates the source exports and expects no preexisting artifacts directory. Run from the root using the pinned toolchain with dependencies cached. The [recipe helper](recipe.py) validates the original data and emits a shell script without running it. Include only the experiments of interest. Each source builds once, by immutable commit. Select four available CPUs on an isolated research machine. These commands exercise the local VM protocol only.

```sh
export S P
python3 "$P/recipe.py" c8-grid c8-confirm c8-targets > "$S/commands.sh"
bash -n "$S/commands.sh"
# Read the script, then run the selected comparisons.
CPUS=0-3 bash "$S/commands.sh"
```

New raw records, seed, call order, clocks, fault and memory observations, hashes, ratio tables and interactions stay under `$S/results`. Compare new and archived hashes to distinguish a rebuild from an exact replay. Use the individual cycle pages to regenerate the separate diagnostic, error and pressure probes. A clean audit checks the integrity of the archive. It cannot turn a documented failed criterion into a pass.
