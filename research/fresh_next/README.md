# Fresh output successor lab

Run here with Rust 1.99.1 on Linux x86-64-v3. Set CORP (default /tmp/corp).
Extract wd-256.json.gz, binary.tar.gz and source.tar.gz from origin/bench-data
9a76bfde, heldout-docs.tar.gz from origin/research/w5-bench-data e4875289.
Use python3 ../../bench/qual_corpus.py fetch "$CORP" wd-64 then
python3 ../../bench/pay_once_corpus.py make "$CORP". Every screen rechecks both
digests against the #37 plan. The original registration is spent and immutable.

    cargo build --locked --release
    python3 screen.py /tmp/base po,control 3
    python3 summary.py /tmp/base

Each parity row compares the entire output with Python gzip. Measured rows
in fresh children black-box the returned vector and release immediately with
no hash or consumer. CPU and faults cover all threads by getrusage, from
padded input through return and through drop (including one observer read).
Wall life is API plus drop. HWM is process-wide VmHWM including input setup.
Control paths are decoder descriptors, uninstrumented fields zero. Synthetic
alloc/pages/fill are output-only probes, never decode rows. Excess faults use
a nominal 4 KiB page floor, not attribution. Measurements are exploratory.

    python3 work.py /tmp/cuts po wd8 binary

With Valgrind 3.24 on PATH, this measures deterministic single-member cuts
at the first block boundary after 256 or 512 KiB compressed from each start.
wd8 is the first 8 MiB of wd-64 recompressed at gzip level 6. Each separate
parity invocation checks every trailing history against output plus exact
bytes and trailer. Build constructs all token and symbolic histories including
finalization, reusing one worker and slot. Full also resolves, replays into
fresh contiguous output, checks the trailer and drops. Both include startup,
input and cleanup. These are separate whole processes, not additive costs.
Dw counts write references, not bytes. The 32 KiB I/D and 256 KiB last-level
simulation models local pressure only. Actual threaded screens include finder,
front, cancellation, allocation, synchronization and release. They cannot
be replaced by these deterministic kernels. Use the commit of each checkpoint
for its variant names and executable.

For the geometry experiment use

    CUTS=96,128,160,192,224,256,384,512 python3 work.py /tmp/sizes offset wd8 binary
    python3 screen.py /tmp/grid offset@96,offset@128,offset@160,offset@192,offset@224,offset@256,offset 5 wd-64 wd-256 binary heldout-docs

The last arm passes the original caller setting. The 256 setting on binary
is a duplicate and is measured once. Post-N10 telemetry on the single-member
path reports created slots, sum of capacities in the returned pool (bytes),
total committed suffix token bytes with padding, and maximum suffix output
length. Capacity excludes allocator rounding and temporary allocations, and
is distinct from resident memory. Check actual faults separately.

To verify the spent evidence without extracting samples, run
`python3 check37.py /path/to/clone-containing-b506ddfc` from this directory.
