#!/bin/bash
# Local dry binaries only. Run in research/fresh_next.
set -euo pipefail
mkdir -p target/preflight
export RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo build --locked --release --bin qual
cp target/release/qual target/preflight/D
export RUSTFLAGS="$RUSTFLAGS -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
cargo build --locked --release --bin qual --target-dir target/aligned
cp target/aligned/release/qual target/preflight/J
