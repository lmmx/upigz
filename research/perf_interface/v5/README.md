# CFAR v5 calibration and replay

The [evaluation plan](../V5_PROTOCOL.md) precedes this work. All commands below run from
`research/perf_interface`. They use local Git objects, a disposable build directory and
a Linux x86-64 analysis VM. No workstation recipe or submission is involved.

## Checking a completed release

Run `OPENBLAS_NUM_THREADS=1 python3 -m v5.verify` with Python 3.12, NumPy
2.3.5 and SciPy 1.17.0. This checks the seal, regenerates the accounting
ledgers and repeats both scorer dry runs. It compares every product byte for
byte in temporary storage. Add `--reprice` to rederive the prices and every
prediction from the saved calibration and input geometry. Add `--scores`
to reread the three VM samples and both historical archives and regenerate
the comparisons, residual tables and SVG figures. Only the latter step requires the
historical Git objects referenced in [VALIDATION.md](VALIDATION.md).
The options can be combined. The verifier never launches a decoder, runs
hardware probes, requests a benchmark or fetches data.

## Reproducing the independent inputs

The corpus manifest pins both hashes, both sizes, the name and the split. Rebuild with
the pinned Rust toolchain and locked dependencies, Python 3.12, GNU gzip, gcc,
zlib headers, Valgrind 3.24, binutils and LLVM 19.1.7. The local repository needs these
Git objects (fetch their containing branches into remote-tracking refs if absent).

| Object | Content |
|---|---|
| `7e092a6e` | safe master kernel and the old source calibration archive |
| `9a76bfde` | `bench-data` archive bytes |
| `e4875289` | `research/w5-bench-data` archive bytes |
| `15649f7f` | the retained crates, W6 input generator, manifests, registration plans and lockfile |

```sh
export CFAR_CORPORA=/tmp/cfar-data CFAR_PROBES=/tmp/cfar-kernels
python3 -m v5.inputs "$CFAR_CORPORA"
python3 -m v5.overlap "$CFAR_CORPORA" /tmp/cfar-block-overlap.json
cmp /tmp/cfar-block-overlap.json evidence/v5/calibration/block_overlap.json
python3 -m v5.build "$CFAR_PROBES"
python3 -m unittest v5.test_observe -v
python3 -m v5.calibrate "$CFAR_PROBES" "$CFAR_CORPORA" /tmp/cfar-calibration
```

The last command targets the recorded VM configuration. Set `--solo-cpu`,
`--other-cpu` and `--controls` to available affinity indices on a different *analysis VM*.
Exact run times and executable hashes (including debug paths) will vary. The committed
samples are the input to the frozen price calculation.

* The original collection allowlist contains three older training inputs
  using source and binary material. The two Wikidata prefixes are absent.
  The [block audit](../evidence/v5/calibration/block_overlap.json) further
  **excludes `source-small` from pricing**. Earlier exploratory stage checks
  used it. They cannot enter the final service fits, perturbations or transfer.
  Keep the original collection receipts intact for audit and reproduction.
* Eight generated training archives range from low-entropy runs to nearly
  incompressible stored blocks. Six new evaluation inputs use independent seeds.
  They exercise some of the same generators and are a controlled extrapolation
  in size, compression settings and scheduling. They cannot establish
  generalization to every gzip stream.
* The Rust binary itself refuses nonzero repetition counts on a compressed
  digest outside the allowlist. Python additionally checks name, filename, raw
  hash, compressed hash, sizes, old validation splits and the pinned manifest.
  `Probe.observe(..., reps=0)` executes semantic checks without starting timers.
  Each timing run has an untimed exactness check first. No fitted label is a
  decoder wall time.

The block audit takes each full, nonzero 4 KiB block starting at a multiple
of 4,096 in each of the 14 registered and new evaluation files. It compares
the entire block at every possible byte offset of each calibration file.
The vectorized filter only skips impossible matches. Of 146,635 checked
blocks, 142 in `source` occur in `source-small`. This is 142 of 347 full
blocks there, two of which contain only zeros. The other ten candidates
have no such matches. The check can miss shorter shared material and cannot
prove statistical independence. It uses decoded bytes and no wall data.
The original split guards still check identities against all three previous
validation manifests.

