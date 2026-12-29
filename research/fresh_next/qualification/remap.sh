#!/usr/bin/env bash
# Compare stable source paths in a fresh output tree. Local checks only.
set -euo pipefail
lab=$(pwd -P)
root=$(git rev-parse --show-toplevel)
test "$lab" = "$root/research/fresh_next"
out=${1:?fresh output path}
test ! -e "$out"
mkdir "$out"
out=$(cd "$out" && pwd -P)
mkdir "$out/records" "$out/bin"
r="$out/records"
{
    git rev-parse HEAD
    git rev-parse HEAD:research/fresh_next/src HEAD:research/fresh_next/tests
    git diff --exit-code dcee5fd8ca43ff7ae0cde6ef472a18a648b40b25 -- src tests Cargo.lock Cargo.toml .cargo
    rustc -Vv
    cargo -V
    ld --version | head -1
    objcopy --version | head -1
    uname -srm
} >"$r/build.log"
unset RUSTFLAGS
flags=$'-C\x1ftarget-cpu=x86-64-v3\x1f'"--remap-path-prefix=$root=/src/upigz"
for layout in D J; do
    if test "$layout" = D; then
        export CARGO_ENCODED_RUSTFLAGS="$flags"
        bins=(--bins)
        save=(fresh_next cuts qual)
    else
        export CARGO_ENCODED_RUSTFLAGS="$flags"$'\x1f-C\x1fllvm-args=-x86-align-branch-boundary=32\x1f-C\x1fllvm-args=-x86-align-branch=fused+jcc+jmp'
        bins=(--bin qual)
        save=(qual)
    fi
    printf '%s\n' "$CARGO_ENCODED_RUSTFLAGS" | tr '\037' '\n' >"$r/flags-$layout"
    cargo build --offline --locked --release "${bins[@]}" --target-dir "$out/$layout" >>"$r/build.log" 2>&1
    for bin in "${save[@]}"; do
        path="$out/$layout/release/$bin"
        cp "$path" "$out/bin/$layout-$bin"
        objcopy --dump-section ".text=$out/bin/$layout-$bin.text" "$path" "$out/section-copy"
    done
    cp "$out/$layout/release/qual" "$out/bin/$layout"
done
(cd "$out/bin" && sha256sum [DJ]-*) >"$r/digests.sha256"
