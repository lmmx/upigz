# Independent review · 0.1.8's release scaling run · 1 January 2027

**PROCEED,** by a separate read-only reviewer that wrote none of it, at `fdfa4fe5680f7e58564e988526c369e46715b4a9`. One sentence of the registration was then corrected, as the review asked: it named a 19-thread point, which the grid
doesn't have. The freeze's first 12 lines at `4c0ef413cc259e2fc3bf0f72528aa211fde77229` are what was approved. This note is its 13th.

- **Method:** against 0.1.7's freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.8 entry (and 0.1.7's
  receipt, attached after its run).
- **Crate:** the download has the pinned SHA-256, its VCS commit is `771b949255c78062b9922a73ab70ab5a2f4e5115`, and its `src`,
  `Cargo.toml` and `Cargo.lock` are that commit's.
- **Reader:** `protocol.py` accepts the pin and names this recipe. The site's reader and its 12 tests accept 0.1.8 without a receipt. The queue
  row has 0.1.7's form.
- **Registration:** its local links resolve, its percentages agree with the paired result, and the validity rule is unchanged. The `evidence`
  branch has no scaling bundle for 0.1.8.
- **Dry run,** untimed, on a 4-CPU VM, on the published crate: every output exact, once by the author and once by the reviewer.
- **Not checked:** anything on the i9 itself, the ready and hold gate, and the refusal and timeout paths, whose code is 0.1.7's.