The estimator reads only the ten approved inputs. The reader tests repeat
the fit after removing every measurement field on the excluded rows.
The three independent trace inputs are `cal5-index`, `cal5-packets` and
`cal5-prose`. This replaces the exploratory `source-small` traces before
any forecast checkpoint or validation timing.

## What the observations mean

`calibration/service.jsonl` stores every warm component repeat in ns, with division
by inner repetition count already applied. Each line contains one input/route/size
and both code layouts. The two compiled executables share a source. They use the
actual public decoder components and the exact private M0 functions imported
from the pinned text into a separate crate. There is no outer API time column.
A hot stage already pays for the instructions, normal cache hits and branch
losses the VM experienced. It does not price fresh allocation, cross-worker
handoff, simultaneous contention or output release.

`blocks.c` uses zlib `Z_BLOCK` to check the beginnings, ends, stored bytes and output
lengths of the surviving chunks. `kernels.rs` records the actual bit-aligned
search result, missing intervals and squashed speculative candidates. It replays
the byte-conserving merged chunk for a recovery and reports speculation separately.
It requires a complete single gzip member. Unsupported segmentation and split
retry cases fail explicitly. Every route checks the full decoded SHA-256, sizes
and stripe CRCs. Padded bytes, dynamic probe budgets, prefix-only replay after
marker extinction and the length of the initialized M0 word array are distinct
from payload bytes.

`calibration/machine.tsv` contains raw samples. Each row starts with kind and two
integer parameters. `clock` measures dependent adds and multiplies in cycles/ns.
`chase` gives KiB, independent chains and ns/load. `handoff` is ns/transfer.
`spawn` gives ns through creation and additional ns through join. `wake` gives
round-trip ns for signal (0) or broadcast (1) at the given number of waiters.
`base` and `thp` give MiB, workers, maximum per-worker ns for first write, rewrite
and read, followed by separate munmap ns and total minor faults. The pressure
experiment used a fresh mapping on each repeat.

`calibration/twins.jsonl` records paired medians after a rendezvous outside
each independent process's timed interval. The two processes receive the same
work. The recorded guest L2 sharing labels produced no stable sibling penalty.
Those labels are insufficient to infer physical SMT on this VM. No i9 SMT
measurement is claimed.

[Target primitives](i9_primitives.json) are transcribed from the independent
hardware studies identified there by repository, revision and blob. The input
is hardware service and traffic only. It contains no decoder throughput or
prior qualification counters.

## Supplemental calibration and blind features

Use the same probe and data directories as above. For collection put the files
from the last calibration command under a **new** evidence directory. Keep it
outside the checkout. The commands intentionally reject existing sample files.

```sh
export EV=/tmp/cfar-experiment
mkdir "$EV"
cp -R /tmp/cfar-calibration "$EV/calibration"
for name in aux search sweep
do
  python3 -m v5.build "$CFAR_PROBES" --source "$name"
done
python3 -m v5.build "$CFAR_PROBES" --source detail --default-only
python3 -m v5.aux "$CFAR_PROBES" "$CFAR_CORPORA" "$EV/calibration/aux.jsonl" \
  --calibration "$EV/calibration"
python3 -m v5.search "$CFAR_PROBES" "$CFAR_CORPORA" "$EV/calibration/search.jsonl"
python3 -m v5.sweep "$CFAR_PROBES" "$CFAR_CORPORA" "$EV/calibration/sweep.jsonl"
python3 -m v5.micro "$EV/calibration/micro.tsv"
rustc -C target-cpu=x86-64-v3 -O --edition=2021 v5/pattern.rs -o "$CFAR_PROBES/pattern"
taskset -c 4 "$CFAR_PROBES/pattern" > "$EV/calibration/pattern.tsv"
python3 -m v5.geometry "$CFAR_PROBES" "$CFAR_CORPORA" "$EV/geometry.jsonl"
python3 -m v5.detail "$CFAR_PROBES" "$CFAR_CORPORA" --evidence "$EV"
python3 -m v5.headers "$CFAR_CORPORA" --evidence "$EV"
OPENBLAS_NUM_THREADS=1 python3 -m v5.services /tmp/hot.json --calibration "$EV/calibration"
```

