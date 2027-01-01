#!/bin/bash
# All tests run inside a disposable crate and use only safe Rust.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
src=$1
dst=$2
mkdir "$dst"
cp -r "$src/src" "$src/Cargo.toml" "$src/Cargo.lock" "$src/README.md" "$dst/"
# Exercise the measured source with the same private tests now in the review tree.
for pair in tokens:successor_roots replay:successor_packet; do
    module=${pair%:*}
    {
        printf '\n#[cfg(test)]\nmod %s {\n' "${pair#*:}"
        cat "$here/../../src/decode/$module/tests.rs"
        printf '}\n'
    } >> "$dst/src/decode/$module.rs"
done
cd "$dst"
export RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo test --profile checked --offline --locked --lib successor_ -- --nocapture --test-threads 1
