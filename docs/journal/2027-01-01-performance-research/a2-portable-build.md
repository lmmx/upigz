# A2 — Portable release performance

**1 January 2027 · Inquiry, no measured gap yet.**

The [performance model's missing-coverage list](https://lmmx.github.io/upigz/benchmarks/performance-model/) explicitly notes that the i9 measurements use x86-64-v3 builds, whereas a plain cargo install and published wheels can target a generic architecture. The native result establishes neither the generic speed nor the size of the difference.

Compare exact artifacts under matching layout, build profile, compiler, inputs and worker counts. Attribute a real gap to instructions, vectorisation, dispatch, memory operations, or toolchain/packaging choices before attempting a change. Recover material performance safely through portable code or capability-based dispatch without increasing the minimum supported target, assuming AVX2, introducing unsafe or altering the direct-decoder candidate being qualified. Test defaults, features and exact output/errors; distinguish runtime measurements from cross-compilation. Seek at least 10% improvement on a meaningful affected public-build path, conditional on evidence that such a gap exists. If generic performance is already comparable, record that rather than inventing an improvement.

## Evidence and stopping rule

Start from the exact published release, pin the source and build configuration, and keep each inquiry on its own branch. Record counted work separately from timing measurements, forecasts and unknowns. Freeze predictions before implementation or held-out timing. Use matched default/JCC32 layouts, exact output/error parity, writer recovery, constrained-memory and portability controls as applicable. Preserve negative results and frozen verdicts. Reassess at approximately 60 minutes; stop by 90 minutes if no substantial falsifiable mechanism remains. A measurement-infrastructure project can finish with a tested checkpoint and precise physical handoff, without waiting for the workstation.

A VM screen is not a physical gain, an accurate RAM prediction does not validate a wall-time model, and neither implies a release. Independent review, registration and normal qualification are required. Coordinate with the shared workstation and do not interrupt active runs or delay already qualified releases. Routine work needs no repeated owner sign-off; correctness and evidence integrity are non-waivable. Judge performance trade-offs proportionately, preserving the original verdict.

## Original investigation brief

Start from published upigz 0.1.5. The public performance model explicitly lacks measured coverage of the generic build shipped in ordinary cargo installations and wheels; the i9 results are x86-64-v3 native-target builds. Find the actual performance gap before choosing changes.

Compare exact released generic and native artifacts under matching compiler, layout, corpus and worker conditions. Attribute any difference to specific instructions, vectorisation, dispatch, memory operations or compiler choices. Identify a safe and portable way to recover material performance where the generic target is disadvantaged, without requiring AVX2 or changing minimum platform support, introducing unsafe, or modifying the direct-decoder candidate being qualified. Distinguish library-level effects from packaging flags. Screen representative architectures where available; never report cross-compilation as runtime performance. Test byte/error parity, defaults, feature combinations and RSS; freeze predicted gains before changes.

Seek substantial real-user benefit, preferably ≥10% on an affected public-build path. If no material gap or safe improvement exists, record that. Reassess at 60 minutes; stop by 90 when diminishing returns dominate. Push exact code, reproducible before/after evidence and independent-review handoff or STOP. Do not delay current releases or use unreviewed i9 time.

## Readback, 1 January 2027: take for 0.1.7

- **Head:** `perf/generic-015` at `cddba8a6` (source `c5cd82de`), from 0.1.5. `src/decode/replay.rs` only.
- **The gap:** a crate's profile doesn't apply when it is a dependency. In an ordinary consumer's build the compiler loses the fixed width of the match copies and calls `memmove` for each. The command and the wheels never had the fault.
- **Frozen first** (`85244425`): 20 and 30% more streaming throughput on 4 workers, Wikidata and Silesia. The study measured 28.2 and 33.0%.
- **Reviewed independently on another machine:** 25.8 and 33.1%, with peak memory unchanged. The same change on 0.1.6's source gives 28.0 and 35.8%.
- **Its open cell is closed:** the v3 command on Silesia, 7.3% slower in the study, is 0.991 [0.967, 1.016] of the time over 40 pairs, from identical machine code.
- **Remaining:** an i9 arm built as a dependency, since the usual recipe can't see this change. [The review](library-candidates-review.md).
