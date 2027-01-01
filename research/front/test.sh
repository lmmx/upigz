#!/usr/bin/env bash
# Each is an archive of the corresponding exact source used by build.sh.
set -euo pipefail
: "${S:?}" "${R:?}"
check_arm() {
  local arm=$1
  cd "$S/grid/$arm"
  export RUSTFLAGS='-C target-cpu=x86-64-v3'
  rustc -Vv
  cargo fmt --check
  cargo clippy --offline --locked --all-targets -- -D warnings
  RUSTDOCFLAGS='-D warnings' cargo doc --offline --locked --no-deps
  cargo test --offline --locked
  cargo test --offline --locked --release
  # Independent generic-target check on x86-64 with no workspace config.
  RUSTFLAGS='' cargo test --locked --offline --lib
}
for arm in cursor cand; do
  (check_arm "$arm") > "$R/data/test-$arm.log" 2>&1
  # Drop only Cargo's final empty line to keep the text log diff clean.
  sed -i '$ { /^$/d; }' "$R/data/test-$arm.log"
  grep 'test result:' "$R/data/test-$arm.log"
done
