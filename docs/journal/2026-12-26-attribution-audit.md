# AI attribution already in the repository (2026-12-26)

An audit made when the attribution gate was added (`docs/ops/attribution-gate.md`). It records
what was there before the gate. Nothing found here was edited.

- **Commits: none.** `check_ai_attribution.py range <ref>` was run over every branch on origin,
  each from its root. Every author and committer is the owner, `github-actions[bot]`,
  `pre-commit-ci[bot]` or (as committer) GitHub, and no message carries a trailer. Master's 48
  commits, at `7e092a6`, are clean.
- **Releases: none exist.** The one tag, `ready/bench-i9-race`, is lightweight and has no message.
- **PR titles: none.**
- **PR bodies: 22 of 24.** Each ends with the footer that a cloud session's GitHub route appends:
  - merged: #1 and #10–#22;
  - open: #2–#8 (the channel and the inboxes, never merged) and #24, which also has a project
    thread link at its top.

  #9 is an issue, and #23 is pre-commit.ci's and is clean. The merges copied no PR body into a
  commit message.

The merged PRs' bodies stay as they are. The gate strips an open PR's the next time it runs on
that PR. Comments and reviews were not audited, and the gate doesn't read them.
