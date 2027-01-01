# Which branch of pass 1 is guessed wrongly

Scratch copies of 0.1.7, never part of `src/`. Results and rules: [the journal](../../../docs/journal/2027-01-01-timing-model/README.md).

- `make.py count`: a copy that puts pass 1's data-dependent branches through the fixed predictor in `sim.rs`. `count.rs` prints the misses by branch.
- `make.py probe`: a copy with a second pass 1 that has no literal-or-match test (`no_test.rs`). `time.rs` checks that both give the same tokens and window, and times them in pairs. Closed: slower.
- `price.py`: what either is worth on the i9, from the counters in its `i9-timing` bundle.
