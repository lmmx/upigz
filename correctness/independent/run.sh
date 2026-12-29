#!/bin/bash
# Run from this directory. The pinned toolchain and dependencies must be available offline.
set -euo pipefail
sha=5769a8e35cadcc5eee1715bab49f313480c7db84
# Caller may set CPUS to a valid non-empty affinity list on the local host.
run_here() { taskset -c "${CPUS:-4}" "$@"; }
test_case() {
    local exe=$1 name=$2
    shift 2
    run_here timeout 180s python3 -IB cases.py "$exe" --wide "$@" >"$name.log" 2>&1
    tail -n 1 "$name.log"
}
case "${1:-all}" in
    real)
        exe=$(run_here python3 -IB prep.py "$sha" 2>build.log)
        test_case "$exe" normal --seed 111 --cases 112
        test_case "$exe" denied --denied --seed 113 --cases 112
        test_case "$exe" extra --seed 902 --cases 192
        CPUS=${MULTICORE:-2-4} test_case "$exe" multicore --seed 1901 --cases 400
        ;;
    unit)
        log=$PWD/unit.log
        cd "../selected-build/${sha:0:10}/research/m3a_repaired"
        run_here cargo test --release --offline --locked -j 1 --lib -- --test-threads=1 >"$log" 2>&1
        ;;
    sim1|sim3)
        lim=${1#sim}
        exe=$(run_here python3 -IB prep.py "$sha" --slot-limit "$lim" 2>"build-$1.log")
        test_case "$exe" "$1" --seed "$((811 + lim))" --cases 80
        ;;
    updated)
        taskset -c "${MULTICORE:-2-4}" python3 -IB supplement.py unit >updated-unit.log 2>&1
        exe=$(taskset -c "${MULTICORE:-2-4}" python3 -IB supplement.py example 2>updated-build.log)
        CPUS=${MULTICORE:-2-4} test_case "$exe" updated-multicore --seed 1901 --cases 400
        cmp multicore.log updated-multicore.log
        ;;
    trace)
        run_here python3 -IB trace.py >trace.log 2>&1
        ;;
    all)
        for s in real unit sim1 sim3 updated trace; do bash "$0" "$s"; done
        ;;
    *) exit 2 ;;
esac