* The auxiliary probe times the exact private M1 services, CRC concatenation,
  buffer resize and the preallocated W5 direct loop. It also counts M0 marker
  groups and their transitions. The second extraction pass counts copy tiers
  such as short-distance overlaps. These counts have separate calibration and
  prediction files.
* Search costs use a rotation of many intervals. A short, immediately repeated
  dynamic search benefits disproportionately from predictor state. The SWAR
  member check exhibits the same phenomenon even under interval rotation on
  small files. A separate whole-input sweep interleaves different files and
  measures the W6 atomic minimum check too. Retain the repeated-search test
  as a diagnostic only. Count first-byte candidates in the actual gzip ranges.
* The short default branch microbenchmark is a negative control. The independent
  length sweep uses an equal-taken-rate control and reports the median of the
  long-pattern costs. The VM penalty is a differential cycle estimate per
  *assumed* miss. It is not a counter reading.
* The additional idle probes measure per-thread issue and readiness timestamps,
  total join, wake wall and CPU demand, return counts, and page and teardown
  demand of word and token vector lifetimes. The machine derivation transfers
  scheduling and teardown in cycles and uses the measured same-machine i9
  incremental 4 KiB page costs. The THP ratio is a VM assumption on the i9.
* The service fit uses layout geometric means, nonnegative coefficients,
  column scaling, small ridge augmentation and five Huber reweightings.
  We inspected candidate bases and errors on calibration cases. Leave-one-input-out
  diagnostics on them are development checks. They are **not** a blind
  accuracy estimate. No row from an evaluation corpus enters a price fit.
* The observation keys cover 101 route and size combinations, 1,649 surviving
  chunks and 1,581 scan intervals. There are 15 rejected speculative starts
  at 11 distinct pairs of corpus and bit offset. The pinned registrations and legacy
  cell maps specify the physical panels. No registration is submitted.
  The VM design fixes a separate six-input, two-layout panel.

To recalculate the service checks from committed data, omit the calibration
argument. Run `OPENBLAS_NUM_THREADS=1 python3 -m unittest v5.test_services` for
the pricing and panel tests. They require NumPy and SciPy (2.3.5 and 1.17
in the analysis environment). The registration files are byte-for-byte copies
of the two plan objects above. Replaying the predictions needs no external checkout.

## Dynamic paths and scheduling

[MODEL.md](MODEL.md) documents the equations and the per-path schedules.
Add the untimed isolated speculative parse to the new evidence directory.

```sh
python3 -m v5.build "$CFAR_PROBES" --source discard --default-only
python3 -m v5.discard "$CFAR_PROBES" "$CFAR_CORPORA" --evidence "$EV"
```

To rebuild the dynamic paths as well, collect with Lackey on the same calibration
binaries. This can take hours. Put the GNU tools and llvm-mca-19 on PATH.
If Valgrind needs a separate libc debug tree, supply the debug root with
the optional debug flag. The spool and destination must be disposable.

```sh
python3 -m v5.trace "$CFAR_PROBES" "$CFAR_CORPORA" /tmp/cfar-spool /tmp/cfar-full.json
python3 -m v5.replay "$EV/calibration/windows.json.gz" "$EV/calibration/trace.json" \
  --capture "$CFAR_PROBES" /tmp/cfar-spool
cmp /tmp/cfar-full.json "$EV/calibration/trace.json"
```

Reprojecting the archived samples only requires LLVM 19.1.7 and the local
Rust projectors. The archive stores both the AT&T form for MCA and the Intel
form for the symbolic address checker. No VM benchmark is executed in replay.

