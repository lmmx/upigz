# Direct decoder and ordinary consumer checks

[Original control design](README.md#afternoon-readback-and-additional-controls) • [C7 consumer rule](C7.md) • [C8 control rule](C8.md) • [Source pins](RESULTS.md).

C8 and R1 face the same control series as the earlier C7 and C3. Compare within each recording only. The original label and the duplicate use the identical #100 executable. Center divides each observation by the geometric mean of those two measurements in the same mirrored round. A movement above 3% in the duplicate is flagged even when its interval includes parity. Inspect adverse intervals against both controls and the matching CPU measurement. There is no multiplicity adjustment. No comparison here can clear the earlier C3 allocation failure.

* Single worker, ordinary files and the release's 65,280-byte members. Both corpora, D / J, both public APIs and the whole CLI. Twelve mirrored pairs for each cell, seeds 31601 / 31602. The [original C7 ordinary-file run](C7.md#default-one-worker-route-regular-files) remains part of the series.
* Ordinary Cargo release consumer, G. Same loaded-input API caller as D / J. No target CPU flags or project release overrides for the dependency or consumer. The separately linked C measurement code keeps its qualification flags. Both inputs, both APIs, 1, 4, 10, 16, 20 workers and an identical control. Eight mirrored pairs with seed 31603. No ordinary CLI in this comparison because this is an external library consumer.

## Direct code

The repaired direct source is byte-identical on #100, R1 and C8. The [R1](data/r1-direct.txt) and [C8](data/c8-direct.txt) D and J executables have 38 matching normalized non-inlined listings each across the two APIs' shared caller and CLI. On the ordinary [G consumer](data/direct-g.json) the same 18 listings as the G release match for both sources. Normalization preserves internal control-flow offsets and removes absolute locations. These checks do not establish full binary identity, placement or equal performance.

The earlier C3 and C7 sources expose a constant and a table builder inside the crate. They differ from G's release in three normalized functions, and agree with each other. In instructions, tables_opt is 1,978 → 1,980, build_direct_lit 1,305 → 1,350, and its slow path 385 → 437. The direct warm and fast bodies still agree. Retain the earlier evidence separately from C8 and R1.

## Reproduce

Use the [prepared scratch inputs](README.md#reproduction), then generate the full commands from the archived runs. Alternatively, after building the five D and J sources, use the individual screen commands from [C7](C7.md) and [C8](C8.md). The generic build script expects a new consumer directory per source.

```sh
python3 "$P/recipe.py" c8-one c8-members c8-ordinary c7-one c7-members c7-ordinary > "$S/controls.sh"
bash -n "$S/controls.sh"
S="$S" bash "$S/controls.sh"
python3 "$P/consumer_direct.py" "$S" | diff -u "$P/data/direct-g.json" -
python3 "$P/frames.py" "$S" base r1 c8 c3 c7 --layouts g | diff -u "$P/data/frames-g.json" -
```

If the executable hashes differ on a rebuild, inspect the instruction and stack comparisons separately. A matching normalized listing is a weaker check than a byte-identical executable.

## Coverage across the negative sources

The paired timings include 23 experiment sources in addition to the release. The [boundary audit](boundary_audit.py) checks the source pins, executable hashes and 38 normalized direct listings in D and J against #100 on **every** one of those sources. All agree. The separate G findings above concern different builds. To regenerate the listings from a prepared copy of every measured source and binary, run the following from the repository root.

```sh
for a in c1 c2 c3 r1 c4 c5 c6 c6r c7 f1 s1 c8 c9 r9 f2 s10 c10 s11 c11 s12 c12 s13 c13; do
  python3 "$P/direct_shape.py" "$S" "$a" | diff -u "$P/data/$a-direct.txt" -
done
python3 "$P/boundary_audit.py"
```

Before closing, fill the earlier gaps on S1, C1, C4, C5, C6 and C6R. Use #100 and those six in the same D and J memory and writer runs. Use exactly the original limits, multi-member cases, growth decisions, write offsets and full output checks. Require the original error transcript and retention decisions on each. Preserve C1's already checked transcript, which was collected with the release. Use the existing 3,000-case generator, seed 8129. No timing decisions in this series. A successful check cannot override an existing refusal or a missed timing rule.

```sh
# Requires the exact sources and linked libraries from build.sh for each listed arm.
# Generate the original release error transcript if this is a new scratch directory.
if [ ! -f "$S/results/base-errors.tsv" ]; then
  python3 "$P/check.py" "$S" base > "$S/results/base-check.jsonl"
fi
bash "$P/completion.sh" "$S"
python3 "$P/verify_guards.py" s1 c1 c4 c5 c6 c6r
python3 "$P/pressure_audit.py"
```

The last two commands verify the checked-in records. New runs go to the scratch directory. The two high-pressure concurrent fresh experiments are additional controls on the later leads. The ordinary matrix includes shared callers, deterministic refusals and concatenation. The direct checks above cover the short-member repair.

### Public allocation refusal across all measured sources

[Original witness](C8.md#an-observable-failure-in-the-former-lead) • [early variants](data/early-inject-mixed.txt) • [remaining variants](data/later-inject-mixed.txt) • [verification](boundary_audit.py).

Test the already identified growth site on all sources, including those first screened before C3 exposed it. Reuse the original records for #100, C3, C8, C10, C11, C12 and C13. Check the remaining 17 at the same source pins. Reproduce with a checked export, no change to the measured libraries. The public decoder uses explicit 32 KiB compressed pieces in this test to exercise the parallel path even at one worker.

| Source group | Calls per source allowing growth | Calls per source declining only the specified growth |
|---|---|---|
| C1, C2, C3, C4, C5, C6, C6R, C7 | 10 exact results, 10 extra requests | 10 clean OutOfMemory errors |
| #100, R1, F1, S1, C8, F2, R9, C9, S10, C10, S11, C11, S12, C12, S13, C13 | 10 exact results, no extra requests | 10 exact results |

The distinction follows from how the first pass groups symbols near the history rewind. F1 in isolation avoids the defect. Changing only the dispatch or replay in a variant with that grouping still exposes it. The 80 additional refusals across eight distinct sources exclude the entire early group even though those same sources passed the standard damaged-input replay. The caller checks every successful byte against independent decompression. A success here says nothing about all possible allocator limits.

```sh
python3 "$P/stripe_api.py" "$S" c1 c2 c4 c5 c6 c6r c7 f1 --mixed | diff -u "$P/data/early-inject-mixed.txt" -
python3 "$P/stripe_api.py" "$S" r1 s1 f2 r9 c9 s10 s11 s12 s13 --mixed | diff -u "$P/data/later-inject-mixed.txt" -
```

The first combined shell invocation for these 17 returned a nonzero status after both output files were complete. Neither build log showed a failed check. Separate child exit codes on a fresh run were both zero. Both repeats exactly matched the first output files. The archive audit checks every line, including the ten extra requests and errors on each affected arm. This repeat was for correctness only.

### Completed safety matrices

[Seven-arm recovery and pressure run](data/s1-guards.jsonl.gz) • [growth](data/s1-growth.jsonl) • [checked errors](data/s1-check.jsonl) • [C2 growth](data/c2-growth.jsonl) • [shared full rejection transcript](data/base-errors.tsv.gz).

All 23 experiment sources have a D and J writer, ordinary and constrained memory, capacity and damaged-input comparison against the published combined tree. The additional six-source comparison including S1 and the five early trials recorded 840 writer recoveries, 1,008 successful pressure cases, 126 clean refusals and 252 exact growth calls including #100. The two-source C2 growth check adds the last 72 calls. In each completed matrix every status, length, error text and growth capacity matched its own release control. No panic or failed-start abort.

| Measure | Across the completed matrices |
|---|---:|
| Matched error strings per source | 26,712 |
| Matched failed-parse retention decisions per source | 32 |
| Experimental sources plus release controls in pressure checks | 23 + 10 |
| Writer failures and recoveries | 3,960 |
| Successful bounded processes with byte comparison | 4,224 |
| Successful shared processes with length checks on all callers | 528 |
| Clean matched refusals with zero output | 594 |
| Successful growth cases with byte and capacity comparison | 1,188 |

The original seed 8129 generated 3,000 cases. The independent oracle retained 1,043 valid and 1,908 damaged inputs, skipping 49 outside its scope. Each damaged input was checked by both APIs at 1/2/3/4/10/16/20 workers. All 24 actual transcripts have SHA-256 `422667c1d5482a15d71e817441931275545d32fa455cc37f47e3dca93a79c1c0`. One copy is stored. The [verifier](verify_guards.py) checks its hash, order, worker count and error histogram against the records. Growth and writer coverage includes both corpora, the short and interrupted writer checks and the original clipping and recovery checks. The shared processes repeatedly decode to sinks and verify lengths. The process counts above include ten control appearances and exclude the separate adverse stress series.

**Do not infer universal pressure parity.** [C8 failed its first 840 MiB growth check](C8.md#growth-check-stopped-on-c8). The 108-call successful strict rerun enters the table. The failed run and the further 384 calls remain in the audit separately. [Simultaneous fresh outputs at 1,152 MiB](C8.md#growth-check-stopped-on-c8) sometimes exhausted the limit even on the unchanged release. The strict two-success condition failed across all seven series. The audit flags the first failed C8 sample and the strict two-caller failures explicitly.

```sh
python3 "$P/growth.py" "$S" base c2 > "$S/results/c2-growth.jsonl"
python3 "$P/verify_guards.py" c2
gzip -cd "$P/data/base-errors.tsv.gz" | cmp - "$S/results/base-errors.tsv"
python3 "$P/pressure_audit.py"
```
