# Measuring the cost of an owned gzip result

This directory is a VM experiment against published upigz 0.1.5.
See [the results](RESULTS.md) for the decision. The tree outside the experiment remains at the release. [FREEZE.md](FREEZE.md)
records the budget and decision before the trial. The only experimental library
edit is [overlap.patch](overlap.patch). It applies to src/decode/fresh.rs
and produces Git blob 36b62df3bc72b00300f8f3668c8762c061fddf5e.
The patch is for replay only.

## Inspect the archived measurements

Run from the checkout root with Python 3.12. No extra Python packages are needed.

```sh
B=research/owned-output
python3 "$B/verify.py"
python3 "$B/summary.py" price
python3 "$B/analyze.py" pages contract ownership maps
python3 "$B/analyze.py" screen control guards
python3 "$B/analyze.py" memory confirm
```

## Repeat

Use a disposable Linux checkout with the tag v0.1.5 fetched. The environment
is in [data/host.txt](data/host.txt). The run needs Rust 1.99.1, GCC, Cargo,
Git, curl, GNU patch, tar, gzip, cmp and Python. Run the batches serially.
The shell driver writes new data below target/owned/reproduction. For the
optional syscall census set TRACE=1 where strace may trace child processes.
Tight limits deliberately exercise refusal paths. Disable core files.

```sh
ulimit -c 0
bash research/owned-output/reproduce.sh
```

The script checks the published .crate digest and compares unpacked source
and lock. bench/ci_corpus.py needs either the repository's dated Wikimedia
range or the matching cached corpus/wd-256.json. If that dump expires,
supply the gzip and raw files matching data/inputs.json. For Silesia it
uses the release tar recipe or cached corpus/silesia/silesia.tar and
corpus/silesia.tar.gz. inputs.py and growth.py record raw size, SHA-256,
gzip size, SHA-256 and ordered uncompressed member sizes. gzip -6 -n
compresses the derived members separately. No timing includes downloading,
derivation or input loading. The raw corpora are not in Git.

For a short reproduction of the capacity failure, prepare the two corpora,
run inputs.py, growth.py and build.py stockD overlapD from the repository
root using the paths above, then use the following commands.

```sh
T=target/owned
for exe in stockD overlapD; do
    "$T/$exe" "$T/growth.gz" 4 fresh cold
    (ulimit -v 557056 && "$T/$exe" "$T/growth.gz" 4 fresh check > "$T/check") &&
        cmp "$T/check" "$T/growth"
done
```

Capacity is the portable observation for these particular Rust builds.
The exact address-space threshold is host and allocator dependent. Compare
a sweep, since thread arenas can consume much more virtual than resident
memory. No allocator configuration or page policy is set by this experiment.

## Reading the data

* D uses x86-64-v3, fat LTO and one codegen unit throughout. J adds the
  32-byte JCC/fused/jump alignment controls from bench/qual_0_1_5/build.sh
  to both library and caller. build.py extracts the fixed base in target/
  and asserts replacement sites and the patched blob. The API caller and
  process counters come from bench/qual_0_1_4_v2. data/hashes,
  data/candidate-hashes and data/control-hashes record executable SHA-256s.
  Paths can affect a rebuild's binary hash.
* Each JSONL line is one fresh process unless comparing errors. In timed
  runs ns is the public call, incl_ns includes dropping the returned Vec,
  cpu_ns sums process CPU during the call and faults counts minor faults
  over the same call. The drop delta includes two counter reads. VmHWM
  and VmPeak are process high-water readings in KiB. retained_kib is
  measured after output drop with scratch live, final_kib after decoder
  teardown. capacity is bytes. An exact row requires successful cmp of
  the full returned bytes. Checks run separately before timing. The stock
  stream control uses stdout to /dev/null, with full byte checks separately.
* price uses the diagnostic build. alloc gives elapsed ns, bounded hint
  and initial length. Each stitch gives buffer count, payload bytes,
  capacity before and after, pointer change flag, reserve ns, aggregate
  extend ns and aggregate spill drop ns. A pointer change can be a remap.
  Copy time includes writing new destination pages. An absent stitch means
  zero spill assembly. prep gives allocation and total preparation ns
  **outside** the call. oracle supplies the true total plus 323 bytes,
  resident also writes every page before decode. Neither is an API result.
  The diagnostic logs add overhead and are excluded from candidate timings.
* ownership repeats the contrast with the same supplied vector length on
  both sides. account.c records user and system CPU in microseconds at the
  existing minflt reads. pages.txt columns are bytes, threads, then ns for
  allocation, sparse first and second writes, resident zero fill, resident
  hot-source copy and drop. Each write phase includes its own worker scope.
  These are standalone prices. They cannot be added to decoder wall time.
* screen holds the frozen alternating pairs. guards is the remaining
  size, worker and layout matrix with two pairs per cell for smoke testing.
  contract is exact stock on Wikidata. control runs identical stock twice
  and toggles assembly inside one patched binary. The off switch only
  suppresses early assembly on a whole spill. It is a code-layout diagnostic.
  Each speed ratio is exp(mean(log(stock time / trial time))) with a
  two-sided Student interval on paired logs where shown. Above one favors
  the trial. CPU ratios use the same orientation. RSS and capacity are
  separate medians. Small samples, many comparisons, VM contention and
  correlated slowdowns preclude qualification.
* memory and confirm use per-process RLIMIT_AS in MiB. A successful
  constrained run must pass cmp. Return code 2 carries the exact Debug
  error, negative codes denote signals. The first sweep includes limits
  too low for either arm. The second repeats the 544 MiB case and budgets
  an additional 64 MiB per helper as an arena allowance on other cells.
  errors compares malformed inputs without a memory limit.
* maps is untimed. Each event records thread-log index, syscall, sizes
  in bytes, failure flag, remap motion flag and writable mmap flag.
  Anonymous maps, remaps and unmaps >=1 MiB include unrelated allocations.
  Thread logs are grouped, without global ordering. The pointer move flag
  alone cannot measure bytes copied.
