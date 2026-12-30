#!/usr/bin/env bash
# Builds exact released upigz 0.1.1 (`base`) and the 0.1.2 candidate (`cand`) identically, outside
# the repository checkout, with Rust 1.99.1, -C target-cpu=x86-64-v3, fat LTO and one codegen unit.
set -euo pipefail
dest=$1
drivers=$2
base_dir=$3
cand_dir=$4

export RUSTFLAGS="-C target-cpu=x86-64-v3"

build_one() {
  local tag=$1
  local src=$2
  cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "cargo-$tag"
  cp "cargo-$tag/release/upigz" "$dest/upigz-$tag"
  rustc --edition=2021 -O -C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1 \
    -L "dependency=cargo-$tag/release/deps" \
    --extern "upigz=cargo-$tag/release/libupigz.rlib" \
    "$drivers/driver.rs" -o "$dest/upigz-api-$tag"
}

build_one base "$base_dir"
build_one cand "$cand_dir"

gcc -O2 -DNDEBUG -Wall -Wextra -march=x86-64-v3 "$drivers/launch.c" -o "$dest/launch"
"$dest/upigz-base" --version
"$dest/upigz-cand" --version
