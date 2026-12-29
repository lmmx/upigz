# Fresh contiguous output research

**Selected for structural work only** — N38
[`dcee5fd`](https://github.com/lmmx/upigz/commit/dcee5fd8ca43ff7ae0cde6ef472a18a648b40b25).
[Read the i9 handoff](HANDOFF.md) and [all 26 local comparisons](data/chosen/report.md).
The old #37 attempt remains **INVALID (MACHINERY)** and spent. The
[research protocol](qualification/PROTOCOL.md) is on hold. No script
here submits an experiment or edits the workstation queue.

Draft 6 preserves the 22 original panels and four new PO controls.
The [cost review](qualification/DECISION.md) explains the 24 balanced
units, 35,424 timed positions and all 104 copy checks. The
[restart review](qualification/REVIEW.md) identifies the limits of the
offline evidence. Draft 5 is retained at [50c7d4e](https://github.com/lmmx/upigz/commit/50c7d4e791c9fcb204207d86dd32ba6860a21401).
Its [receipt chain](data/receipts-v5/) and [preflight](data/dry-v5/)
are checked against that commit.

## Verify the retained results

Start here in a full Git checkout of the research branch, with Python
3.12 on Linux. The standard audit needs no corpus, compiler, network
or workstation. It checks the historical trees and manifest, applies
all retained patches to their actual bases in temporary directories,
and recomputes the final tables, pair summaries, census, qualification
plan and preflight checks. It never executes a measured decoder.

    python3 -I qualification/verify.py

The audit also checks the [review manifest](qualification/review_manifest.json).
For that check alone, run `python3 -I qualification/seal.py`. It binds
the exact bytes of the tracked lab files, excluding the manifest itself,
to the selected source and plan. Use the Git commit as the reference.
It excludes untracked files, the journal and build products. This is a
reproduction aid. A workstation would need a separately trusted pin.

`--deep` also rebuilds the synthetic export, replays file interruption
snapshots, challenges both witnesses, runs the review tests and repeats
the prospective simulation with NumPy 2.3.5. The following optional
checks each take a local directory. Use full checkouts with the indicated
commits. Nothing is fetched by the audit.

    python3 -I qualification/verify.py --deep \
        --mibz2 /path/to/mibz2 --evidence /path/to/evidence-checkout \
        --corpus "$CORP"

The mibz2 pin is `cb1d3f1b`. The original evidence commit is `b506ddfc`.
Its audit checks the sealed archive by SHA-256 and member names only.
`--binaries` additionally requires the exact local binaries recorded for
this checkout, including target/preflight/D and J. File hashes can vary
with build paths. The numerical work records are tied to their own builds.

## Verify a separate build

[Clean clone](data/rebuild/clone.log) of the N42 handoff at
`425735463678fe6dfbd0bf342fc41b3b71e78b04` passed the audit and
rejected an extra newline in a temporary copy of the native file. With
a new target directory and a different checkout path, the [rebuilt
measurements](data/rebuild/comparison.json) check 60 exact calls, the
16 primary constructor and complete profiles and 156 untimed D/J
preflights. This separate run has its own binary hashes. Reproduce
using the current [script](qualification/rebuild.sh) at an absolute
path, with `CORP` exported, and with the crate dependencies cached.
Use an empty destination outside the checkout.

    lab=$PWD
    tmp=$(mktemp -d)
    git clone --no-hardlinks --local --single-branch -b research/fresh-output-pay-once ../.. "$tmp/repo"
    git -C "$tmp/repo" checkout --detach 425735463678fe6dfbd0bf342fc41b3b71e78b04
    (cd "$tmp/repo/research/fresh_next" && bash "$lab/qualification/rebuild.sh" "$tmp/records")
    python3 -I qualification/replicate.py "$tmp/records"

Use `python3 -I qualification/replicate.py` to recompute the retained
comparison. The N43 records include the complete raw setup and
profiles. The D/J build and preflight overlapped the simulations.
No native elapsed values are used. The script serializes both steps.

Two [cold builds](data/cold/) used empty targets at the original
absolute checkout path. With the same compiler and dependencies they
reproduce all selected executable hashes and both layout counts.
`bash qualification/cold.sh /tmp/new-empty-targets` repeats that local
test. A different absolute checkout path can fail this byte-identity
test even when all decoded bytes and structural conclusions reproduce.
[Path remapping](data/remap/) alone failed the build identity check.
See `python3 -I qualification/check_builds.py` for both outcomes.

## Reproduce the selected local screen

Use Rust 1.99.1, x86-64-v3, 4 KiB pages, Linux, strace, Python 3.12,
zlib 1.3.2 and Valgrind 3.24. The wrap check needs a 64-bit host with
at least 12 GiB free. Keep other work off the host for the native phase.
Choose fresh paths. The following commands assume both data commits are
available locally.

    export CORP=$(mktemp -d)
    for file in wd-256.json.gz binary.tar.gz source.tar.gz; do
        git show "9a76bfdeeed84de68fa05a8dd64de30a084acd74:$file" >"$CORP/$file"
    done
    git show e4875289d69f1dace3f9d8d820a028c2993c0756:heldout-docs.tar.gz >"$CORP/heldout-docs.tar.gz"
    python3 ../../bench/qual_corpus.py fetch "$CORP" wd-64
    python3 ../../bench/pay_once_corpus.py make "$CORP"
    scratch=$(mktemp -d)
    python3 wrap.py "$scratch/wrap.gz"
    bash measure.sh "$scratch/screen" "$scratch/wrap.gz"
    bash qualification/build.sh
    python3 -I qualification/dry.py target/preflight "$CORP" "$scratch/dry"

The [selected records](data/chosen/) use the N38 decoder. N16 is
[data/final](data/final/) and N26 is [data/successor](data/successor/).
Those directories belong to earlier builds. Current synthetic fixtures
are in [data/receipts](data/receipts/) and carry no timing information
about the i9. The [journal](../../docs/journal/2026-12-29-fresh-next.md)
identifies each experiment's build and decision.

## Individual tools and earlier experiments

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

## Historical N26 screen

Use a clean checkout of the research branch with the candidate Rust sources
at a6a0cd47d907f11f2c270b36da2b3a0a7a2c7edb. The historical directory
`data/final` belongs to N16. The N26 build and the following complete
screen are in `data/successor`. Use an empty output path.

    cargo build --locked --release
    cargo test --locked --release
    cargo test --locked --lib --test held --test parity --test wrap
    python3 screen.py /tmp/selected next,po,control 15
    python3 summary.py /tmp/selected
    CUTS=160,192,256,512 python3 work.py /tmp/selected/cuts next,po wd8 wd-64 wd-256 binary heldout-docs
    python3 whole.py /tmp/selected/whole
    python3 whole.py /tmp/selected/repeat-1
    python3 whole.py /tmp/selected/repeat-2
    python3 differential.py /tmp/selected/differential 1024 /tmp/selected/meta.json
    python3 selected.py /tmp/selected

Run the large wrap test separately as above. From the retained evidence,
`python3 selected.py data/successor | diff - data/successor/summary.txt` and
`python3 comparisons.py data/successor | diff - data/successor/comparisons.json` verify
the structural summary and the individual comparison records. Each profile
checks every simulated, traced, native and exact invocation against its
route signature when available. PO profiles whose front or chunk count
changed are excluded. W3 only exposes its requested descriptor. No hash,
reference load, output walk or file write is inside a local measured lifetime.

The scope of a cut changed in N22. The original worker materializes a
separate symbolic window, while the successor keeps its ring until
commit. The exact invocation checks the live suffix against plaintext
at every boundary. The measured build ends with a retained builder and
tokens. The full invocation also resolves, replays, combines checksums
and releases all storage. Both verify identical token volume, length and
cut count. Do not subtract one process total from another to price a stage.

For adjacent builds `python3 paired.py /tmp/paired old=/path/to/old new=/path/to/new`
checks both first, then runs ten balanced pairs per target and transfer
cell. Save each binary before changing the source. The arm in both
executables is called next, with the separate build key and SHA-256
identifying the implementation. Run `python3 paired.py data/reserve/pairs`
to re-read N26. Absolute binary hashes can depend on checkout and build
environment. Each comparison records its own pins.

    python3 -I overlaps.py /tmp/overlap-check
    python3 -I overlaps.py data/overlaps --verify

N34 constructs all 256 legal lengths at each of 32,768 distances using
fixed codes, with stored separators and zero to two literals before each
match. Two odd multipliers permute these power-of-two ranges. The scalar
generator repeats the referenced substring for self-overlap and checks
the entire plaintext with Python gzip. The direct front must stop before
any test pair at both thread counts. The cuts child separately replays
the tokens and checks the live history at every deterministic boundary.
These are parity tests, without usable timing. Pair coverage does not
exhaust possible bit patterns, histories, scheduling or corruption.

    python3 frontier.py data/compact/control data/compact/cuts
    python3 frontier.py data/compact/control data/lanes/cuts

Each compares 18 profiles in the same build directory, requiring equal
payloads, cuts, capacities and exact output. Gzipped patches in compact
and lanes apply independently at the repository root at a6a0cd4.

## N49 interval replay against the final constructor

The [paired screen](data/modern/summary.json) compares N38 with a
version that keeps only verified bit bounds, output size and the final
flag in each slot. Both use the same history, split and ownership code.
The patch includes the overlap test's one change in accounting. A
nonempty suffix must have positive decoded size and **zero** stored
tokens. All output, history, continuation, route and CRC checks remain.
The original [N3 screen](data/again/) used a different constructor.

Use `python3 modern.py` to recheck the retained records. To repeat the
experiment, prepare CORP and the wrap input as above. Start from this
directory with an offline Cargo cache and an empty temporary directory.
Keep the paired step separate from instrumentation. Run the wrap test
alone. The two builds use the same absolute location within the clone.

    lab=$PWD
    tmp=$(mktemp -d)
    out=$tmp/results
    mkdir "$out"
    git clone --no-hardlinks --local --single-branch -b research/fresh-output-pay-once ../.. "$tmp/repo"
    cd "$tmp/repo/research/fresh_next"
    cargo build --locked --offline --release --bin fresh_next --bin cuts
    cp target/release/fresh_next "$tmp/reference"
    sha256sum target/release/{fresh_next,cuts} >"$out/base.sha256"
    CUTS=160,192 python3 work.py "$out/control" next wd8 wd-64 wd-256 binary heldout-docs
    gzip -dc "$lab/data/modern/interval.patch.gz" | git -C ../.. apply -
    cargo build --locked --offline --release --bin fresh_next --bin cuts
    cp target/release/fresh_next "$tmp/prototype"
    sha256sum target/release/{fresh_next,cuts} >"$out/arm.sha256"
    cargo test --locked --offline --release
    sha256sum -c "$out/arm.sha256"
    python3 paired.py "$out/lifetime" "n38=$tmp/reference" "n49=$tmp/prototype"
    CUTS=160,192 python3 work.py "$out/interval" next wd8 wd-64 wd-256 binary heldout-docs
    python3 screen.py "$out/exact" next 0
    python3 -I differential.py "$out/exact/differential" 1024 "$out/exact/meta.json"
    python3 -I overlaps.py "$out/overlaps"
    WRAP_GZ="$scratch/wrap.gz" cargo test --locked --offline --release --test wrap -- --ignored --nocapture >"$out/wrap.log" 2>&1
    cd "$lab"
    python3 modern.py "$out"

A change in the observed route relative to N38 blocks the summary.
The local native diagnostic compares medians of each set of ten calls,
with adjacent pairs in reversed order. Report total faults as well as
the nominal floor subtraction in [native.txt](data/modern/native.txt).
The deterministic cut profiles match the compressed digest, size and
cut count. In contrast to the selected PO comparison the token volume
necessarily differs. Reject N49 on total instructions, conditional
misses and CPU. Keep its lower faults as evidence of the memory tradeoff.
