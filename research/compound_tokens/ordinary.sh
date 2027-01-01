#!/usr/bin/env bash
# Same loaded-input caller, now in a separate generic consumer's default Cargo profile.
set -euo pipefail
work=$(realpath "$1")
shift
test "$(rustc -V | cut -d' ' -f2)" = 1.99.1
root=$(git rev-parse --show-toplevel)
drivers=$root/bench/qual_0_1_4_v2
gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 -c "$drivers/proc_metrics.c" -o "$work/ordinary-metrics.o"
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET CARGO_TARGET_DIR
for name in "$@"; do
    src=$work/artifacts/$name
    dest=$work/ordinary-$name
    mkdir "$dest"
    mkdir "$dest/src"
    cp "$drivers/driver.rs" "$dest/src/main.rs"
    cp "$src/Cargo.lock" "$dest/"
    ln -s "$src" "$dest/upigz"
    (
        cd "$dest"
        cat > Cargo.toml <<'TOML'
[package]
name = "consumer"
version = "0.0.0"
edition = "2021"
publish = false
[dependencies]
upigz = { path = "upigz" }
[workspace]
exclude = ["upigz"]
TOML
        RUSTFLAGS='' cargo rustc --release --offline -- -C link-arg="$work/ordinary-metrics.o"
        for package in crc32fast cfg-if bytemuck; do
            grep -A1 "name = \"$package\"" "$src/Cargo.lock" | cmp - <(grep -A1 "name = \"$package\"" Cargo.lock)
        done
        cp target/release/consumer "$work/bin/api-$name-g"
        sha256sum "$work/bin/api-$name-g"
    )
done
