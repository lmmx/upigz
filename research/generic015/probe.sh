#!/bin/bash
set -eu
here=$(dirname "$(realpath "$0")")
export RUSTUP_TOOLCHAIN=1.99.1
for arm in "$@"; do
    d=target/$arm
    mkdir -p "$d/probe"
    cp -r upigz-0.1.5/src "$d/probe/"
    echo 'fn main() { decode::probe(); }' >> "$d/probe/src/lib.rs"
    cat "$here/probe.rs" >> "$d/probe/src/decode/mod.rs"
    deps=$d/release/deps
    flags=$(python3 -c 'import sys,json
print(" ".join(json.load(open(sys.argv[1]))["rustflags"]))' "$d"/release/.fingerprint/upigz-*/lib-upigz.json)
    rustc --edition=2021 -O -C lto=fat -C codegen-units=1 $flags -Funsafe-code \
        -L "dependency=$deps" --extern "bytemuck=$(echo "$deps"/libbytemuck-*.rlib)" \
        --extern "crc32fast=$(echo "$deps"/libcrc32fast-*.rlib)" \
        "$d/probe/src/lib.rs" -o "$arm-probe"
done
