#!/bin/bash
# Build the private stage diagnostic in a new scratch directory.
set -euo pipefail
root=$(cd "$(dirname "$0")"/../.. && pwd)
src=$1
work=$2
dest=$3
mkdir "$work"
cp -r "$src/src" "$src/Cargo.toml" "$src/Cargo.lock" "$work/"
cp "$root/research/decode_budget/stages.rs" "$work/src/decode/"
printf '\npub mod stages;\n' >> "$work/src/decode/mod.rs"
printf '\npub use decode::stages::stages;\n' >> "$work/src/lib.rs"
printf '//! Private diagnostic.\nfn main(){upigz::stages()}\n' > "$work/src/main.rs"
cd "$work"
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=x86-64-v3}"
cargo build --offline --locked --release --bin upigz
cp target/release/upigz "$dest"
