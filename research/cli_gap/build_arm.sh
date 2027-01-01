#!/usr/bin/env bash
# Build one source tree into DEST/TAG-{d,j,g} (CLI) and DEST/api-TAG-{d,j,g} (API driver) + launch.
set -euo pipefail
dest=$1 tag=$2 src=$3
repo=.
drivers=$repo/bench/qual_0_1_4_v2
consumer_toml=$repo/bench/qual_0_1_7/consumer/Cargo.toml
mkdir -p "$dest"

D_FLAGS="-C target-cpu=x86-64-v3"
J_FLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"

if [ ! -f "$dest/proc_metrics.o" ]; then
  gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 -c "$drivers/proc_metrics.c" -o "$dest/proc_metrics.o"
fi
if [ ! -f "$dest/launch" ]; then
  gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 "$drivers/launch.c" -o "$dest/launch"
fi

# Layout D (crate release profile, x86-64-v3)
t_d="$dest/target-$tag-d"
RUSTFLAGS="$D_FLAGS" cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "$t_d"
cp "$t_d/release/upigz" "$dest/$tag-d"
rustc --edition=2021 -O $D_FLAGS -C lto=fat -C codegen-units=1 \
  -L "dependency=$t_d/release/deps" \
  --extern "upigz=$t_d/release/libupigz.rlib" \
  -C link-arg="$dest/proc_metrics.o" \
  "$drivers/driver.rs" -o "$dest/api-$tag-d"

# Layout J (x86-64-v3 + 32-byte JCC alignment)
t_j="$dest/target-$tag-j"
RUSTFLAGS="$J_FLAGS" cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "$t_j"
cp "$t_j/release/upigz" "$dest/$tag-j"
rustc --edition=2021 -O $J_FLAGS -C lto=fat -C codegen-units=1 \
  -L "dependency=$t_j/release/deps" \
  --extern "upigz=$t_j/release/libupigz.rlib" \
  -C link-arg="$dest/proc_metrics.o" \
  "$drivers/driver.rs" -o "$dest/api-$tag-j"

# Generic CLI (default x86-64, no target-cpu) + ordinary Cargo consumer API (g)
t_g="$dest/target-$tag-g"
RUSTFLAGS="" cargo build --release --locked --manifest-path "$src/Cargo.toml" --target-dir "$t_g"
cp "$t_g/release/upigz" "$dest/$tag-g"

c_dir="$dest/consumer-$tag"
rm -rf "$c_dir"
mkdir -p "$c_dir/src"
cp "$consumer_toml" "$src/Cargo.lock" "$c_dir/"
cp "$drivers/driver.rs" "$c_dir/src/main.rs"
ln -s "$src" "$c_dir/upigz"
(cd "$c_dir" && RUSTFLAGS="" cargo rustc --release --offline -- -C link-arg="$dest/proc_metrics.o")
cp "$c_dir/target/release/consumer" "$dest/api-$tag-g"

"$dest/$tag-d" --version
