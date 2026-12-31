# Independent review · 0.1.5's release scaling run · 31 December 2026

**PROCEED,** at `5e20ef5ded6a11e2185aa3a9cd67c63e26d25ee1`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed, but for two roundings in the registration, below. This note is its 13th.

- **Method:** against 0.1.4's v2 freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.5 entry (and 0.1.4's
  receipt, attached after its run). The recipe's shared body is the one that 0.1.4 ran.
- **Crate:** the download has the pinned SHA-256, its VCS commit is `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`, and its `src`,
  `Cargo.toml` and `Cargo.lock` are that commit's.
- **Reader:** `protocol.py` accepts the pin and names this recipe. The site lists 0.1.5 as awaiting measurements, and still replays the five earlier receipts.
- **Registration:** every link and figure checked. The expected 10-thread streaming and 20-thread command figures now read 9.6 and 6.3, not 9.5 and 6.4, as the
  re-run has them. They are expectations and touch no rule. The `evidence` branch has no scaling bundle for 0.1.5.
- **Dry run,** untimed, on a 4-CPU VM, at the reviewed commit: every output exact. The coordinator ran it, not the reviewer.
- **Not checked:** anything on the i9 itself, the ready and hold gate, and the recipe's refusal and timeout paths, whose code is 0.1.4's.
