#!/bin/bash
# Stage medians, mirrored three-arm screen and work counts for the emission extension.
set -euo pipefail
P=$1/research/decode_budget
R=$PWD/research/successor
: "${S:?scratch directory}"
for a in base combo emit emit combo base; do
    echo "$a wd-256"
    taskset -c 2 "$S/$a-stages" "$S/corpus/wd-256.gz" "$S/corpus/wd-256.raw" 5 2>&1 >/dev/null
done >"$S/emit-stages.txt"
python3 "$R/compare.py" "$S/emit-stages.txt"
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/emit.jsonl" combo emit --layouts D --cells wd-256:stream:16 wd-256:stream:4 --pairs 12 --seed 907
cd "$S"
valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --D1=32768,8,64 --LL=262144,4,64 --cachegrind-out-file=emit.cg bin/emit-D corpus/wd-256.gz 4 stream time >/dev/null
python3 "$R/counts.py" emit.cg >emit.json
