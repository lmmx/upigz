#!/bin/bash
# All tests run inside a disposable crate and use only safe Rust.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
src=$1
dst=$2
mkdir "$dst"
cp -r "$src/src" "$src/Cargo.toml" "$src/Cargo.lock" "$src/README.md" "$dst/"
cat "$here/roots.rs" >> "$dst/src/decode/tokens.rs"
cat "$here/packets.rs" >> "$dst/src/decode/replay.rs"
cd "$dst"
export RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo test --profile checked --offline --locked --lib successor_ -- --nocapture --test-threads 1
