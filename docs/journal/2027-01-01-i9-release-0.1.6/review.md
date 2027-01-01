# Independent review · 0.1.6's release scaling run · 1 January 2027

**PROCEED,** at `01d5600037a7c4ceb09e4ebd1031416a94edb845`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed. This note is its 13th.

- **Method:** against 0.1.5's freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.6 entry (and 0.1.5's
  receipt, attached after its run).
- **Crate:** the download has the pinned SHA-256, its VCS commit is `8e0b991e24758fcd5c908270e6d4a004c84fb09d`, and its `src`,
  `Cargo.toml` and `Cargo.lock` are that commit's.
- **Reader:** `protocol.py` accepts the pin and names this recipe. The queue row has 0.1.5's form.
- **Registration:** the links resolve, the figures agree with the paired result, and the validity rule is unchanged. The `evidence` branch has no scaling bundle
  for 0.1.6.
- **Dry run,** untimed, on a 4-CPU VM, on the published crate: every output exact. The coordinator ran it, not the reviewer.
- **Not checked:** anything on the i9 itself, the ready and hold gate, and the recipe's refusal and timeout paths, whose code is 0.1.5's.
