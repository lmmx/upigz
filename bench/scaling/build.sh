#!/usr/bin/env bash
# Invoked with the two verified upstream sources in a new temporary directory.
set -euo pipefail
dest=$1
drivers=$2
version=$3
lib=$4
export RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo build --release --locked --manifest-path "upigz-$version/Cargo.toml" --target-dir cargo-out
cp cargo-out/release/upigz "$dest/upigz"
rustc --edition=2021 -O -C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1 \
  -L dependency=cargo-out/release/deps --extern upigz=cargo-out/release/libupigz.rlib \
  "$drivers/driver.rs" -o "$dest/upigz-api"
cmake -S "libdeflate-$lib" -B c-out -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_C_COMPILER=gcc -DCMAKE_C_FLAGS=-march=x86-64-v3 -DCMAKE_EXPORT_COMPILE_COMMANDS=ON \
  -DLIBDEFLATE_BUILD_SHARED_LIB=OFF -DLIBDEFLATE_USE_SHARED_LIB=OFF
cmake --build c-out -j 4
cp c-out/compile_commands.json "$dest/"
cp c-out/programs/libdeflate-gzip "$dest/"
gcc -O2 -DNDEBUG -Wall -Wextra -march=x86-64-v3 -I"libdeflate-$lib" "$drivers/driver.c" \
  c-out/libdeflate.a -o "$dest/libdeflate-api"
"$dest/upigz" --version
"$dest/libdeflate-gzip" -V
