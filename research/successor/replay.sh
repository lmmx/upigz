#!/bin/bash
# Offline recomputation of individual VM screens and exploratory diagnostics.
# Usage after prepare.sh: bash research/successor/replay.sh [screens|checks|probes|cache]
set -euo pipefail
: "${S:?absolute scratch path as for prepare.sh}"
T=$S/tools
P=$T/research/decode_budget
R=$PWD/research/successor
base=$S/upigz-0.1.5
case "$1" in
screens)
 cells=(--layouts D --cells wd-256:stream:4 wd-256:stream:16 silesia:stream:4)
 taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/root.jsonl" root "${cells[@]}" --pairs 6 --seed 901
 taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/packet.jsonl" pack over "${cells[@]}" --pairs 8 --seed 902
 taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/combo.jsonl" combo pairs pack "${cells[@]}" --pairs 8 --seed 903
 bash "$R/confirm.sh" "$T"
 ;;
checks)
 python3 "$R/census.py" "$base" "$P" "$S/census"
 for c in wd-256 silesia; do
    "$S/census/probe" "$S/corpus/$c.gz" "$S/corpus/$c.raw" 0 >/dev/null 2>"$S/$c.trace"
    python3 "$R/summarize.py" <"$S/$c.trace" | cmp - "$R/data/$c.json"
 done
 python3 "$R/density.py" "$base" "$P" "$S/density" | cmp - "$R/data/density.txt"
 python3 "$R/origins.py" "$S/combo" "$P" "$S/poison" | cmp - "$R/data/origins.txt"
 python3 "$P/errors.py" "$base" "$S/combo" "$S/errors" | cmp - "$R/data/errors.json"
 bash "$R/contracts.sh" "$T"
 cmp "$S/writers-combo.csv" "$R/data/writers.csv"
 bash "$R/edges.sh" "$S/combo" "$S/edges"
 python3 "$R/traffic.py" "$S" "$P" | cmp - "$R/data/traffic.json"
 ;;
probes)
 python3 "$R/setup.py" "$S/root" "$P" "$S/setup"
 bash "$R/stages.sh" >"$S/stages.txt"
 python3 "$R/ablate.py" "$base" "$P" "$S/oracle2"
 for a in base-stages oracle2/probe oracle2/probe base-stages; do
    echo "$a wd-256"
    taskset -c 2 "$S/$a" "$S/corpus/wd-256.gz" "$S/corpus/wd-256.raw" 5 2>&1 >/dev/null
 done >"$S/oracle.txt"
 for c in wd-256 silesia; do
    for a in base pack over over pack base; do
        echo "$a $c"
        taskset -c 2 "$S/$a-stages" "$S/corpus/$c.gz" "$S/corpus/$c.raw" 5 2>&1 >/dev/null
    done
 done >"$S/packet-stages.txt"
 python3 "$R/timeline.py" "$base" "$S/timebase"
 python3 "$R/timeline.py" "$S/combo" "$S/timecombo"
 taskset -c 0-3 python3 "$R/exposure.py" "$S/trace.jsonl.gz" "$S"
 ;;
cache)
 cd "$S"
 for a in base root pack combo; do
    "bin/$a-D" corpus/wd-256.gz 4 stream check | cmp - corpus/wd-256.raw
    valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --D1=32768,8,64 --LL=262144,4,64 --cachegrind-out-file="$a.cg" "bin/$a-D" corpus/wd-256.gz 4 stream time >/dev/null
    python3 "$R/counts.py" "$a.cg" >"$a.json"
 done
 ;;
*) exit 2 ;;
esac
