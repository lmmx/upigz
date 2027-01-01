#!/bin/bash
# Confirm results with an actual registry dependency and Cargo's patch mechanism.
set -eu
export RUSTUP_TOOLCHAIN=1.99.1 RUSTFLAGS=''
unset CARGO_ENCODED_RUSTFLAGS
mkdir -p registry/src
cp consumer/src/main.rs registry/src/
sed 's@{ path = "../upigz-0.1.5" }@"=0.1.5"@' consumer/Cargo.toml > registry/Cargo.toml
cp consumer/Cargo.lock registry/
cargo fetch --manifest-path registry/Cargo.toml "${@}"
grep -q '31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197' registry/Cargo.lock
cargo build --release --locked --offline --manifest-path registry/Cargo.toml --target-dir target/reg-g
cp target/reg-g/release/consumer reg-g-api
cp registry/Cargo.lock registry/original.lock
cat >>registry/Cargo.toml <<'PATCH'

[patch.crates-io]
upigz = { path = "../candidate/upigz-0.1.5" }
PATCH
cargo build --release --offline --manifest-path registry/Cargo.toml --target-dir target/fix-reg-g
cmp consumer/Cargo.lock registry/Cargo.lock
cp target/fix-reg-g/release/consumer fix-reg-g-api
