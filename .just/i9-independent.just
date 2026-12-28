# Decoder-free calibration. Real collection only from the once-only shared runner.
bench-i9-independent DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    d=research/perf_interface/independent_i9
    test "$(bash bench/i9-independent-digest.sh)" = "$(cat bench/i9-independent.frozen)"
    if [[ '{{DRY}}' == 1 ]]; then
        mkdir -p target
        python3 -I "$d/recipe.py" dry "$(mktemp -d target/independent-dry.XXXXXXXX)"
        python3 -I "$d/test_recipe.py"
        exit
    fi
    test -z '{{DRY}}'
    test -z "$(git status --porcelain)"
    rev=$(git rev-parse HEAD)
    state=${XDG_STATE_HOME:-}; [[ $state == /* ]] || state=$HOME/.local/state
    fd=${WORKSTATION_LOCK_FD:?requires shared workstation runner}
    [[ $fd =~ ^[0-9]+$ && /proc/$$/fd/$fd -ef "$state/workstation/queue.lock" ]]
    flock -n "$fd"
    mark="$state/upigz/workstation/ran/bench-i9-independent-$rev"
    test -d "$mark"
    mkdir "$mark/collect"
    base=target/i9-independent
    mkdir -p "$base"
    dir="$base/$(date -u +%Y%m%dT%H%M%SZ)"
    mkdir "$dir"
    exec > >(tee -a "$dir/console.log") 2>&1
    outcome="INVALID or incomplete, attempt spent"
    finish() {
        echo "$outcome" > "$dir/outcome.txt"
        bash bench/bundle.sh "$dir"
    }
    trap finish EXIT
    echo "$rev" > "$dir/commit.txt"
    echo "head $rev" > "$dir/commits.txt"
    I9_ATTEMPT="$rev" timeout -k 10 1200 python3 -I "$d/recipe.py" collect "$dir"
    python3 -I "$d/recipe.py" check "$dir"
    outcome="VALID probe calibration only"
