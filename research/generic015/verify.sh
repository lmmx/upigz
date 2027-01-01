#!/bin/bash
# Run from scratch. Tests on the extracted source, no repository .cargo flags.
set -eu
export RUSTUP_TOOLCHAIN=1.99.1
unset CARGO_ENCODED_RUSTFLAGS
manifest=upigz-0.1.5/Cargo.toml
for target in aarch64-unknown-linux-gnu i686-unknown-linux-gnu; do
    RUSTFLAGS='' cargo build --locked --offline --release --lib --target "$target" --manifest-path "$manifest"
    RUSTFLAGS='' cargo check --locked --offline --all-targets --target "$target" --manifest-path "$manifest"
done
cargo vendor --offline --locked --manifest-path "$manifest" "$PWD/vendor" > vendor.toml
RUSTFLAGS='' cargo +1.80.0 --config vendor.toml build --offline --locked --manifest-path "$manifest" --target-dir target/msrv
for features in '' '--no-default-features' '--all-features'; do
    RUSTFLAGS='' cargo test --offline --locked --manifest-path "$manifest" $features
done
RUSTFLAGS='-C target-cpu=x86-64-v3' cargo test --offline --locked --manifest-path "$manifest" --target-dir target/test-v
RUSTFLAGS='' UPIGZ_CASES=3000 UPIGZ_SEED=15 cargo test --locked --offline --profile checked --manifest-path "$manifest" --test parity random_input
