# The attribution gate

`.github/workflows/no-ai-attribution.yml` fails a pull request, or a push to master, that carries
AI attribution. It enforces CLAUDE.md's attribution rule (RULES E4). It is adapted from
lmmx/mibz2's check of the same name, at mibz2 `d870a2a5`.

## What it checks

| | every commit introduced | title and body |
|---|---|---|
| a PR (opened, synchronize, reopened, edited) | `base..head` | read live from the API |
| a push to master | `before..after`, a merge's second parent included | – |

- **Text:** AI co-author trailers, session trailers and links, and "Generated with/by" lines, on
  any line of the message. The pattern is `PATTERN` in `.github/strip_ai_footer.py`. A co-author
  who is a person passes.
- **Skip instructions:** a commit message or PR title with `[skip ci]` or the like fails, since
  GitHub would skip this check for it. (`[pre-commit.ci skip]` is not one, and passes.)
- **Identities:** the author and committer of each commit.
  - On a branch of this repository, only the owner's identities, `github-actions[bot]` and
    `pre-commit-ci[bot]` pass, with `GitHub` as a committer for its own merges and web edits.
  - On a fork's PR, and on master once one is merged, any identity passes but an AI tool's.
- **Unreadable is a failure:** an API error, a missing commit, a shallow clone or an empty range
  fails the job.

A PR is checked with its base's copy of the scripts, so it can't relax the check it has to pass.
The workflow file itself is the PR's own, as for any `pull_request` workflow. A PR that changes
it is held by `.github/test_ai_attribution.py` (in the Test workflow), and by its review.

## The PR footer

A cloud session's GitHub route appends a footer to every PR body it writes. As in mibz2, the job
removes it from the live body, then checks. The title is never edited. On a fork's PR the token is
read-only: remove the footer by hand.

## The merge message

GitHub composes it from the PR's title and commits, which the check has read, and never from the
body (the repository's settings). A message passed by hand isn't checked until it is on master,
so check it first:

```bash
printf '%s\n\n%s\n' "$TITLE" "$MESSAGE" | python3 .github/check_ai_attribution.py message
```

## Making it a required check (needs Louis)

**Not applied.** No rule of this repository authorises an agent to change its settings, and Louis
declined branch protection for mibz2 on 1 December 2026. `attribution-ruleset.json` is much
narrower than that proposal. It requires one check, `no-ai-attribution` from GitHub Actions (app
15368), on master:

- **No bypass,** for administrators either. Nothing in this repository pushes to master except a
  merge.
- **A direct push to master is refused** unless its head already passed the check on a PR.
- **Being up to date with master isn't required,** so no PR needs a rebase for it.
- **No reviews, merge methods or other checks are required,** and no other branch or tag is
  affected.
- **A release that pushes its own commit to master** (mibz2's Deploy Release does) would be
  refused. When upigz gets one, it opens a PR, or the ruleset gains a bypass for it.

Apply it once the workflow is on master. An open PR needs a new run after that (a push or an
edit) before it can merge.

```bash
gh api -X POST repos/lmmx/upigz/rulesets --input docs/ops/attribution-ruleset.json
gh api repos/lmmx/upigz/rules/branches/master    # lists the required check
gh api -X DELETE repos/lmmx/upigz/rulesets/<id>  # withdraws it
```
