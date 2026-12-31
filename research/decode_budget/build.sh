#!/bin/bash
set -eu
cd "$(dirname "$0")"/../..
: "${S:?S must be an absolute scratch directory}"
mkdir -p "$S/bin"
variant=$1
layout=${2:-D}
src=${3:-$PWD}
export RUSTFLAGS="-C target-cpu=x86-64-v3"
extra=()
if [[ $layout = J ]]; then
 extra=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
 RUSTFLAGS+=" ${extra[*]}"
fi
tg=$S/build-$variant-$layout
gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 bench/qual_0_1_4_v2/launch.c -o "$S/bin/launch"
cargo build --release --offline --locked --lib --manifest-path "$src/Cargo.toml" --target-dir "$tg"
rustc --edition=2021 -O -C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1 "${extra[@]}" -L dependency="$tg/release/deps" --extern upigz="$tg/release/libupigz.rlib" bench/scaling/driver.rs -o "$S/bin/$variant-$layout"
