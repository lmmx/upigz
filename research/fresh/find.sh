#!/bin/bash
set -euo pipefail
: "${LAB:?absolute scratch directory}"
R=research/fresh
mkdir "$LAB/find"
git archive 82faf6d60cc887c1d3dec695ffca30dd523f5ca1 Cargo.toml Cargo.lock src README.md | tar xf - -C "$LAB/find"
cp "$R/find.rs" "$LAB/find/src/decode/"
printf '\nmod find;\npub use find::measure;\n' >>"$LAB/find/src/decode/mod.rs"
printf '\n#[doc(hidden)] pub use decode::measure;\n' >>"$LAB/find/src/lib.rs"
printf '//! Compare identical search intervals.\nfn main(){upigz::measure()}\n' >"$LAB/find/src/main.rs"
for layout in D J; do
  flags='-C target-cpu=x86-64-v3'
  if [[ $layout == J ]]; then flags+=' -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp'; fi
  RUSTFLAGS="$flags" cargo build --manifest-path "$LAB/find/Cargo.toml" --locked --release --target-dir "$LAB/find-$layout"
  for name in wd-256 silesia; do
    taskset -c 0-3 "$LAB/find-$layout/release/upigz" "$LAB/../corpus/$name.gz" >"$R/data/find-$layout-$name.txt"
  done
done
