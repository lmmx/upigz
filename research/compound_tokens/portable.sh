#!/usr/bin/env bash
# Rebuild pinned archive trees, outside the checkout and its .cargo/config.
# Use the locally cached dependencies even when two Cargo versions have
# different sparse-index directories. These are separate from timing binaries.
set -euo pipefail
work=$(realpath "$1")
shift
test "$#" -gt 0
root=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d "$work/portable.XXXXXXXX")
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET RUSTFLAGS CARGO_TARGET_DIR
export CARGO_NET_OFFLINE=true
targets=(i686-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-pc-windows-msvc)
cd "$tmp"
rustc +1.80.0 -V
rustc +1.99.1 -V
cargo +1.99.1 vendor --offline --locked --manifest-path "$root/Cargo.toml" "$tmp/vendor" > "$tmp/sources.toml"
for arm in "$@"; do
    read -r rev src < "$work/bin/$arm.id"
    test "$(git -C "$root" rev-parse "$rev:src")" = "$src"
    printf '%s %s %s\n' "$arm" "$rev" "$src"
    mkdir "$arm"
    git -C "$root" archive "$rev" src tests Cargo.toml Cargo.lock README.md LICENSE | tar -xC "$arm"
    (
        cd "$arm"
        cargo +1.80.0 --config "$tmp/sources.toml" build --offline --locked
        printf '1.80.0 build '
        target/debug/upigz --version
        for target in "${targets[@]}"; do
            cargo +1.99.1 --config "$tmp/sources.toml" check --locked --offline --all-targets --target "$target"
            printf '1.99.1 check all targets %s\n' "$target"
        done
        RUSTDOCFLAGS='-D warnings' cargo +1.99.1 --config "$tmp/sources.toml" doc --no-deps --locked --offline
        echo '1.99.1 rustdoc -D warnings'
    )
done
