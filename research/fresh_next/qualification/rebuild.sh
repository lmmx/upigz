#!/usr/bin/env bash
# Local reproduction in a separate checkout. No native timing experiment.
set -euo pipefail
test "$(git rev-parse HEAD)" = 425735463678fe6dfbd0bf342fc41b3b71e78b04
test -z "$(git status --porcelain)"
test ! -e target
dest=${1:?empty destination outside the checkout}
test ! -e "$dest"
mkdir "$dest"
{
    git rev-parse HEAD
    git rev-parse HEAD:research/fresh_next/src
    git rev-parse HEAD:research/fresh_next/tests
    python3 -I qualification/seal.py
    rustc -Vv
    cargo -V
    python3 -V
    valgrind --version
    uname -srm
    getconf PAGESIZE
} >"$dest/build.log"
cargo build --locked --offline --release --bins >>"$dest/build.log" 2>&1
sha256sum target/release/{fresh_next,cuts,qual} >"$dest/binaries.sha256"
python3 -B screen.py "$dest/parity" next,po,control 0
CUTS=160,192 python3 -B work.py "$dest/cuts" next,po wd-64 wd-256
sha256sum --check "$dest/binaries.sha256"
test -z "$(git status --porcelain)"
CARGO_NET_OFFLINE=true bash qualification/build.sh
python3 -I qualification/dry.py target/preflight "${CORP:?}" "$dest/dry"
sha256sum --check "$dest/binaries.sha256"
test -z "$(git status --porcelain)"
