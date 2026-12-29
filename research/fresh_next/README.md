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

The N12 candidate is `next`. Its standalone parity and lifetime reproduction is

    cargo test --locked --release --lib --test parity
    python3 wrap.py /tmp/wrap.gz
    WRAP_GZ=/tmp/wrap.gz cargo test --locked --release --test wrap -- --ignored --nocapture
    python3 screen.py /tmp/next next,po,control 7
    CUTS=160,192,256,512 python3 work.py /tmp/next/cuts next,po wd8 binary heldout-docs

Run the opt-in wrap test alone on a 64-bit machine with at least 12 GiB
free. It checks all 4,294,967,419 output bytes and exercises a real
modulo-2^32 trailer. The ordinary suite covers corrupt headers and trailers,
malformed codes, empty and mixed members, history isolation, fake starts,
BGZF, high expansion, overflow and forced cyclic wraps. No allocations
are assumed to succeed beyond the host address space or available memory.

    python3 whole.py /tmp/whole

The JSON per arm contains separate exact, strace and observed (Cachegrind)
records and process totals, including input setup. Only use the exact row
for parity. Never use times from any of these instrumented rows. The model
uses a 20 MiB LL. Thread interleaving changes under instrumentation. Inspect
front and chunks before interpreting any comparison. W3 reports neither.
The single common mremap before workers tracks input buffer growth.

For the chosen N16 build use 11 repetitions instead of 7 and direct the
screen, whole and cuts to data/final in a fresh output tree. Run
`python3 review_data.py` against the retained tree to verify completeness,
parity, candidate routing and deterministic token equality. In summary.txt
a star marks a PO front that differs from its first native measurement.
Omit those instrumented PO contrasts. The native faults and HWM are from
separate uninstrumented children. N16 D/J child builds also ran during
part of the process simulation. No elapsed values from simulation are used.

    python3 -I differential.py /tmp/generated

The N21 supplemental screen uses the N16 release child. It checks 512
generated streams (1,984 members) against both known plaintext and Python
gzip, including optional fields, stored, dynamic and fixed Huffman,
flush transitions, fake embedded members and long header fields. It also
checks CRC, size and truncation failures. Only an explicit decoder error
at the CLI's Result unwrap counts as rejection. The pinned compiler,
Python, zlib, binary and seeds are in data/final and data/differential.
The project uses the existing strict zlib-compatible dynamic-header limits.

    cargo build --locked --release --bin census
    python3 retention.py /tmp/retention

For each exact cut, census.rs records ten literal-run bins (0 to 7, 8 or
more, literal-only), log2 bins of length minus three with zero separate,
and how many commands fit a 24-bit encoding. Candidate format columns
are in meta.json order (distance bits, length bits), leaving the remaining
bits for literal count with all ones reserved for an escape. The estimate
uses three bytes plus a further four on escape. The last column instead
assumes saving one byte on each zero-literal command with no overhead.
