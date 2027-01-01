# Direct decoder and ordinary consumer checks

[All warnings and adverse comparisons](CONTROL-DETAIL.md) • [Original control design](README.md#afternoon-readback-and-additional-controls) • [C7 consumer rule](C7.md) • [C8 control rule](C8.md) • [Source pins](RESULTS.md).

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

To reproduce the coverage extension on S1, C1, C4, C5, C6 and C6R, follow the original plan below. Use #100 and those six in the same D and J memory and writer runs. Use exactly the original limits, multi-member cases, growth decisions, write offsets and full output checks. Require the original error transcript and retention decisions on each. Preserve C1's already checked transcript, which was collected with the release. Use the existing 3,000-case generator, seed 8129. No timing decisions in this series. A successful check cannot override an existing refusal or a missed timing rule.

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

## One worker on the original files

[Measured checks and clocks](data/c8-one.jsonl.gz) • [first control](data/c8-one-all-base.md) • [other control](data/c8-one-all-dup.md) • [center](data/c8-one-all-center.md) • [C8 / R1](data/c8-one-c8-r1.md) • [same binaries through the day](CONSISTENCY.md).

All 36 byte checks passed. On 1,152 timed calls the 12 C8 and 12 R1 elapsed, CPU and process intervals against center all include one. Peak ratios .9993–1.0005. Eight of the 12 duplicate point estimates move more than 3%. None of their intervals excludes one. These observations cannot establish a narrow no-loss bound.

* The slower Silesia C8 points on D are fresh 1.0855 [.9637, 1.2227] and CLI 1.0527 [.9367, 1.1832]. The paired medians are 1.0338 / .9876. The first fresh pair is 1.8054. No sample is removed. The J estimates are 1.0008 and .9744. For D over the seven recordings of the same binaries the elapsed means are 1.0125 [.9656, 1.0617] and .9516 [.8771, 1.0323].
* R1 on Silesia stream J has an adverse interval versus the first control 1.0627 [1.0083, 1.1202], CPU 1.0518 [1.0011, 1.1050]. Against the duplicate it is 1.0114 [.9158, 1.1171], against center 1.0368 [.9680, 1.1105]. The duplicate is 1.0507 versus the first. The eight-run R1 comparison on those binaries is 1.0054 [.9794, 1.0320].
* **Two adverse contrasts remain in the five recordings shared by C8 and S1** at one worker. All five have C8 slower than S1 on Silesia stream D and WD CLI J, with means 1.0481 [1.0093, 1.0885] and 1.0951 [1.0056, 1.1926]. CPU agrees. In just those five runs C8 versus release is 1.0039 and 1.0365, S1 versus release .9578 and .9464. These five full grids had four mirrored pairs per cell. The direct-only record contains C8 and R1, with no S1. Treat the two C8 / S1 results as a review concern even though neither changed file executes in this default route.

```sh
python3 "$P/sensitivity.py" c8-one c8 center
python3 "$P/consistency.py" | diff -u "$P/CONSISTENCY.md" -
```

## Repaired small members at one worker

[36 byte checks and 1,152 full processes](data/c8-members.jsonl.gz) • [first label](data/c8-members-all-base.md) • [second label](data/c8-members-all-dup.md) • [center](data/c8-members-all-center.md) • [C8 / R1](data/c8-members-c8-r1.md).

Each original decoded file was repartitioned into 65,280-byte gzip members using the pinned release recipe. All byte checks passed. Neither C8 nor R1 has an adverse wall, CPU or process interval against either release label or their center. All 24 elapsed and CPU intervals against center include one. Six duplicate estimates move more than 3%. Peak ratios .9992–1.0017.

**Keep WD stream D under review.** C8 / center 1.0543 [.9734, 1.1420], median 1.0531, slower in eight of twelve pairs. Against the first control 1.0751 [.9947, 1.1620], against the second 1.0339 [.9309, 1.1483]. The duplicate itself is 1.0399. The J ratio against center is 1.0172 [.9421, 1.0984]. R1 / center 1.0008 / .9778 on D / J. These controls did not reproduce the original 28–40% short-member penalty. They leave room for smaller losses.

```sh
python3 "$P/sensitivity.py" c8-members c8 center base dup
```

## What changed inside the one-worker executables

[Recorded code bytes and positions](data/direct-offsets.txt) include the SHA-256 of every executable, the complete linked `.text` section, and the actual bytes of `body_fast` and `body_warm`. Read the addresses relative to the linked image. The low six bits are shown separately. This comparison retains relative addresses inside the machine instructions. It complements the earlier listings that normalize references.

* On the two adverse C8 / S1 one-worker comparisons the fast routine has identical bytes, and both the warm and fast routines have the same 64-byte alignment. For API D, `body_fast` starts at 0x87380 on S1 and 0x87a00 on C8. For CLI J the starts are 0x80a40 and 0x81140. Absolute offsets change, as do the bytes in the warm function, despite unchanged normalized instruction listings. A change of fast loop or its low-six-bit alignment cannot account for these two adverse contrasts. These observations alone cannot identify the cause.
* C8 and R1 have the same fast routine bytes as #100 in all five builds. In the generic consumer all three give different low six bits, 16, 0 and 48 for #100, R1 and C8. C3 and C7 have identical G fast bytes to each other, differing from the release despite agreement after normalization. All comparisons of bytes here are within one layout.
* The whole **CLI .text** section, including its placement, is identical on C7 and C3 in each layout. These pairs change only fresh scheduling. On D the section has 420,813 bytes, on J 437,426. The full executable hashes differ. [C7 / C3 on WD CLI D](data/c7-one-c7-c3.md) still measured .8814 [.8141, .9543] elapsed and .8852 CPU, versus 1.0276 [.9608, 1.0991] on J. The same code-section equality holds for F1 / #100, F2 / #100, R9 / R1 and C9 / C8. These observations underscore the limitations of a small guest timing comparison, even with CPU agreement. They provide no reason to dismiss an adverse result automatically.

To regenerate the record, use the six direct and consumer controls, C7, C8 and C9 grids together when preparing the sources. This includes the extra fresh-only variants and S1. The comparison expects the original binary hashes.

```sh
python3 "$P/direct_offsets.py" "$S" | diff -u "$P/data/direct-offsets.txt" -
```

## Ordinary consumer on C8 and R1

[Raw 8-pair study](data/c8-ordinary.jsonl.gz) • [against #100](data/c8-ordinary-all-base.md) • [duplicate](data/c8-ordinary-all-dup.md) • [center](data/c8-ordinary-all-center.md) • [staging increment](data/c8-ordinary-c8-r1.md) • [rates and process time](C8-control-rates.md).

**Review R1 first.** All 60 byte comparisons passed. In 1,280 timed calls R1 had five elapsed and five CPU intervals below parity against center, none above. C8 had two below for elapsed, two below and one above for CPU. Neither C8 process-time interval at the WD targets excludes parity. Peak ratios are .9951–1.0026 on R1 and .9992–1.0096 on C8. Ten duplicate estimates moved by more than 3% in this recording. Keep G separate from the D and J comparisons.

* **WD stream 16T.** C8 / center .9042 [.8495, .9624], CPU .9170, 1.809 GB/s. Versus the first control .9323 [.8384, 1.0366], versus the second .8770 [.7962, .9660]. The duplicate ratio is 1.0630. Only one of the single-control intervals excludes parity. R1 / center .9222 [.8073, 1.0536].
* **WD fresh 20T.** C8 / center .9925 [.9201, 1.0706], CPU .9842, 1.490 GB/s. R1 / center .9675 [.8753, 1.0694]. The identical duplicate measured 1.0706 [1.0074, 1.1378] against the first release measurement. No fresh claim here.
* **Silesia fresh 16T.** C8 / center CPU 1.0566 [1.0005, 1.1158], elapsed 1.0416 [.9867, 1.0996]. Elapsed versus the first control 1.0628 [1.0099, 1.1185], versus the second 1.0209 [.9401, 1.1086]. The duplicate was 1.0411. Preserve this loss and the other adverse single-control measurements.

Adding staging to R1 gives no elapsed or CPU interval below parity on G. The four intervals above parity agree in both metrics. Each stays on the slower side in all eight leave-one-pair-out estimates. The last case runs the default direct path without either change executing. This warrants caution in assigning the other losses to a single cause.

| C8 / R1 in G | Elapsed [95%] | CPU [95%] | Elapsed excluding one pair at a time |
|---|---:|---:|---:|
| WD stream 20T | 1.1337 [1.0189, 1.2615] | 1.1134 [1.0029, 1.2362] | 1.0978–1.1609 |
| Silesia stream 20T | 1.0774 [1.0012, 1.1594] | 1.0807 [1.0128, 1.1530] | 1.0536–1.0972 |
| Silesia fresh 16T | 1.0719 [1.0036, 1.1447] | 1.0915 [1.0128, 1.1762] | 1.0579–1.0903 |
| Silesia fresh 1T | 1.0555 [1.0071, 1.1063] | 1.0555 [1.0090, 1.1041] | 1.0413–1.0648 |

Giving 4, 10, 16 and 20 workers equal log weight, R1 / center stream and fresh are .9474 and .9483 on WD, .9637 and .9755 on Silesia. C8 / center gives .9892 and .9789 on WD, 1.0137 and 1.0302 on Silesia. The directly paired C8 / R1 ratios are 1.0440 and 1.0322 on WD, 1.0519 and 1.0561 on Silesia. This descriptive comparison supports reviewing replay separately. It gives no reason to split the API implementations. The D and J confirmations leave the contribution of staging above replay uncertain as well.

```sh
python3 "$P/sensitivity.py" c8-ordinary c8 r1 center base dup
python3 "$P/rates.py" c8 c8-one c8-members c8-ordinary | diff -u "$P/C8-control-rates.md" -
```

## Earlier sources on repaired members

[36 byte checks and 1,152 timed processes](data/c7-members.jsonl.gz) • [first release label](data/c7-members-all-base.md) • [second](data/c7-members-all-dup.md) • [center](data/c7-members-all-center.md) • [C7 / C3](data/c7-members-c7-c3.md).

All bytes agree on both corpora, both layouts and all three contracts. Three duplicates moved more than 3%, all on D. Peak ratios .9980–1.0001 against center. **C7 on Silesia stream J** took 278.31 ms against 263.22 ms, elapsed 1.0573 [1.0021, 1.1156], CPU 1.0555 [1.0014, 1.1127]. C3 elapsed .9965 [.9665, 1.0275]. All other elapsed, process and CPU intervals for C7 or C3 against center include one.

* The duplicate is 1.0039 on the affected call. C7 elapsed versus the first label is 1.0594 [1.0004, 1.1219], versus the second 1.0553 [.9938, 1.1205]. C7 / C3 is 1.0610 [1.0152, 1.1089] and the paired median is 1.0606. Leave-one-pair-out estimates span 1.0496–1.0704. The loss merits reporting even without an adverse second-control interval.
* The C7 change to parallel fresh scheduling does not execute in a one-worker default stream. The [API executables](data/direct-offsets.txt) have different linked code sections. The fast bodies agree byte for byte with the same alignment at offsets 0x8d980 on C3 and 0x8d800 on C7. The warm bodies have matching normalized listings and different bytes. The CLI sections are identical within layout. Keep this separate from the [C8 and R1 member comparison](#repaired-small-members-at-one-worker).

```sh
python3 "$P/sensitivity.py" c7-members c7 c3 center base dup
```

## Earlier sources in the ordinary consumer

[60 byte checks and 1,280 timed processes](data/c7-ordinary.jsonl.gz) • [first release label](data/c7-ordinary-all-base.md) • [second](data/c7-ordinary-all-dup.md) • [center](data/c7-ordinary-all-center.md) • [C7 / C3](data/c7-ordinary-c7-c3.md) • [all warnings](CONTROL-DETAIL.md#c7-ordinary).

All bytes agree. C7 beats center in 15 of 20 elapsed and 15 of 20 CPU intervals. On WD stream 16T the elapsed ratio is .9151 [.8239, 1.0164], on WD fresh 20T .8463 [.7907, .9059]. Versus C3 the same two calls are .8897 [.7787, 1.0165] and .9184 [.7957, 1.0601]. All 16 parallel C7 / C3 point estimates favor C7 on both wall and CPU. Four of eight streaming and four of eight fresh elapsed intervals exclude parity. Both sources still have ten additional allocation errors on the targeted refusal test.

* Equal log weights over the four parallel worker counts give C3 / center stream and fresh .9563 and .9854 on WD, 1.0140 and .9793 on Silesia. C7 / center gives .8451 and .8716 on WD, .9223 and .8872 on Silesia. The original WD expectation was .92 and .94, Silesia .95 and .96. The two G builds therefore differ sharply in their response. The centered C3 launch-to-exit loss on Silesia stream 10T is 1.0980 [1.0055, 1.1989]. C3 also has adverse single-control intervals on WD fresh 10T. Peak ratios against center .9996–1.0061 for these sources.
* Fourteen duplicates moved more than 3%. On WD stream 10T the identical second executable measured 1.0743 [1.0069, 1.1462] elapsed and 1.0556 [1.0011, 1.1130] CPU. In the [separate D and J diagnostic](CONTROL-DETAIL.md#cli-controls-with-identical-machine-code), 62 of 108 CLI comparisons with identical code sections within each pair moved by more than 3%. Four elapsed intervals favor the numerator and one favors the denominator. These figures describe uncertainty. No correction has been applied to another timing.

### Why a fresh-only edit can affect streaming

[Replay symbol record](data/replay-builds.txt) • [reader](replay_builds.py). R1, C8, C3 and C7 share one exact replay source blob. C3 and C7 differ only in fresh.rs. In G, changing that file also changed the code generated for the shared replay loop. The 16 parallel comparisons therefore do not isolate the scheduling change. The earlier [D and J verdict](C7.md#second-factorial-verdict) holds.

| Linked replay_runs | Bytes | Static instructions | Static call sites | Reference to memmove |
|---|---:|---:|---:|---|
| D, all four sources | 983 | 215 | 1 | no |
| J, all four | 1,020 | 220 | 1 | no |
| G, C3 / R1 / C8 | 1,536 | 339 | 11 | yes |
| G, C7 | 1,203 | 245 | 1 | no |

In G on C3 the function loads the memmove pointer at offset 0xf4. The first two group copies call through registers at +0x244 and +0x275. At +0x1cf on C7 it emits the same ordered copies with vector loads and stores. The instruction hashes normalize relocations and retain local branch offsets. The counts are static, with no inference about retired instructions. The memmove issue was [already addressed for 0.1.7](https://github.com/lmmx/upigz/commit/58d14178607e5e0cb674dd66c8a5ac9681774ed0). No port, timing credit or new experiment here. R1 and C8 have identical normalized replay_runs within each of D, J and G. This difference between C3 and C7 cannot account for the G losses when adding staging to R1.

```sh
python3 "$P/replay_builds.py" "$S" | diff -u "$P/data/replay-builds.txt" -
for a in c3 c7; do
  objdump -Cd --no-show-raw-insn --disassemble=upigz::decode::replay::replay_runs "$S/bin/api-$a-g"
done
python3 "$P/control_summary.py" | diff -u "$P/CONTROL-DETAIL.md" -
```
