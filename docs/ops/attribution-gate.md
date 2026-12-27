# The attribution gate

No commit reaches master, and no pull request merges, carrying AI attribution (CLAUDE.md; RULES
E4). The verdict is the commit status **`no-ai-attribution`**. It is adapted from lmmx/mibz2's
check of the same name, at mibz2 `d870a2a5`.

**Not enforced yet.** It needs the two settings below, which only Louis applies. Until then it
blocks nothing.

## How the verdict is made

`.github/workflows/no-ai-attribution.yml` runs when a PR is opened, pushed to, reopened or edited
(`pull_request_target`). GitHub takes that workflow, and the scripts in `.github/attribution/`,
from **master**, whatever the PR changes. It fetches the PR's commit as data, judges it, and posts
the status on it. Nothing of the PR's is checked out or run. So a PR that edits, breaks or deletes
the gate changes nothing about its own verdict. (The exceptions are at the end.)

## What it judges

- **Every commit the head would bring to master** (`master..head`), whatever branch the PR
  targets: author, committer and the whole message.
- **Every open PR at that commit:** its title and body, read live. A footer that an integration
  appended to the body is stripped first, as in mibz2. The title is never edited.
- **Text:** AI co-author trailers, session trailers and links, and "Generated with/by" lines
  (`PATTERN` in `.github/attribution/strip_ai_footer.py`). A co-author who is a person passes. So does
  `[pre-commit.ci skip]`, but `[skip ci]` and its like fail, since they would stop the workflows.
- **Identities:** on this repository's branches, only the owner's, `github-actions[bot]`'s and
  `pre-commit-ci[bot]`'s, with `GitHub` as the committer of its own merges and web edits. On a
  fork's PR, any but an AI tool's.
- **The gate itself:** a change to its workflow or anything in `.github/attribution/` fails, and
  so does another workflow that names the status. The comparison is with what merging would make
  of master.
- **Unreadable is a failure:** an API error, a missing commit, a shallow clone, an empty range, a
  NUL in a commit.

After a push to master, the same workflow judges everything the push introduced
(`before..after`), as a record. A push made with a workflow's own `GITHUB_TOKEN` starts no
workflow, so it gets no such record.

## Without a PR: journal and release commits

A required status applies to direct pushes too, so a plain `git push origin master` of a new
commit will be refused. The commit has to be judged first, and that needs no PR:

```bash
just push-direct
```

It pushes HEAD to `direct/<commit>`, asks for the verdict (`workflow_dispatch`), waits for it, moves master to that same commit
(never forced), and deletes the branch.

- **Documentation:** `docs/journal/`, `docs/site/` and `docs/JOURNAL.md`. Anything else needs a
  PR.
- **Releases:** commits by `github-actions[bot]` that change only `Cargo.toml`, `Cargo.lock` and
  `CHANGELOG.md`. upigz has no release workflow yet. When mibz2's is brought over, its last step,
  `git push origin HEAD:refs/heads/master`, becomes `bash scripts/push_direct.sh`, run in the
  worktree that holds the release commit, with `actions: write` and `statuses: read` added to its
  permissions and `GH_TOKEN` set. Tags are not affected.
- **If master moved meanwhile,** the push is refused and nothing is lost: rebase, and run it
  again.
- **An edit made on github.com straight to master** will be refused. Choose "create a new branch"
  there.

## The merge message

GitHub composes it from the PR's title and commits, which have been judged, and not from the body
(the repository's settings). A message passed by hand is judged only once it is on master, so
check it first:

```bash
printf '%s\n\n%s\n' "$TITLE" "$MESSAGE" | python3 .github/attribution/check_ai_attribution.py message
```

## Changing the gate

A PR that changes it can't pass, by design. Louis sets the ruleset's enforcement to `disabled`,
the PR merges after its review, and he sets it back to `active`.

## The two settings (need Louis)

**`attribution-policy.json`, an Actions policy,** lets the workflow run on `pull_request_target`.
GitHub has blocked that event by default in public repositories since 2 December 2026, because
workflows that run a PR's code under it are dangerous. This one never does. The policy covers this
one file.

**`attribution-ruleset.json`, a branch ruleset** on master:
- **The status `no-ai-attribution`** is required, posted by GitHub Actions (app 15368).
- **Force pushes and deletion** are refused. Without that, a judged commit based on an older
  master could be forced over the gate, and over history.
- **No one bypasses it,** administrators included, since the agents work under the owner's
  account.
- **Nothing else:** no reviews, no up-to-date branch, no other check, branch or tag.

**In stages,** since GitHub runs the gate only once it is on master:

1. Merge the gate, and apply the policy. Nothing is blocked yet.
2. Watch it live, on throwaway PRs and commits: clean, bad, one that tampers with the gate, one
   that deletes it and adds a passing job of the same name (also from a branch named like a SHA),
   several commits in one push, and `just push-direct` from a cloud session, which has to be
   allowed to start a workflow.
3. Apply the ruleset to a scratch branch, by changing `include` to `refs/heads/gate-rehearsal`.
   Confirm that a plain push and a force push are refused, that a judged commit is accepted, and
   that GitHub accepts the status as coming from app 15368.
4. Apply it to master.

```bash
gh api -X POST repos/lmmx/upigz/actions/policies --input docs/ops/attribution-policy.json
gh api -X POST repos/lmmx/upigz/rulesets --input docs/ops/attribution-ruleset.json
gh api repos/lmmx/upigz/rules/branches/master    # lists the three rules
gh api -X DELETE repos/lmmx/upigz/rulesets/<id>  # withdraws it
```

A PR that was open before step 1 has no status until its next push, edit or change of base.

## What it can't stop

It holds against forgetting, and against a PR that weakens the check. It is not proof against
deliberate forgery by someone who can already push here:

- **A forged status or check.** GitHub accepts either under the required name, from any workflow
  in the repository. On a PR the gate's own failing status still blocks. But a workflow on a
  pushed branch can produce a passing check of that name, and that commit could then be pushed
  straight to master. A workflow can also be given `statuses: write` and overwrite the status.
- **A PR whose branch name looks like a commit SHA.** GitHub says such names may not start
  `pull_request_target`, and doesn't list them. With no verdict the PR is blocked, unless it also
  adds a passing job under the required name.
- **The moment after an edit.** The last verdict stands until a runner starts and marks it
  pending, so a merge before that uses the old one.
- **An administrator's token** can switch the settings off.

Closing the first needs a separate GitHub App whose key no agent holds, or an organisation's
required workflows. GitHub's own commit-metadata rules would be simpler than all of this, but
they need an Enterprise plan. A commit that slips past is still reported after it lands.
