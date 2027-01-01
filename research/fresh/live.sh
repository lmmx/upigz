#!/bin/bash
set -euo pipefail
: "${LAB:?}"
for arm in base hint share; do
  for layout in D J; do
    lib=$LAB/$arm-$layout/release
    flags=(-C target-cpu=x86-64-v3)
    if [[ $layout == J ]]; then
      flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
    fi
    rustc --edition=2021 -O "${flags[@]}" -L "dependency=$lib/deps" \
       --extern "upigz=$lib/libupigz.rlib" research/fresh/live.rs -o "$LAB/$arm-$layout-live"
    echo "$arm $layout"
    "$LAB/$arm-$layout-live" "$LAB/../corpus"
  done
done
