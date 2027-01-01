# 0.1.5 measurement handoff

**Dry only until reviewed.** Code revision `73c9285d0a8ca66369c5cbdde96b0be77a0a4f5c`
on `research/release-stage-measurement`, directly based on the peeled v0.1.5 and py-0.1.5
release commit `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`. The handoff adds documentation.
Review the [method, controls and decision rule](README.md) alongside the code. No queue edit,
ready signal, tag, adoption decision or change to 0.1.6 is part of this handoff.

## Untimed readback, 1 January 2027

At the code revision above, Rust 1.99.1 and Python 3.12.14 built and checked both binaries
for both builds on Linux. All 346 wd-256 comparisons passed. Manifest SHA-256 was
`b9530fa0c9464e2dbd9242c8690c4e5e02893f87a0fd6f239bbac12f1e58d4e7`.
All six manifest members verified, and replay returned null measurements. The digest
identifies this local dry attempt. Timestamps, build paths and schedules vary across attempts.
One Rust and twelve Python tests passed, including synthetic scheduler, PMU, rejection,
schema and release anchor checks.

| Example | Coarse boundaries | Detailed clock boundaries |
|---|---:|---:|
| Fresh 1 | 4 | 6,384 |
| Fresh 10 | 696 | 12,268 |
| Fresh 20 | 776 | 13,052 |
| Streaming 1 | 4 | 12,288 |
| Streaming 10 | 700 | 15,678 |
| Streaming 20 | 780 | 23,208 |
| CLI 1 | 4 | 12,288 |
| CLI 10 | 700 | 15,206 |
| CLI 20 | 780 | 18,904 |

These are recorder operations across TIDs from one dry execution. Each enabled boundary
costs one thread CPU read, one CPU ID, one monotonic read and, in a working PMU arm, one
group read. Wait counts depend on scheduling. The duration overhead, physical counter
availability, perf permissions and trace format on the i9, sibling overlap and exposure are
all unverified. No physical run, workstation lock, queue change or performance claim.

## Prerequisites and untimed check

Use a clean checkout at the reviewed branch head, Linux x86-64-v3, Python 3.12+, Git, cmp,
GNU coreutils, a linker and Rust 1.99.1. The optional JSON Schema test uses jsonschema.
Run at the repository root. Use a fresh absolute scratch path outside the checkout without
whitespace. Keep the build directory outside any enclosing Cargo workspace. For the dry
path no PMU privilege, perf, machine identity or topology is needed.

```bash
set -euo pipefail
probe=research/stage_probe
scratch=$(mktemp -d)
export TMPDIR="$scratch"
archive="$scratch/upigz-0.1.5.crate"
input="$scratch/wd-256.json.gz"
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$archive"
git fetch -q origin bench-data
git show FETCH_HEAD:wd-256.json.gz > "$input"
printf '%s  %s\n' \
  31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197 "$archive" \
  630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13 "$input" | sha256sum -c -
rustc -vV
cargo fetch --locked
cargo fetch --locked --manifest-path "$probe/Cargo.toml"
cargo test --offline --locked --manifest-path "$probe/Cargo.toml"
python3 -m unittest discover -s "$probe" -v
python3 "$probe/measure.py" --dry "$archive" "$input" "$scratch/dry"
(cd "$scratch/dry" && sha256sum -c SHA256SUMS)
python3 "$probe/export.py" "$scratch/dry" > "$scratch/dry.json"
```

The archive, embedded VCS ID and packaged lock must match. Require 40,095,641 input bytes
and the independent Python gzip result of 268,385,295 bytes, SHA-256
`5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`.
Every arm emits the entire output to a file and passes cmp against those exact reference
bytes before any warmup. Its check records the digest established by equality. CRC-32 and
ISIZE checks remain active in the decoder. Dry checks use synthetic atomic ticks, including
dose boundaries without a delay, disable counter opens and skip scheduler collection and
affinity changes. They exercise the binaries and validate stage coverage and accounting.
A dry export has measurements set to null. Treat the boundary counts as implementation
diagnostics only. The atomic ticks perturb interleaving.

## Only after review, in a separate owner-started workstation window

1. Review the experiment and record its decision rule on #2 before data. Confirm that the
   release queue takes priority and a dedicated interval is available. The runner takes the
   workstation queue.lock nonblocking. Do not wrap this standalone invocation in another
   holder of that lock. Retain failed attempts. No retry to pass.
2. Require the reviewed SHA, a clean checkout and the remote ready tag
   `ready/bench-i9-stage-0-1-5` resolving to that SHA, without a matching hold tag.
   The invocation checks them. A branch push never supplies the signal.
