#!/usr/bin/env bash
# Builds one source of upigz for bench/qual_0_1_10, outside the checkout.
#   build.sh DEST NAME SOURCE
# DEST gets:
#   NAME-d      the crate's own release CLI for x86-64-v3
#   NAME-g      the crate's own release CLI for generic x86-64 (empty RUSTFLAGS)
#   api-NAME-d  the library caller built with the crate's profile for x86-64-v3
#   api-NAME-g  an ordinary Cargo consumer of the library (empty RUSTFLAGS)
#   launch      the standard spawner (qual_0_1_4_v2/launch.c)
#   launch_cli  the CLI spawner supporting regular-file stdin and TTFB (launch_cli.c)
set -euo pipefail
dest=$1 name=$2 source=$3
here=$(cd "$(dirname "$0")" && pwd)

bash "$here/../qual_0_1_7/build.sh" "$dest" "$name" "$source"

c="gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3"
$c "$here/launch_cli.c" -o "$dest/launch_cli"

target_g=$PWD/cargo-$name-g
RUSTFLAGS='' cargo build --release --locked --manifest-path "$source/Cargo.toml" --target-dir "$target_g"
cp "$target_g/release/upigz" "$dest/$name-g"
"$dest/$name-g" --version
