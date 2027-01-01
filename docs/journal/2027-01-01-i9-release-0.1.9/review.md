# Independent review · 0.1.9's release scaling run · 1 January 2027

**PROCEED,** by a separate read-only reviewer that wrote none of it, at `b5f7898cbe2c3a6b6baf4df36a21ac662a89c638`. Nothing had to change. The freeze's first 12 lines at that commit are what was approved.
This note is its 13th.

- **Method:** against 0.1.8's freeze, only `.just/bench.just`, `series.json` and the registration differ. `series.json` differs from the one 0.1.8 froze only by 0.1.8's receipt,
  whose digest matches the archive, and 0.1.9's entry.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `05d03b44266b00f9ff3cc443a0b7b879f811a856`, and its `src`,
  `Cargo.toml` and `Cargo.lock` are that commit's.
- **Registration:** its local links resolve, and its three ranges agree with the `wd-256` cells of the paired result in the crate's own build. The time given for 0.1.8's attempt is right.
- **Queue:** the row has 0.1.8's form. The `evidence` branch has no scaling bundle for 0.1.9, and no ready or hold tag exists for it.
- **Dry run,** untimed, on a 4-CPU VM, on the published crate: every output exact, once by the author, who called `bench/scaling/run.py` directly, and once by the reviewer, through the `just` recipe. The site reader's
  12 tests pass.
- **Not checked:** anything on the i9 itself, the ready and hold gate, and the refusal and timeout paths, whose code is 0.1.8's.
