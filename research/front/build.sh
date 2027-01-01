#!/usr/bin/env bash
# Local VM only. Same D/J flags on the library, CLI and API driver.
set -euo pipefail
: "${S:?absolute scratch path}"
root=$(git rev-parse --show-toplevel)
driver=$root/bench/qual_0_1_4_v2
work=$S/grid
test "$(rustc --version | cut -d' ' -f2)" = 1.99.1
test "$#" -eq 2
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $S/base.crate" | sha256sum -c -
mkdir "$work"
cd "$work"
for name in cand cursor; do
  git -C "$root" archive "$1" src Cargo.lock Cargo.toml README.md tests | (mkdir "$name" && tar xf - -C "$name")
  git -C "$root" rev-parse "$1" "$1:src" "$1:Cargo.lock" "$1:Cargo.toml" >> source.txt
  cmp "$S/upigz-0.1.5/Cargo.lock" "$name/Cargo.lock"
  shift
done
gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 -c "$driver/proc_metrics.c" -o proc_metrics.o
gcc -O2 -DNDEBUG -Wall -Wextra -Wpedantic -march=x86-64-v3 "$driver/launch.c" -o launch
build_layout() {
  local layout=$1
  mkdir "$layout"
  cp launch "$layout/"
  flags=(-C target-cpu=x86-64-v3)
  if [[ $layout == J ]]; then
    flags+=(-C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp)
  fi
  for arm in base cand cursor; do
    src="$S/upigz-0.1.5"
    if [[ $arm != base ]]; then src="$work/$arm"; fi
    target="$work/cargo-$arm-$layout"
    RUSTFLAGS="${flags[*]}" cargo build --offline --release --locked --manifest-path "$src/Cargo.toml" --target-dir "$target"
    cp "$target/release/upigz" "$layout/upigz-$arm"
    rustc --edition=2021 -O "${flags[@]}" -C lto=fat -C codegen-units=1 \
      -L dependency="$target/release/deps" --extern "upigz=$target/release/libupigz.rlib" \
      -C link-arg="$work/proc_metrics.o" "$driver/driver.rs" -o "$layout/upigz-api-$arm"
    "$layout/upigz-$arm" --version
  done
  # The original qualification driver knows the base and cand filenames.
  mkdir "$layout/cursor"
  ln "$layout/launch" "$layout/cursor/launch"
  ln "$layout/upigz-cursor" "$layout/cursor/upigz-cand"
  ln "$layout/upigz-api-cursor" "$layout/cursor/upigz-api-cand"
}
build_layout D & ordinary=$!
build_layout J & aligned=$!
wait "$ordinary"
wait "$aligned"
sha256sum {D,J}/{upigz-*,launch,cursor/*}
