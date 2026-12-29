#!/usr/bin/env bash
# Two independent empty targets at a fixed source location. No decoder runs.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
test "$(pwd -P)" = "$root/research/fresh_next"
git diff --exit-code dcee5fd8ca43ff7ae0cde6ef472a18a648b40b25 -- src tests .cargo Cargo.lock Cargo.toml
python3 -I qualification/verify.py >/dev/null
out=${1:?new path outside the repository}
mkdir "$out"
out=$(cd "$out" && pwd -P)
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
for key in a b; do
    dest="$out/$key"
    mkdir -p "$dest/records" "$dest/bin"
    {
        git rev-parse HEAD
        git rev-parse HEAD:research/fresh_next/src HEAD:research/fresh_next/tests
        pwd -P
        printf 'target %s\n' "$dest"
        rustc -Vv
        cargo -V
        ld --version | head -1
        cargo build --locked --offline --release --bins --target-dir "$dest/D"
        RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp" \
            cargo build --locked --offline --release --bin qual --target-dir "$dest/J"
    } >"$dest/records/build.log" 2>&1
    cp "$dest/D/release/qual" "$dest/bin/D"
    cp "$dest/J/release/qual" "$dest/bin/J"
    (cd "$dest/D/release" && sha256sum fresh_next cuts qual) >"$dest/records/digests.sha256"
    python3 -I qualification/layout.py "$dest/bin" >"$dest/records/layout.json"
done
for key in a b; do
    sed 's@target/release/@@' data/chosen/binaries.sha256 | diff - "$out/$key/records/digests.sha256"
    cmp data/dry/layout.json "$out/$key/records/layout.json"
done
echo 'Both builds match the selected binaries and layout.'
