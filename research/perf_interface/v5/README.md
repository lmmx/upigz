# CFAR v5 calibration and replay

The [evaluation plan](../V5_PROTOCOL.md) precedes this work. All commands below run from
`research/perf_interface`. They use local Git objects, a disposable build directory and
a Linux x86-64 analysis VM. No workstation recipe or submission is involved.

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
python3 -m v5.build "$CFAR_PROBES"
python3 -m unittest v5.test_observe -v
python3 -m v5.calibrate "$CFAR_PROBES" "$CFAR_CORPORA" /tmp/cfar-calibration
```

The last command targets the recorded VM configuration. Set `--solo-cpu`,
`--other-cpu` and `--controls` to available affinity indices on a different *analysis VM*.
Exact run times and executable hashes (including debug paths) will vary. The committed
samples are the input to the frozen price calculation.

* Three original training inputs use source and binary material. The two Wikidata
  training prefixes are deliberately absent. The older training and registration
  archives can share source language or project material. Hash separation alone
  does not imply statistical independence.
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
