#!/usr/bin/env bash
set -euo pipefail
work=$(realpath "$1")
arm=$2
probe=${3:-edges}
dest=$(mktemp -d "$work/edges.XXXXXXXX")
cp "$(dirname "$0")/$probe.rs" "$dest/main.rs"
cp "$work/artifacts/$arm/src/decode/replay.rs" "$dest/new.rs"
cp "$work/artifacts/base/src/decode/replay.rs" "$dest/old.rs"
for layout in d j; do
    flags=(-C target-cpu=x86-64-v3)
    if [[ $layout = j ]]; then
        flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
    fi
    deps="$work/cargo-$arm-$layout/release/deps"
    lib=("$deps"/libcrc32fast-*.rlib)
    rustc -O --edition=2021 -C overflow-checks=on "${flags[@]}" -L "dependency=$deps" \
       --extern "crc32fast=${lib[0]}" "$dest/main.rs" -o "$dest/edges-$layout"
    printf '%s ' "$layout"
    "$dest/edges-$layout"
done