```sh
python3 -m v5.replay evidence/v5/calibration/windows.json.gz /tmp/reprojected.json
cmp evidence/v5/calibration/trace.json /tmp/reprojected.json
OPENBLAS_NUM_THREADS=1 python3 -m unittest discover -s v5 -t .
```

## Concurrent first writes

Run the no-input primitive on the analysis VM with other jobs idle.

```sh
python3 -m v5.faults /tmp/cfar-pages --cpus 0 1 2 4
cp /tmp/cfar-pages/faults.tsv /tmp/cfar-pages/faults_build.json "$EV/calibration/"
```

The VM needs four available vCPUs and Linux THP in madvise mode. The C
probe touches one byte per worker on distinct pages, then at disjoint
addresses on a common, previously untouched 2 MiB page. Stores are
synchronized or staggered by 16 to 512 µs. Seven rounds cover 32 extents
per setting. The ten space-separated columns are repeat, workers, common
mapping flag, requested delay in µs, extent, worker, promoted KiB, start
relative to worker zero in ns, elapsed ns and thread minor faults.
Full-promotion cases only enter this calibration. All 301 mappings
qualified on this VM, for 28,448 observations.

The median isolated first store took 161.95 µs. The two-worker curve
uses observed gaps, counting the later store's minor fault as an
extra attempt. Its median conditional elapsed time relative to concurrent
independent extents was 0.303. The three- and four-worker controls check
the same curve with no coefficient update. Averaged equally over the
13 stagger settings, the mean absolute error in the probability per
additional worker was 5.26 and 6.87 percentage points respectively.
These are local page experiments. They say nothing directly about how
often a particular i9 kernel loses a THP allocation race.

## Following a price into a decision

The [model](MODEL.md) describes the equations. The [protocol](VALIDATION.md)
gives the command sequence. From the interface root, run
`python3 -m v5.audit /tmp/cfar-v5-audit` on the sealed forecasts.
Follow a service through the output tables in this order.

| File | What the numbers mean |
|---|---|
| `hot_units.tsv` | Estimated VM cycles per feature unit. The bounds are the extrema across ten leave-one-input-out fits. The three stage errors repeat for all features in the same service. Correlated features can trade weight between fits. |
| `projected_cpi.tsv` | Per calibration input, route, symbol and machine, compare raw chain and finite-window bounds to issue and execution. Only the columns ending in `_paid_cpi` enter the total. The number of irregular misses divided by fill waves estimates effective overlap at each level. |
| `service_per_1000_vm_cycles.tsv` | After normalization and medians, each 1,000 VM cycles purchases the displayed cost on a solo or paired core. The source column identifies proxies and services without dynamic coverage. |
| `*_walls.tsv` | Critical costs in elapsed ns, modeled task counts, memory demand, busy slots and signed changes under individual removals. Only the `path_*` columns partition the central wall. |
| `*_pairs.tsv` | Matched ratios, log-width contributions and the final call for both directions or abstention. |
| `*_triangles.tsv` | Equal-chunk streaming W3, W5 and W6 forecasts and the three direct comparisons wherever all three arms run. |

All these ledgers are available before evaluation. Use the price sheets in
`evidence/v5/frozen/` for full precision at the saved 11 significant digits.
The simulator uses unrounded internal values until serialization.

The separate `expanded_i9_synthetic` section in `audit.json` exercises
every forecast key through the evaluation join in both layouts. It feeds
the API and teardown clocks separately, once from the forecast centers
and once with all contrasts tied. There are 830 simulated processes,
1,282 wall rows and 1,086 pair records per fixture. These include
overlapping registration records and hypothetical v3 backing choices.
The v2 `w5_cand_fresh_t10` label has only a call forecast. No inclusive
measurement is invented for it. The full process-to-PMU file exercise
remains the [offline runner](../i9_calibration/PROTOCOL.md#cp12-resolves-peer-7-w1).
Both checks use synthetic data only.
