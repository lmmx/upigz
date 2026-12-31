#!/bin/bash
set -euo pipefail
P=$1/research/decode_budget
sed 's/for t in \[4, 10, 20\]/for t in [1, 4, 10, 16, 20]/' "$P/writers.rs" >"$S/writers.rs"
for arm in base combo; do
 tg="$S/build-$arm-D/release"
 rustc --edition=2021 -D warnings -O -C target-cpu=x86-64-v3 -L dependency="$tg/deps" --extern upigz="$tg/libupigz.rlib" "$S/writers.rs" -o "$S/bin/writers-$arm"
 "$S/bin/writers-$arm" "$S/corpus" > "$S/writers-$arm.csv"
done
cmp "$S/writers-base.csv" "$S/writers-combo.csv"
