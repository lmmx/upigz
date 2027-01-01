#!/bin/bash
# Deterministic work only. No secondary wall-time repeats.
set -euo pipefail
P=$1/research/decode_budget
for path in cli fresh aligned; do
 for arm in base cand; do
  dir="$S/direct/$path/$arm"
  mkdir -p "$dir"
  case $path in
   cli) bin="upigz-$arm"; args=(-p 1 "$S/corpus/wd-256.gz"); c=wd-256;;
   fresh) bin="upigz-api-$arm"; args=("$S/corpus/silesia.gz" 1 fresh check); c=silesia;;
   aligned) bin="upigz-$arm-jcc"; args=(-p 1 "$S/corpus/silesia.gz"); c=silesia;;
  esac
  cp "$S/guard/$bin" "$dir/upigz"
  valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --D1=32768,8,64 --LL=262144,4,64 --cachegrind-out-file="$dir/counts" "$dir/upigz" "${args[@]}" |cmp - "$S/corpus/$c.raw"
 done
done
python3 - "$P" "$S/direct" <<'PY'
from pathlib import Path
import json,sys
sys.path.insert(0,sys.argv[1])
from cli_guard import read
print(json.dumps({p:{a:read(Path(sys.argv[2])/p/a) for a in ('base','cand')} for p in ('cli','fresh','aligned')},indent=2))
PY
