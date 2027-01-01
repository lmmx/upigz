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
