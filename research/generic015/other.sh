#!/bin/bash
# Caller release profile with the same locked dependencies.
set -eu
here=$(dirname "$(realpath "$0")")
unset CARGO_ENCODED_RUSTFLAGS
export RUSTUP_TOOLCHAIN=1.99.1
mkdir -p consumer/src
cp "$here/driver.rs" consumer/src/main.rs
cat > consumer/Cargo.toml <<'MANIFEST'
[package]
name = "consumer"
version = "0.0.0"
edition = "2021"

[dependencies]
upigz = { path = "../upigz-0.1.5" }
MANIFEST
cp upigz-0.1.5/Cargo.lock consumer/Cargo.lock
for arm in g v; do
    export RUSTFLAGS=''
    if [[ "$arm" = v ]]; then export RUSTFLAGS='-C target-cpu=x86-64-v3'; fi
    cargo build --offline --release --manifest-path consumer/Cargo.toml --target-dir "target/dep-$arm"
    cp "target/dep-$arm/release/consumer" "dep-$arm-api"
done
