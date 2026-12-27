#!/usr/bin/env bash
# Land HEAD's documentation or release commits on master without a PR, through the attribution
# gate (docs/ops/attribution-gate.md): `just push-direct`.
#
# master accepts a commit only once it carries a passing `no-ai-attribution` status, which only a
# pushed commit can get. So this pushes HEAD to direct/<commit>, asks for the verdict, moves
# master to that same commit, never forced, and deletes the branch.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
repo=${GITHUB_REPOSITORY:-lmmx/upigz}
tries=${PUSH_DIRECT_TRIES:-60} pause=${PUSH_DIRECT_PAUSE:-5}

sha=$(git rev-parse HEAD)
git fetch --quiet --no-tags origin +refs/heads/master:refs/remotes/origin/master
# the gate's own questions first, before anything is public
python3 .github/attribution/check_ai_attribution.py direct "$sha"

# the newest verdict on the commit, as "<id> <state>"
verdict() {
  gh api "repos/$repo/commits/$sha/statuses?per_page=100" \
    --jq 'map(select(.context == "no-ai-attribution"))[0] // {} | "\(.id // 0) \(.state // "none")"'
}

branch=direct/${sha:0:12}
trap 'git push --quiet origin --delete "refs/heads/$branch" || true' EXIT
git push --quiet origin "$sha:refs/heads/$branch"
before=$(verdict)
gh api -X POST "repos/$repo/actions/workflows/no-ai-attribution.yml/dispatches" \
  -f ref=master -f "inputs[sha]=$sha" > /dev/null

state=none
for ((i = 0; i < tries; i++)); do
  now=$(verdict)
  # an earlier verdict on the same commit is not the answer
  [ "${now% *}" = "${before% *}" ] || state=${now#* }
  case $state in
    success) break ;;
    failure | error) echo "push-direct: refused; see https://github.com/$repo/commit/$sha" >&2; exit 1 ;;
  esac
  sleep "$pause"
done
[ "$state" = success ] || { echo "push-direct: no verdict in time ($state); master is unchanged" >&2; exit 1; }
git push origin "$sha:refs/heads/master"
