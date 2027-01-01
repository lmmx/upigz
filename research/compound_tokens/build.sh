#!/usr/bin/env bash
# Use the release comparison caller, compiler and two code layouts.
set -euo pipefail
work=$(realpath "$1")
name=$2
rev=$(git rev-parse "$3^{commit}")
root=$(git rev-parse --show-toplevel)
test "$(rustc -V | cut -d' ' -f2)" = 1.99.1
mkdir -p "$work/bin" "$work/artifacts"
dest=$work/artifacts/$name
mkdir "$dest"
git archive "$rev" src Cargo.lock Cargo.toml README.md tests LICENSE | tar -xC "$dest"
printf '%s %s\n' "$rev" "$(git rev-parse "$rev:src")" > "$work/bin/$name.id"
cd "$work"
CARGO_NET_OFFLINE=true bash "$root/bench/qual_0_1_6/build.sh" "$work/bin" "$name" "$dest"
