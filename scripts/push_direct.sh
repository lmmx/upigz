#!/usr/bin/env bash
# Land HEAD's documentation or release commits on master without a PR, through the attribution
# gate (docs/ops/attribution-gate.md): `just push-direct`.
#
# master accepts a commit only once it carries a passing `no-ai-attribution` status, which only a
# pushed commit can get. So this pushes HEAD to direct/<commit>, waits for the verdict, moves
# master to that same commit, never forced, and deletes the branch.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
remote=${PUSH_DIRECT_REMOTE:-origin}
repo=${GITHUB_REPOSITORY:-lmmx/upigz}
tries=${PUSH_DIRECT_TRIES:-60} pause=${PUSH_DIRECT_PAUSE:-5}

sha=$(git rev-parse HEAD)
git fetch --quiet --no-tags "$remote" +refs/heads/master:refs/remotes/origin/master
git merge-base --is-ancestor origin/master "$sha" || {
  echo "push-direct: HEAD isn't ahead of master: git rebase origin/master, then again" >&2; exit 1; }
# the gate's own questions first, before anything is public
python3 .github/check_ai_attribution.py direct "$sha"

branch=direct/${sha:0:12}
trap 'git push --quiet "$remote" --delete "refs/heads/$branch" || true' EXIT
git push --quiet "$remote" "$sha:refs/heads/$branch"
# a push made with a workflow's own token starts no workflow, so a release asks by hand
if [ "${GITHUB_ACTIONS:-}" = true ]; then
  gh api -X POST "repos/$repo/actions/workflows/no-ai-attribution.yml/dispatches" \
    -f ref=master -f "inputs[sha]=$sha"
fi

state=none
for ((i = 0; i < tries; i++)); do
  # newest first
  state=$(gh api "repos/$repo/commits/$sha/statuses?per_page=100" \
    --jq 'map(select(.context == "no-ai-attribution"))[0].state // "none"')
  case $state in
    success) break ;;
    failure | error) echo "push-direct: refused; see https://github.com/$repo/commit/$sha" >&2; exit 1 ;;
  esac
  sleep "$pause"
done
[ "$state" = success ] || { echo "push-direct: no verdict in time ($state); master is unchanged" >&2; exit 1; }
git push "$remote" "$sha:refs/heads/master"
