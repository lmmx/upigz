#!/bin/bash
# Run from this directory with a clean absolute scratch path containing upigz.crate.
set -euo pipefail
s=${1:?scratch}
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $s/upigz.crate" | sha256sum -c
rustc -V | grep -F 'rustc 1.99.1 (58cf8f9c3 2026-10-13)'
mkdir "$s/source"
tar -xf "$s/upigz.crate" -C "$s/source"
src=$s/source/upigz-0.1.5
diff -qr ../../../src "$src/src"
cmp ../../../Cargo.lock "$src/Cargo.lock"
for build in generic native v3; do
    flags=()
    case $build in
        native) flags=(-C target-cpu=native);;
        v3) flags=(-C target-cpu=x86-64-v3);;
    esac
    out=$s/$build/release
    RUSTFLAGS="${flags[*]}" cargo build --locked --release --manifest-path "$src/Cargo.toml" --target-dir "$s/$build"
    rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 \
        -L dependency="$out/deps" --extern upigz="$out/libupigz.rlib" \
        ../../../bench/scaling/driver.rs -o "$out/upigz-api"
done
rustc -O --edition=2021 counts.rs --extern crc32fast="$(echo "$out"/deps/libcrc32fast-*.rlib)" -L dependency="$out/deps" -o "$s/counts"
