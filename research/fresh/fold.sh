#!/bin/bash
set -euo pipefail
: "${LAB:?absolute scratch directory}"
R=research/fresh
if [[ $1 == build ]]; then
  mkdir "$LAB/fold"
  git archive 82faf6d60cc887c1d3dec695ffca30dd523f5ca1 Cargo.toml Cargo.lock src README.md | tar xf - -C "$LAB/fold"
  cp "$R/comparison.rs" "$LAB/fold/src/decode/"
  python3 "$R/fold.py" "$LAB/fold/src/decode"
  echo 'fn main(){upigz::compare()}' >"$LAB/fold/src/main.rs"
  for layout in D J; do
    flags='-C target-cpu=x86-64-v3'
    if [[ $layout == J ]]; then flags+=' -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp'; fi
    RUSTFLAGS="$flags" cargo build --manifest-path "$LAB/fold/Cargo.toml" --locked --release --target-dir "$LAB/fold-$layout"
  done
elif [[ $1 == measure ]]; then
  for layout in D J; do
    for name in wd-256 silesia; do
      taskset -c 2 "$LAB/fold-$layout/release/upigz" "$LAB/../corpus/$name.gz" "$LAB/../corpus/$name.raw" |
        gzip -n >"$R/data/fold-$layout-$name.csv.gz"
    done
  done
fi
