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