3. Use louis-3xs, physical i9-10900K, family 6 model 165, one socket, 10 cores and 20 logical
   CPUs, affinity 0–19, SMT and no quota. Use taskset, mounted sysfs and cgroup v2, thermal
   sensors and frequency reporting as for release scaling. Use the matching Linux perf tools
   and existing user permissions. Scheduler capture temporarily records system-wide switch
   and wakeup tracepoints in private scratch. Run only where that is authorized. The receipt
   keeps only transitions for participating TIDs, without task names. Do not elevate or
   change system settings. A denied preflight is recorded as missing coverage.
4. Use the inputs and environment above. Allow space for several GB of compressed traces,
   scratch output and optional interval CSV. There are 346 checks and 4,498 planned rows.
   Runtime on the workstation is unknown. Each decode has a 60 s limit. Use an approved
   window long enough for building, checks, recording and offline reduction. The example
   requires a literal SHA from review and a new persistent receipt directory.

```bash
: "${APPROVED_SHA:?supply the reviewed 40-character commit}"
: "${RECEIPT:?supply a new absolute directory outside the checkout}"
test "$(git rev-parse HEAD)" = "$APPROVED_SHA"
git diff --exit-code 73c9285d0a8ca66369c5cbdde96b0be77a0a4f5c HEAD -- \
  "$probe/*.py" "$probe/*.rs" "$probe/src" "$probe/Cargo.toml" "$probe/Cargo.lock" \
  bench/scaling Cargo.lock
python3 "$probe/measure.py" --reviewed-i9 "$APPROVED_SHA" "$archive" "$input" "$RECEIPT"
(cd "$RECEIPT" && sha256sum -c SHA256SUMS)
python3 "$probe/export.py" "$RECEIPT" --intervals "$RECEIPT.intervals.csv.gz" > "$RECEIPT.json"
sha256sum "$RECEIPT/SHA256SUMS" "$RECEIPT.json" "$RECEIPT.intervals.csv.gz"
```

The command repeats the complete exact check with physical masks. During timed rows it
requires success, silent stderr, the decoder's checks and the expected returned length for
every API and instrumented CLI. The untouched CLI has no byte-count channel. Timed stdout
goes to /dev/null. No timed output is rehashed or retained. Verify the unchanged input hash
after checks and collection. Require the full schedule and telemetry, stable governor, no
throttle increment, no quota, all frequencies positive and sampled temperature below 90 °C.
Inspect load, frequency, build, PMU status, A/A and observer effects before using any cell.
A failed command or incomplete manifest means STOP. Discard partial derived files and keep
the original evidence for review. Keep the manifest digest separately with the reviewed SHA.
The local manifest detects corruption and does not authenticate the producer.

## Replay and transfer

Replay with the same code at the receipt head. Preserve the four binaries, identity.json,
lscpu.txt, checks.jsonl, health.jsonl, scheduler.json, samples.jsonl.gz and SHA256SUMS.
Keep derived files outside that directory. The reader rejects reordered, incomplete, extra
or altered files/rows. Each raw key is block, direction, track, thread request, placement and
profile. Trace lines are a call header (dry flag, bytes, process CPU ns), a thread header per
TID (role and availability), then next-stage label, monotonic ns, thread CPU ns, logical
CPU and optional enabled ns, running ns and cumulative counts in identity.event_order.
Member indices in errors start at zero. Scheduler CSV rows split at stage and state transitions
and exclude warmup. An unavailable scheduler yields only a header and explicit coverage gaps.

The JSON implements perf-model-readout/v1. Join by version, source, input hash, contract,
workers, affinity, flags and boundary. Scope keys such as `streaming/10/all/stall` index
machine_observations.stage_measurements and extensions.paired. Use mean_per_call by
role/stage, disjoint wall_partition_ns, process CPU residuals, running_width_ns, sibling_pair_ns
and availability together. For events per decoded MB divide the count by 268.385295.
Separate passes do not describe a single dynamic execution. A stage absent on a route has
no row. Null counter values are unavailable.

After the controls pass, the diagnostic stock triples can be passed to the same six anchor
functions as the [release model](../../docs/scripts/performance_model.py). To inspect this
bridge locally without writing the site or changing any price, run

```bash
PYTHONPATH=docs/scripts python3 - "$RECEIPT.json" <<'PY'
import json, sys, performance_model as model
with open(sys.argv[1]) as f:
    result = json.load(f)
tracks = result["extensions"]["calibration_tracks"]
if tracks is None:
    raise SystemExit("STOP on control precision")
for name in model.ANCHORS:
    print(name, model.anchor(name, tracks))
PY
```

Compare these diagnostic controls to the separately verified 0.1.5 release scaling
receipt `i9-release-0-1-5-v2/20261231T203633Z.tar.gz` at evidence commit
`509f83c0db0d60f2dc3ce58edef5df95eaf90d29`, SHA-256
`21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77`.
The model's release curves remain the calibration reference. The registry's
i9-hardware-counters gap stays open pending reviewed physical evidence.
