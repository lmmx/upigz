#!/usr/bin/env bash
set -euo pipefail
: "${S:?}" "${R:?}"
cd "$S"
for arm in "$@"; do
  for corpus in wd-256 silesia; do
    name="$arm-$corpus"
    "bin/$arm-D" "corpus/$corpus.gz" 4 stream check | cmp - "corpus/$corpus.raw"
    valgrind --tool=cachegrind --cache-sim=yes --branch-sim=yes --D1=32768,8,64 --LL=262144,4,64 --cachegrind-out-file="$name.cg" "bin/$arm-D" "corpus/$corpus.gz" 4 stream time >/dev/null
    sed -E 's|[^[:space:]=]+/registry/src/|$CARGO_HOME/registry/src/|g' "$name.cg" | gzip -n > "$R/data/$name.cg.gz"
  done
done
