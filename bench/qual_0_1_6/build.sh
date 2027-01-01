#!/usr/bin/env bash
# Builds one source of upigz in both layouts, outside the checkout: the command and the library caller.
#   build.sh DEST NAME SOURCE
# DEST gets NAME-d and NAME-j (commands), api-NAME-d and api-NAME-j (callers), and launch.
#   d: -C target-cpu=x86-64-v3, the build that the gates read
#   j: the same, with branches kept off 32-byte boundaries (the i9's JCC erratum)
set -euo pipefail
dest=$1 name=$2 source=$3
drivers=$(cd "$(dirname "$0")/../qual_0_1_4_v2" && pwd)
c="gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3"
$c -c "$drivers/proc_metrics.c" -o "$PWD/proc_metrics.o"
$c "$drivers/launch.c" -o "$dest/launch"
for layout in d j; do
  flags=(-C target-cpu=x86-64-v3)
  if [[ $layout == j ]]; then
    flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
  fi
  target=$PWD/cargo-$name-$layout
  RUSTFLAGS="${flags[*]}" cargo build --release --locked --manifest-path "$source/Cargo.toml" --target-dir "$target"
  cp "$target/release/upigz" "$dest/$name-$layout"
  rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 -L "dependency=$target/release/deps" \
    --extern "upigz=$target/release/libupigz.rlib" -C link-arg="$PWD/proc_metrics.o" \
    "$drivers/driver.rs" -o "$dest/api-$name-$layout"
done
"$dest/$name-d" --version
