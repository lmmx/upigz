# Independent review · 0.1.7's release scaling run · 1 January 2027

**PROCEED,** at `3eaa4bdfb5c44a04fe4f204f8a9dd44b3937357e`, by a separate read-only reviewer that wrote none of it. The freeze's
first 12 lines are what was reviewed. This note is its 13th.

- **Method:** against 0.1.6's freeze, only `.just/bench.just` and `series.json` differ, each by its 0.1.7 entry (and 0.1.6's
  receipt, attached after its run).
- **Crate:** the download has the pinned SHA-256, its VCS commit is `90a6b95eb83d0e5fb7a8ff5d7433deb61f80329e`, and its `src`,
  `Cargo.toml` and `Cargo.lock` are that commit's.
- **Reader:** `protocol.py` accepts the pin and names this recipe. The site's reader shows 0.1.7 as awaiting measurements. The queue row
  has 0.1.6's form.
- **Registration:** the links resolve, the figures agree with the paired result, and the validity rule is unchanged. "Its own settings" means the
  crate's release profile with `-C target-cpu=x86-64-v3`, which `build.sh` sets. The `evidence` branch has no scaling bundle for 0.1.7.
- **Dry run,** untimed, on a 4-CPU VM, on the published crate: every output exact, once by the author and once by the reviewer.
- **Not checked:** anything on the i9 itself, the ready and hold gate, and the recipe's refusal and timeout paths, whose code is 0.1.6's.
