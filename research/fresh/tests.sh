#!/bin/bash
set -euo pipefail
: "${LAB:?absolute scratch directory}"
bash research/fresh/extract.sh tested "$LAB/test-tree"
cd "$LAB/test-tree"
# Retain results without machine-local paths or noisy per-test interleaving.
run() {
    local tag=$1
    shift
    echo "$tag $*"
    if ! "$@" >"$LAB/$tag.log" 2>&1; then cat "$LAB/$tag.log"; return 1; fi
    grep -E 'test result:|Finished | valid, | refused' "$LAB/$tag.log" || :
}
rustc --version
cargo --version
run format cargo fmt --check
run default-clippy cargo clippy --locked --all-targets -- -D warnings
run docs env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked --all-features
run clippy cargo clippy --locked --all-features --all-targets -- -D warnings
run clippy-hint cargo clippy --locked --features large-pages --all-targets -- -D warnings
run msrv-check cargo +1.80.0 check --locked --all-targets
run default cargo test --locked
run hint-test cargo test --locked --features large-pages
run shared-test cargo test --locked --features shared-touch
run checked env UPIGZ_CASES=3000 UPIGZ_SEED=401 cargo test --locked --profile checked --features large-pages --test parity random_input -- --exact --nocapture
