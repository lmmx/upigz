#!/usr/bin/env bash
# Builds one source of upigz two ways, outside the checkout.
#   build.sh DEST NAME SOURCE
# DEST gets NAME-d (the command), api-NAME-d and api-NAME-g (the library's caller), and launch.
#   d: the crate's own release profile, for x86-64-v3, as in every earlier qualification
#   g: an ordinary Cargo program that depends on the library, with nothing set (consumer/Cargo.toml)
set -euo pipefail
dest=$1 name=$2 source=$3
here=$(cd "$(dirname "$0")" && pwd)
drivers=$(cd "$here/../qual_0_1_4_v2" && pwd)
c="gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3"
$c -c "$drivers/proc_metrics.c" -o "$PWD/proc_metrics.o"
$c "$drivers/launch.c" -o "$dest/launch"

target=$PWD/cargo-$name-d
v3=(-C target-cpu=x86-64-v3)
RUSTFLAGS="${v3[*]}" cargo build --release --locked --manifest-path "$source/Cargo.toml" --target-dir "$target"
cp "$target/release/upigz" "$dest/$name-d"
rustc --edition=2021 -O "${v3[@]}" -C lto=fat -C codegen-units=1 -L "dependency=$target/release/deps" \
  --extern "upigz=$target/release/libupigz.rlib" -C link-arg="$PWD/proc_metrics.o" \
  "$drivers/driver.rs" -o "$dest/api-$name-d"

mkdir -p "consumer-$name/src"
cp "$here/consumer/Cargo.toml" "$source/Cargo.lock" "consumer-$name/"
cp "$drivers/driver.rs" "consumer-$name/src/main.rs"
ln -s "$source" "consumer-$name/upigz"
# (the lock file is the source's own, so both builds have its versions of the dependencies)
# (an empty RUSTFLAGS, so that the machine's own Cargo configuration adds no flags)
(cd "consumer-$name" && RUSTFLAGS='' cargo rustc --release --offline -- -C link-arg="$OLDPWD/proc_metrics.o")
cp "consumer-$name/target/release/consumer" "$dest/api-$name-g"
for package in crc32fast bytemuck; do
  grep -A1 "name = \"$package\"" "$source/Cargo.lock" | cmp - <(grep -A1 "name = \"$package\"" "consumer-$name/Cargo.lock")
done
"$dest/$name-d" --version
