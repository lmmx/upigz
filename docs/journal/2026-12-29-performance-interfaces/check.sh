#!/bin/sh
# From the journal directory with Lean matching lean/lean-toolchain on PATH.
set -eu
root=$(git rev-parse --show-toplevel)
d=$root/target/demand-lean
mkdir -p "$d/Zip/Spec" "$d/Upigz"
cp "$root/lean/Zip/Spec/LZ77.lean" "$d/Zip/Spec/"
cp "$root/lean/Upigz/Speculative.lean" "$d/Upigz/"
git show 5cd0cf1772a5794a69d43cb030642de354328683:lean/Upigz/Composition.lean > "$d/Upigz/Composition.lean"
cp Demand.lean "$d/"
cd "$d"
export LEAN_PATH="$d"
lean --version
for m in Zip/Spec/LZ77 Upigz/Speculative Upigz/Composition Demand; do
    lean -o "$m.olean" "$m.lean"
done
