# What to review on the original release

This is an experiment on the combined published 0.1.6. Start from #100 at `8e0b991e24758fcd5c908270e6d4a004c84fb09d`. No review approval, release qualification or lab request is implied. The history intentionally contains failed experiments and commits with disjoint sources. Compare the specific trees. Do not merge that history to obtain one change.

**Start with R1.** The [ordinary Cargo comparison](CONTROLS.md#ordinary-consumer-on-c8-and-r1) found four adverse elapsed and CPU comparisons when staging was added to R1. The paired [D and J repeat](C8.md#independent-target-repeat) supports adding replay to staging on WD stream 16T. Adding staging to replay remains uncertain. The exact C8 source is preserved for that review. Both sources still require a pressure decision.

## Two independent source changes

| Comparison with #100 | Commit | Review surface |
|---|---|---|
| R1 | `75d97a66e29b4632374cdddff48757bc9ce7d06f` | `src/decode/replay.rs` |
| S1 | `8bfbe671b5101ebe9e6b27f0498216656c6392b4` | `src/decode/tokens.rs` |
| C8 | `1f1d9166609471bdb29802d959895e801dbdd553` | Exactly the two files above, same blobs |

```sh
git diff 8e0b991 75d97a6 -- src
git diff 8e0b991 8bfbe67 -- src
git diff --stat 8e0b991 1f1d916 -- src Cargo.toml Cargo.lock
git diff --exit-code 75d97a6 1f1d916 -- src/decode/replay.rs
git diff --exit-code 8bfbe67 1f1d916 -- src/decode/tokens.rs
```

The exact C8 source tree is `c1cd2d3a859677f8ea982ce49a71d5ed61e2e63b`. It leaves #98, the direct decoder including its small-member repair, public signatures, CLI, finder, command layout, allocation policy and dependency versions unchanged. Both files are safe Rust. The [source audit](audit.py) also checks every measured negative variant. An audit of scope and tests cannot substitute for an independent review of the invariants below.

### Replay

1. `replay_runs` only takes ordinary commands with 0–32 live literals while there is full history, 32 readable literal bytes and a 322-byte output margin. Review the shift from `o` to `x = o - WINDOW`. The source starts in valid history even if the length exceeds the distance. The 32 literal stores include at most 32 speculative bytes. Only actual literals can precede the start of the match. Each ordered copy must see just the history and the previously committed prefix. Nothing advances by the speculative count.
2. The helper leaves the nearest boundary to the original code. On worker replay the command triggering CRC is still hashed at the original boundary. On streaming, stopping at `fast_end - 31` limits the last accepted start to `fast_end - 32`. Every command which might require an intermediate flush remains on the old path. Check 0, 32, and 33 literal counts, and distances 1, 7, 8, 31, 32 and 32,768. Long literal-only commands use the original path. The worker prefix validating distance against the available dictionary stays in place.
3. The inherited comment above `copy_groups` describes the former eight-literal callers. For this additional caller use the stronger assertion `32 + 288 <= LIN_OUT_MARGIN` inside `replay_runs`. The [edge tests](edges.rs) verify exact output, CRC, full sequence of sink calls, failure cutoffs and untouched bytes beyond the advertised extent.

### First pass

1. A 1,024-entry batch has separate literal and command positions. Check the allowance for three literals and a pending run up to u32::MAX. The command lane must fit the previous pending run even when current output contains almost no literals. No new heap storage or unchecked vector length. Check the stack cost of 7,178 bytes of array payload against the 256 KiB worker stack, especially on other targets.
2. Verify that a full batch yields **between** the original decoder's turns. A pause saves the cursor before the next unconsumed root. It neither retires history nor resets a pending literal run. The next lookup and refill must leave the same state. The ordinary table and the original checked tail avoid changing the moment the 64 KiB stripe reserve runs. Live bytes and commands are appended before returning a parse error. A later `start` resets scratch, and a continuation reloads from the saved history.
3. [C8](C8.md) has both the exact stripe ledger and an observable public counterexample to the earlier grouping. Rerun the latter against any proposed improvement before treating a speed gain as eligible. Test the 840 MiB prefix case repeatedly, including the release. The first adverse call and each repeat are preserved. The release itself also refused a call. Status equality is unproven at the allocator boundary. The same caution applies to concurrent fresh calls at 1,152 MiB.

### Evidence before any physical study

Read [the programme](PLAN.md) and [C8's same-run comparisons](C8.md#six-arm-repeat), then rerun the specific public calls on independently built sources. In addition to the two specialized layouts, examine one-worker timing on the regular and concatenated small-member inputs and the ordinary dependency build. Resolve any adverse signal against matched controls before proceeding. The 4-CPU guest is oversubscribed above four workers. No paired guest effect establishes a physical GB/s rate.

Any workstation proposal belongs in the independent review and registration process with the shared queue owner. Retain the correct control, the isolated and joint sources, and the same contracts in any follow-up. A later release or rebase would require fresh qualification.

### Stack use in the measured binaries

[Unwind records for both layouts](data/frames-dj.json) • [ordinary consumers](data/frames-g.json). On Linux x86-64, use the exact API and CLI binaries and read each symbol's maximum stack-pointer based canonical frame address offset. Add `TokenDecoder::run`, `body` and the larger of any alternative `batch` specializations. This subtotal covers these frames only. It excludes other callers and callees. It is neither a high-water mark for the worker nor a measurement on other platforms.

| Binary | #100 | R1 | C8 | C8 increase |
|---|---:|---:|---:|---:|
| D and J, API and CLI | 4,480 | 4,480 | 11,856 | 7,376 B |
| G, ordinary API | 2,320 | 2,320 | 9,728 | 7,408 B |

These offsets account for the expected 7,178-byte array payload plus some extra space. Compare with the existing 262,144-byte stack for decoder workers. R1 leaves these frames the same. The rejected C11 joint source reaches 15,760 bytes on D and J.

```sh
python3 "$P/frames.py" "$S" base r1 s1 c8 c3 s10 c10 s11 c11 | diff -u "$P/data/frames-dj.json" -
python3 "$P/frames.py" "$S" base r1 c8 c3 c7 --layouts g | diff -u "$P/data/frames-g.json" -
```

These checks also compare the original executable hashes. If rebuilding from another directory, look at the offsets separately if binaries differ.

### Build coverage

[Five builds with pinned source and compiler versions](data/portable.txt). Unmodified #100, R1, S1, C8 and C11 all built with the release's minimum 1.80.0 compiler on this x86-64 Linux guest. Ran the resulting CLI's version check. On Rust 1.99.1, checked all targets for 32-bit x86 Linux, ARM64 Linux and x86-64 Windows MSVC and built rustdoc with warnings denied. These three cross-target checks cover compilation only. The runtime comparisons in this programme are Linux x86-64.

```sh
bash "$P/portable.sh" "$S" base r1 s1 c8 c11 | diff -u "$P/data/portable.txt" -
```

Requires both toolchains, the three target libraries for Rust 1.99.1 and the cached packages in the release lock file. Cargo runs offline with an isolated vendored source directory.

### Four-worker cut size

On the two large single-member inputs, the API uses 1 MiB compressed pieces below ten workers, then 256 KiB. One worker without an explicit chunk size uses the repaired direct decoder. The [1 MiB turn comparison](data/c8-1024-turn-check.txt) and [slides](data/c8-1024-refills.txt) extend the [256 KiB check](data/c8-turn-check.txt) and [slides](data/c8-refills.txt). C8 reproduced every #100 fast turn, reserve call, live tape, capacity decision and final window on the same cuts. This includes 15,255,833 WD and 24,024,741 Silesia turns at each size.

| Input | Piece KiB | Pieces | Slides | Reserve calls | Commands before finalization |
|---|---:|---:|---:|---:|---:|
| WD | 1,024 | 39 | 4,097 | 8 | 9,672,603 |
| WD | 256 | 153 | 4,034 | 5 | 9,672,603 |
| Silesia | 1,024 | 65 | 3,214 | 10 | 17,973,709 |
| Silesia | 256 | 260 | 3,127 | 6 | 17,973,706 |

At one WD slide per cut size the staged path rewinds *before* an available initial refill while the release refills first. Applying that one legal refill gives exactly the original state. The script checks the physical input requirement and full state, and the next symbol comparison is strict. Pending literals at a piece boundary can affect counts before finalization. The two sources agree within each size. The separate C13 count of selected blocks, slots and actual hits is byte-for-byte the same JSON at both sizes. Only the 256 KiB diagnostic included phase timers.

```sh
python3 "$P/turn_check.py" "$S" c8 --kib 1024 | diff -u "$P/data/c8-1024-turn-check.txt" -
python3 "$P/turn_check.py" "$S" c8 --kib 1024 --rewinds --refills | diff -u "$P/data/c8-1024-refills.txt" -
python3 "$P/joint_check.py" "$S" c13 --kib 1024 | diff -u "$P/data/c13-joint-check.json" -
```

### Memory during the complete API call

[Measured peak, retained RSS, minor faults and elapsed through output drop](CONTROL-DETAIL.md#memory-and-output-release). These are absolute paired differences and drop-inclusive ratios from the 24-pair target comparison. The first two columns below use arithmetic differences of process RSS in KiB. Retained RSS includes the loaded input and decoder after dropping a fresh result. It is a different Linux measurement from the launcher's peak. The table isolates the increment of staging in an already replay-optimized decoder.

| C8 minus R1, fresh 20T | Peak KiB [95%] | Retained KiB [95%] | Minor faults [95%] |
|---|---:|---:|---:|
| WD D | +188.7 [114.6, 262.7] | +197.3 [139.5, 255.2] | +48.7 [8.9, 88.5] |
| WD J | +118.2 [69.2, 167.1] | +107.4 [59.0, 155.9] | +19.4 [−8.0, 46.8] |
| Silesia D | +100.4 [3.7, 197.1] | +105.8 [25.8, 185.7] | +14.3 [−16.0, 44.7] |
| Silesia J | +172.5 [97.2, 247.8] | +206.5 [133.1, 279.9] | +55.4 [30.9, 80.0] |

**The extra resident memory is small and measurable.** All four fresh comparisons with R1 have positive peak and retained intervals. When adding replay to S1, every corresponding peak and retained interval includes zero. Staging's larger frame is one possible contributor. RSS alone cannot attribute it to a particular allocation, stack frame or refusal. For scale, even the two identical WD J release labels differ by −63.9 KiB [−126.1, −1.8] of peak RSS.

Against the centered release on WD fresh 20T the C8 differences in retained memory are +191.0 KiB on D and +133.5 KiB on J. Including output drop in the clock, elapsed ratios are 1.0152 [.9619, 1.0715] and .9125 [.8773, .9492]. These values preserve the layout sensitivity of the original fresh call. Keep the [strict pressure outcomes](C8.md#growth-check-stopped-on-c8) separate from these ordinary measurements.
