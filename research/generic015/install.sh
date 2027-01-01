#!/bin/bash
# Check the locally installed command against the timed build.
set -eu
unset CARGO_ENCODED_RUSTFLAGS
export RUSTUP_TOOLCHAIN=1.99.1
for arm in g v; do
    export RUSTFLAGS=''
    if [[ "$arm" = v ]]; then export RUSTFLAGS='-C target-cpu=x86-64-v3'; fi
    cargo install --offline --locked --path upigz-0.1.5 --root "install-$arm" --target-dir "target/install-$arm"
    sha256sum "$arm" "install-$arm/bin/upigz"
    cmp "$arm" "install-$arm/bin/upigz"
done
