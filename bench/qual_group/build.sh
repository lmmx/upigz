#!/usr/bin/env bash
# Builds exact upigz 0.1.5 (`base`, 82faf6d) and the grouped replay and paired literal candidate (`cand`)
# identically, outside the repository checkout, with Rust 1.99.1, fat LTO, and one codegen unit:
#   - Layout D (ordinary deployed build): -C target-cpu=x86-64-v3
#   - Layout J (diagnostic JCC control):  -C target-cpu=x86-64-v3
#                                         -C llvm-args=-x86-align-branch-boundary=32
#                                         -C llvm-args=-x86-align-branch=jcc+fused+jmp
set -euo pipefail
dest=$1
drivers=$2
base_dir=$3
cand_dir=$4

D_FLAGS="-C target-cpu=x86-64-v3"
J_FLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"

gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 -c "$drivers/proc_metrics.c" -o "$PWD/proc_metrics.o"

build_layout_d() {
  local tag=$1
  local src=$2
  RUSTFLAGS="$D_FLAGS" cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "cargo-$tag-d"
  cp "cargo-$tag-d/release/upigz" "$dest/upigz-$tag"
  rustc --edition=2021 -O -C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1 \
    -L "dependency=cargo-$tag-d/release/deps" \
    --extern "upigz=cargo-$tag-d/release/libupigz.rlib" \
    -C link-arg="$PWD/proc_metrics.o" \
    "$drivers/driver.rs" -o "$dest/upigz-api-$tag"
}

build_layout_j() {
  local tag=$1
  local src=$2
  RUSTFLAGS="$J_FLAGS" cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "cargo-$tag-j"
  cp "cargo-$tag-j/release/upigz" "$dest/upigz-$tag-jcc"
}

build_layout_d base "$base_dir"
build_layout_d cand "$cand_dir"
build_layout_j base "$base_dir"
build_layout_j cand "$cand_dir"

gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 "$drivers/launch.c" -o "$dest/launch"
"$dest/upigz-base" --version
"$dest/upigz-cand" --version
"$dest/upigz-base-jcc" --version
"$dest/upigz-cand-jcc" --version
