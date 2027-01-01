#!/bin/bash
# Follow other.sh. All arms use the consumer as root. Profiles differ
# only by Cargo settings, leaving the dependency's Cargo.toml untouched.
set -eu
export RUSTUP_TOOLCHAIN=1.99.1
unset CARGO_ENCODED_RUSTFLAGS
for arm in "$@"; do
    (
        export RUSTFLAGS=''
        case "$arm" in
            dep-g-j) export RUSTFLAGS='-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp' ;;
            one-g) export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 ;;
            fat-g) export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_LTO=fat ;;
            *) exit 1 ;;
        esac
        cargo build --offline --release --locked --manifest-path consumer/Cargo.toml --target-dir "target/$arm"
        cp "target/$arm/release/consumer" "$arm-api"
    )
done
