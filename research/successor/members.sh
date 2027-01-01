#!/bin/bash
# Run outside any timers, with a fresh scratch directory.
set -euo pipefail
: "${S:?run prepare.sh first}"
[[ $S == /* ]]
D=$S/paired-members
R=$(realpath research/successor)
mkdir "$D"
python3 "$R/members.py" "$D" > "$D/files.json"
export RUSTFLAGS="-C target-cpu=x86-64-v3"
for variant in upigz-0.1.5 review; do
  (
    cd "$S/$variant"
    cargo build --offline --locked --lib --profile checked --target-dir "$D/$variant"
    lib=$D/$variant/checked
    rustc --edition=2021 -C opt-level=3 -C overflow-checks=yes -C debug-assertions=yes \
      -C target-cpu=x86-64-v3 --extern upigz="$lib/libupigz.rlib" \
      -L dependency="$lib/deps" "$R/members.rs" -o "$D/$variant/verify"
    "$D/$variant/verify" "$D" > "$D/$variant.log"
  )
done
cmp "$D/upigz-0.1.5.log" "$D/review.log"
cmp "$R/data/members.json" "$D/files.json"
cmp "$R/data/members.txt" "$D/review.log"
