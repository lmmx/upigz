# CFAR v5 calibration and replay

The [evaluation plan](../V5_PROTOCOL.md) precedes this work. All commands below run from
`research/perf_interface`. They use local Git objects, a disposable build directory and
a Linux x86-64 analysis VM. No workstation recipe or submission is involved.

## Checking the published results

Start with the [results and limitations](../V5_REPORT.md) and the
[readback tables](../evidence/v5/readback/README.md). Use Python 3.12,
NumPy 2.3.5 and SciPy 1.17.0. Run from this checkout with ordinary Git
objects available locally and new, unused output paths.

```sh
export OPENBLAS_NUM_THREADS=1 GIT_NO_LAZY_FETCH=1
python3 -m v5.verify
python3 -m v5.verify --reprice
python3 -m v5.score /tmp/cfar-vm --selection vm
```

The first check verifies the freeze, regenerates the accounting ledgers
and repeats both scorer dry runs. The second also rederives prices and
predictions from saved calibration and geometry. These products must be
byte-identical. The third reads the 4,080 new-input VM process records
included on this branch. No historical Git objects are required for
these commands.

The registered W3 reader and physical archives require additional local
objects. The [validation plan](VALIDATION.md) and [W6 readback
supplement](W6_SUPPLEMENT.md) document the study boundaries.

| Commit | Purpose |
|---|---|
| `15649f7f` | Registered reader, machine and schedule checks |
| `269128ff` | W3 two-layout primary receipt |
| `832366c2` | W3 earlier qualification and chunk comparisons |
| `8f1a13e9` | W6 registration, including the failed A/A precision check |

```sh
python3 -m v5.readback --keep /tmp/cfar-readback
python3 -m v5.verify --scores
python3 -m v5.score /tmp/cfar-scores
python3 -m v5.baseline /tmp/cfar-scores /tmp/cfar-cp11
python3 -m v5.residuals /tmp/cfar-scores /tmp/cfar-residuals
python3 -m v5.figures /tmp/cfar-scores /tmp/cfar-cp11 /tmp/cfar-figures
python3 -m v5.portability /tmp/cfar-scores /tmp/cfar-matched
```

The first command checks six compact tables from the VM receipt,
primary W3 and W6. It checks each key and the pre-rounded decisions,
with a small numerical tolerance for ten-digit presentation.
`--scores` also replays the three [earlier tables](QUALIFICATION.md)
and checks the 480 primary and 128 earlier published medians.
It verifies the [scorecard](../evidence/v5/readback/scorecard.json),
the [clock controls](CLOCK_RESULTS.md), the [elapsed-time
comparison](WALL_ONLY.md), the [matched transfer](TRANSFER.md)
and [both W6 chunk diagnostics](CHUNK_RESULTS.md). It may be combined with `--reprice`.

The last five commands keep detailed results for the seven studies,
the CP11 comparison, residuals, plots and transfer ledgers. W6
preserves multiple opponents per key. Its separate analysis is under
`/tmp/cfar-scores/retained/` in `residuals.json` and `diagnostics.json`.
The full design is the default and requires both supplementary VM
receipts. `--selection i9` on `v5.score` reads only archives.
For the five-study subset that predated the two complete supplementary
runs, use `--selection published` on `v5.score`, `v5.residuals` and
`v5.figures`. Omit `v5.portability` for that subset. Its transfer result
is `UNMEASURED` by construction. No command above submits a job, times
a decoder, changes the queue or fetches Git objects.

See the [worked costs](COSTS.md) and [ranking results](RANKING.md).
An [independent reader](STABILITY.md) reconstructs the main point
estimates and drops one matched batch at a time. The [placement
check](PLACEMENT_RESULTS.md) reads the earlier W3 archive. Both need
the corresponding local Git objects, Git and GNU tar. The [work and
concurrency breakdown](ATTRIBUTION.md) and figures use checked-in
tables alone. These optional checks use Node 20 or newer.

```sh
node v5/stability.mjs > /tmp/cfar-stability.json
diff -u evidence/v5/stability.json /tmp/cfar-stability.json
node v5/placement.mjs > /tmp/cfar-placement.tsv
diff -u evidence/v5/readback/placement.tsv /tmp/cfar-placement.tsv
node v5/attribution.mjs > /tmp/cfar-attribution.json
diff -u evidence/v5/readback/attribution.json /tmp/cfar-attribution.json
node v5/views.mjs /tmp/cfar-views
for view in primary retained vm; do
    diff -u "evidence/v5/readback/$view.svg" "/tmp/cfar-views/$view.svg"
done
```

The three [clock control checks](CLOCK_RESULTS.md#replay-without-measuring-anything),
the [chunk and mutex replays](CHUNK_RESULTS.md#checking-both-experiments)
and `python3 -m v5.wall_only /tmp/cfar-scaling` can also run without
a benchmark or historical Git objects. All of these checks use the
recorded VM environment and compiler metadata where relevant.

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
