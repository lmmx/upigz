#!/bin/bash
set -euo pipefail
: "${LAB:?}"
for arm in base hint; do
  for layout in D J; do
    flags=(-C target-cpu=x86-64-v3)
    if [[ $layout == J ]]; then
      flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
    fi
    dest=$LAB/$arm-$layout
    rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 \
       -L "dependency=$dest/release/deps" --extern "upigz=$dest/release/libupigz.rlib" \
       bench/scaling/driver.rs -o "$dest-history"
  done
done
