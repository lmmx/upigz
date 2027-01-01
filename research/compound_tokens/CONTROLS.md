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
