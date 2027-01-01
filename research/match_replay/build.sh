#!/usr/bin/env bash
# build.sh WORK ARM LAYOUT   builds WORK/src/ARM as WORK/bins/ARM-LAYOUT, the library's caller (d, j or g)
# As bench/qual_0_1_7/build.sh, except that it finds the dependencies where this machine's Cargo puts them.
set -euo pipefail
work=$1 arm=$2 layout=$3
repo=$(git -C "$(dirname "$0")" rev-parse --show-toplevel 2>/dev/null || echo /home/user/upigz)
drivers=$repo/bench/qual_0_1_4_v2
t=$work/build/$arm-$layout
mkdir -p "$t" "$work/bins"
gcc -O2 -DNDEBUG -march=x86-64-v3 -c "$drivers/proc_metrics.c" -o "$t/pm.o"
if [ "$layout" = g ]; then
    mkdir -p "$t/src"
    cp "$repo/bench/qual_0_1_7/consumer/Cargo.toml" "$work/src/$arm/Cargo.lock" "$t/"
    cp "$drivers/driver.rs" "$t/src/main.rs"
    ln -sfn "$work/src/$arm" "$t/upigz"
    cd "$t"
    RUSTFLAGS='' cargo rustc --release --target-dir "$t/target" -- -C link-arg="$t/pm.o"
    cp target/release/consumer "$work/bins/$arm-g"
else
    flags=(-C target-cpu=x86-64-v3)
    [ "$layout" = j ] && flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
    cd "$t"
    RUSTFLAGS="${flags[*]}" cargo build --release --locked --manifest-path "$work/src/$arm/Cargo.toml" --target-dir "$t/target"
    mkdir -p deps
    find target/release -name '*.rlib' -path '*-*' -exec cp {} deps/ \;
    rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 -L "dependency=$t/deps" \
        --extern "upigz=$t/target/release/libupigz.rlib" -C link-arg="$t/pm.o" "$drivers/driver.rs" -o "$work/bins/$arm-$layout"
fi
