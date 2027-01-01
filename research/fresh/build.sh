#!/bin/bash
# Run from repository root. The measurement driver and C counters are unchanged.
set -euo pipefail
: "${LAB:?absolute scratch directory}"
src=$(realpath "$1")
name=$2
driver=bench/qual_0_1_4_v2
mkdir -p "$LAB"
gcc -O2 -DNDEBUG -march=x86-64-v3 -c "$driver/proc_metrics.c" -o "$LAB/$name.o"
for layout in ${3:-D J}; do
 flags=(-C target-cpu=x86-64-v3)
 if [[ $layout == J ]]; then
   flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
 fi
 dest=$LAB/$name-$layout
 RUSTFLAGS="${flags[*]}" cargo build ${FEATURES:+--features "$FEATURES"} --locked --release --manifest-path "$src/Cargo.toml" --target-dir "$dest"
 cp "$dest/release/upigz" "$dest-cli"
 rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 -L "dependency=$dest/release/deps" --extern "upigz=$dest/release/libupigz.rlib" -C link-arg="$LAB/$name.o" "$driver/driver.rs" -o "$dest-api"
 sha256sum "$dest-api" "$dest-cli"
done
