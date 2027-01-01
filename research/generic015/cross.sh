#!/bin/bash
# Compile only. Inspect upigz when it is a dependency of an ordinary release build.
set -eu
export RUSTUP_TOOLCHAIN=1.99.1 RUSTFLAGS=''
unset CARGO_ENCODED_RUSTFLAGS
for src in . candidate; do
    (
        cd "$src"
        mkdir -p cross/src
        cp consumer/{Cargo.toml,Cargo.lock} cross/
        echo 'pub use upigz::Decoder;' > cross/src/lib.rs
        for target in aarch64-unknown-linux-gnu i686-unknown-linux-gnu; do
            cargo build --locked --offline --release --lib --target "$target" --manifest-path cross/Cargo.toml --target-dir cross/objects
        done
    )
done
export LC_ALL=C
for file in {,candidate/}cross/objects/*gnu/release/deps/libupigz*.rlib; do
    echo "$file"
    ar t "$file" | awk '/rcgu.o$/ {n++} END {print n,"object files"}'
    readelf -rW "$file" | awk '
        /^Relocation section/ {
            hot = /\.text\..*(TokenDecoder4body|6replay6replay)\047 at/
            if (hot) print
        }
        hot && /memmove/ {print}
    '
done
