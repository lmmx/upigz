#!/usr/bin/env bash
# Builds the two upigz programs of a matched refresh, as build.sh built 0.1.0's: the published crate,
# x86-64-v3, Rust 1.99.1, GCC 13.3's linker. Every other program is the packed one, byte for byte.
#   refresh.sh BIN WORK
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1" "$2"
bin=$(cd "$1" && pwd) work=$(cd "$2" && pwd)
export LC_ALL=C RUSTUP_TOOLCHAIN=1.99.1 RUSTFLAGS="-C target-cpu=x86-64-v3"
version=0.1.4 sha=3cd7e839685e195d6ec2f31073d9511a1b0611f4f63b76ebf412e81fa5279107
crate=$work/upigz-$version.crate
curl -sSfL --retry 3 "https://static.crates.io/crates/upigz/upigz-$version.crate" -o "$crate"
echo "$sha  $crate" | sha256sum -c --quiet
tar -xzf "$crate" -C "$work"
(cd "$work/upigz-$version" && CARGO_TARGET_DIR="$work/cli" cargo build --release --locked -j 2)
CARGO_TARGET_DIR="$work/api" cargo build --release --locked -j 2 --manifest-path "$here/refresh/Cargo.toml"
cp "$work/cli/release/upigz" "$work/api/release/api-upigz" "$bin/"
