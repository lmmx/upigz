#!/bin/bash
# Relink only the qualification driver and the process counter.
set -euo pipefail
: "${LAB:?}"
gcc -Wall -Wextra -Werror -march=x86-64-v3 -O2 -DNDEBUG -c research/fresh/split.c -o "$LAB/split.o"
for arm in base hint; do
  for layout in D J; do
    lib=$LAB/$arm-$layout/release
    flags=(-C target-cpu=x86-64-v3)
    if [[ $layout == J ]]; then
      flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
    fi
    rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 \
      -L "dependency=$lib/deps" --extern "upigz=$lib/libupigz.rlib" -C "link-arg=$LAB/split.o" \
      bench/qual_0_1_4_v2/driver.rs -o "$LAB/$arm-$layout-split"
  done
done
