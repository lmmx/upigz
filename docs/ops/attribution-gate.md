# The attribution gate

No commit reaches master, and no pull request merges, carrying AI attribution (CLAUDE.md; RULES
E4). The verdict is the commit status **`no-ai-attribution`**. It is adapted from lmmx/mibz2's
check of the same name, at mibz2 `d870a2a5`.

**Not enforced yet.** Until the ruleset below is applied, the gate reports and blocks nothing.

## How the verdict is made

1. `.github/workflows/attribution-request.yml` runs when a PR is opened, pushed to, reopened or
   edited, and when a commit is pushed to `direct/**`. It decides nothing.
2. GitHub then starts `.github/workflows/no-ai-attribution.yml`, always from **master's** copy
   (`workflow_run`). It checks out master's scripts, fetches the commit as data, judges it, and
   posts the status on it. Nothing of the PR's is checked out or run.

So a PR that edits, breaks or deletes the gate changes nothing about its own verdict. If it stops
the first workflow from asking, there is no status, and a missing required status blocks.

`pull_request_target` would do this in one workflow. It isn't used because GitHub has blocked it
by default in public repositories since 2 December 2026.

## What it judges

- **Every commit the head would bring to master** (`origin/master..head`), whatever branch the PR
  targets: author, committer and the whole message.
- **Every open PR at that commit:** its title and body, read live. A footer that an integration
  appended to the body is stripped first, as in mibz2. The title is never edited.
- **Text:** AI co-author trailers, session trailers and links, and "Generated with/by" lines
  (`PATTERN` in `.github/strip_ai_footer.py`). A co-author who is a person passes. So does
  `[pre-commit.ci skip]`, but `[skip ci]` and its like fail, since they would stop the workflows.
- **Identities:** on this repository's branches, only the owner's, `github-actions[bot]`'s and
  `pre-commit-ci[bot]`'s, with `GitHub` as the committer of its own merges and web edits. On a
  fork's PR, any but an AI tool's.
- **The gate itself:** a change to its two workflows or two scripts fails, and so does another
  workflow that names the status.
- **Unreadable is a failure:** an API error, a missing commit, a shallow clone, an empty range.

After a push to master, the same workflow judges everything the push introduced
(`before..after`), as a record.

## Without a PR: journal and release commits

A required status applies to direct pushes too, so a plain `git push origin master` of a new
commit will be refused. The commit has to be judged first, and that needs no PR:

```bash
just push-direct
```

It pushes HEAD to `direct/<commit>`, waits for the verdict, moves master to that same commit
(never forced), and deletes the branch.

- **Documentation:** `docs/journal/`, `docs/site/` and `docs/JOURNAL.md`. Anything else needs a
  PR.
- **Releases:** commits by `github-actions[bot]` that change only `Cargo.toml`, `Cargo.lock` and
  `CHANGELOG.md`. upigz has no release workflow yet. When mibz2's is brought over, its last step,
  `git push origin HEAD:refs/heads/master`, becomes `bash scripts/push_direct.sh`, with
  `actions: write` and `statuses: read` added to its permissions and `GH_TOKEN` set. Tags are not
  affected.
- **If master moved meanwhile,** the push is refused and nothing is lost: rebase, and run it
  again.
- **An edit made on github.com straight to master** will be refused. Choose "create a new branch"
  there.

## The merge message

GitHub composes it from the PR's title and commits, which have been judged, and not from the body
(the repository's settings). A message passed by hand is judged only once it is on master, so
check it first:

```bash
printf '%s\n\n%s\n' "$TITLE" "$MESSAGE" | python3 .github/check_ai_attribution.py message
```

## Changing the gate

A PR that changes it can't pass, by design. Louis sets the ruleset's enforcement to `disabled`,
the PR merges after its review, and he sets it back to `active`.

## The ruleset (needs Louis)

`attribution-ruleset.json` requires one status, `no-ai-attribution`, posted by GitHub Actions
(app 15368), on master. No one bypasses it, administrators included, since the agents work under
the owner's account. It requires no reviews, no up-to-date branch and no other check, and touches
no other branch or tag.

**In stages,** since some of it can only be seen on GitHub once the workflows are on master:

1. Merge the gate. Nothing is blocked yet.
2. Watch it live, on a throwaway PR and `direct/` branch: a clean and a bad PR, a tampered one,
   a push of several commits, and `just push-direct`.
3. Apply the ruleset to a scratch branch first, by changing `include` to
   `refs/heads/gate-rehearsal`. Confirm that a plain push is refused, that a judged commit is
   accepted, and that GitHub accepts the status as coming from app 15368.
4. Apply it to master:

```bash
gh api -X POST repos/lmmx/upigz/rulesets --input docs/ops/attribution-ruleset.json
gh api repos/lmmx/upigz/rules/branches/master    # lists the required status
gh api -X DELETE repos/lmmx/upigz/rulesets/<id>  # withdraws it
```

A PR that was open before step 1 has no status until its next push or edit.

## What it can't stop

It holds against forgetting, and against a PR that weakens the check. It is not proof against
deliberate forgery by someone who can already push here:

- a workflow on a pushed branch can be given `statuses: write` and post the status itself. The
  gate fails a PR whose workflows name the status, but a workflow can hide the name;
- an administrator's token can switch the ruleset off.

Closing those needs a separate GitHub App whose key no agent holds, or an organisation's required
workflows. GitHub's own commit-metadata rules would be simpler than all of this, but they need an
Enterprise plan.
