#!/usr/bin/env bash
# Use only local exported source. The two decoders call the same unchanged shared helpers.
set -euo pipefail
work=$(realpath "$1")
arm=$2
dest=$(mktemp -d "$work/compare.XXXXXXXX")
cp -r "$work/artifacts/$arm/." "$dest/"
dec=$dest/src/decode
cp "$work/artifacts/base/src/decode/tokens.rs" "$dec/baseline_tokens.rs"
cp "$(dirname "$0")/tokens_test.rs" "$dec/"
printf '\n#[cfg(test)] mod baseline_tokens;\n#[cfg(test)] mod tokens_test;\n' >> "$dec/mod.rs"
cd "$dest"
RUSTFLAGS='-C target-cpu=x86-64-v3' cargo test --profile checked --offline --locked --lib compare_all_token_boundaries -- --nocapture
