# Correctness of selected fresh decoder d7a5afc

[Selected source](https://github.com/lmmx/upigz/commit/d7a5afcce620a784a946c14179aed18adc0e7c2d)
and [independent adversarial review](independent/SELECTED.md). Two suites
of 25 tests passed. The first used 1,000 generated cases (318 valid, 667
rejected, 15 skipped by the oracle's plain-header filter). The second used
500 with debug assertions and overflow checks (170 valid, 324 rejected,
6 skipped). Seeds were 1 and 2911. Panic text from the fault-injection
tests is expected. The smoke test in the root project is a separate
check of the original decoders. It covered 99 block starts in 50 streams.

The sorted warning codes and messages of both all-target Clippy runs
match, 22 each. The root release build has its own pre-existing warnings.
The baseline compilation tree, command JSON and build products are
omitted. Run from this checkout with the pinned cached inputs as in
bench/fresh_climb/README.md.

    bash bench/fresh_climb/verify.sh NEW_ABSOLUTE_DIR
    python3 bench/fresh_climb/parity.py OTHER_NEW_DIR d7a5afc EXTRA_INPUT_DIR

Whole-output comparison on nine gzip inputs in thread order 20, 4, 10.
Both selected and fb898e1, each API in turn, agree byte for byte with
gzip and match one another's full per-API stats. There are 108 successful
decodes. Each row gives the matching stats for fresh then streaming.
The extra pins are in parity/extra.json. There are no streaming prices.

Verify the additional independent record with
`(cd independent && sha256sum -c SHA256SUMS)`. Those tests and the
two intentionally modified worker-limit simulations live separately
from the timed builds. No workstation decision is made here.
