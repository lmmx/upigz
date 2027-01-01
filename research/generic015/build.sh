#!/bin/bash
# Run outside the checkout, from the directory containing upigz-0.1.5/
set -eu
here=$(dirname "$(realpath "$0")")
unset CARGO_ENCODED_RUSTFLAGS
export RUSTUP_TOOLCHAIN=1.99.1
for arm in "$@"; do
    case ${arm%-j} in
        g) flags="" ;;
        v) flags="-C target-cpu=x86-64-v3" ;;
        n) flags="-C target-cpu=native" ;;
        b) flags="-C target-feature=+bmi2" ;;
        a) flags="-C target-feature=+avx2" ;;
        ab) flags="-C target-feature=+avx2,+bmi2" ;;
        m) flags="-C target-cpu=x86-64-v3 -C target-feature=-bmi2" ;;
        *) exit 1 ;;
    esac
    if [[ $arm = *-j ]]; then
        flags+=" -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"
    fi
    dir="target/$arm"
    export RUSTFLAGS="$flags"
    cargo build --offline --locked --release --manifest-path upigz-0.1.5/Cargo.toml --target-dir "$dir"
    cp "$dir/release/upigz" "$arm"
    # shellcheck disable=SC2086
    rustc --edition=2021 -O -C lto=fat -C codegen-units=1 $flags \
        -L "dependency=$dir/release/deps" --extern "upigz=$dir/release/libupigz.rlib" \
        "$here/driver.rs" -o "$arm-api"
    sha256sum "$arm" "$arm-api"
done
