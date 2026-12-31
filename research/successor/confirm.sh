#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
P=$1/research/decode_budget
for c in wd-256 silesia; do
 for a in base combo combo base; do
  echo "$a $c"
  taskset -c 2 "$S/$a-stages" "$S/corpus/$c.gz" "$S/corpus/$c.raw" 5 2>&1 >/dev/null
 done
done >"$S/confirm-stages.txt"
taskset -c 0-3 python3 "$P/screen.py" "$S" "$S/confirm.jsonl" combo --aa --layouts D J --cells wd-256:stream:16 wd-256:stream:10 wd-256:stream:4 wd-256:stream:20 --pairs 16 --seed 904
taskset -c 0-3 python3 breadth.py "$1" "$S" "$S/guard" 8 905
