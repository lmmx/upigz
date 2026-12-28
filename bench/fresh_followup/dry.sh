#!/usr/bin/env bash
# Local plumbing check only. No workstation entry, submit command or full run.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ "$#" = 0 ] || exit 2
B=bench/fresh_followup
C=target/i9-qual/corpus
mkdir -p target/m3a-fresh-dry
W=target/m3a-fresh-dry/$(date -u +%Y%m%dT%H%M%SZ)
mkdir "$W"
exec > >(tee -a "$W/console.log") 2>&1
trap 'bash bench/bundle.sh "$W"' EXIT
echo "DRY ONLY. No qualification or workstation approval."
git rev-parse HEAD > "$W/head.txt"
[ "$(git rev-parse HEAD:research/m3a_repaired)" = c948f69853b31ccef6704ab5fa18b7a4e51c9e9c ]
[ "$(git rev-parse HEAD:research/integration_candidate)" = 8214dcd680ab678a146ca40c05cb01e6cdfd2cc3 ]
[ "$(git rev-parse HEAD:.cargo)" = 1854a3f087a94d3d653b4b6e5c832e899b262079 ]
[ "$(git rev-parse HEAD:rust-toolchain.toml)" = 2531363066597da03db142233145f41d1ce1d143 ]
[ "$(bash bench/i9-m3a-digest.sh)" = 6dd72e54d4580a7ba871e2f866abb959eb2affe1612332812393485123018908 ]
[ -z "$(git status --porcelain --untracked-files=all -- research/m3a_repaired research/integration_candidate .cargo rust-toolchain.toml bench/physical{,_w5,_m3a} "$B")" ]
python3 -I "$B/fresh.py" plan > "$W/proposal.json"
sha256sum "$W/proposal.json" "$B"/{fresh.py,test_fresh.py,dry.sh} > "$W/design.sha256"
python3 -I bench/qual_corpus.py check "$C"
python3 -I research/w5_candidate/scripts/w5_corpus.py check "$C" heldout-docs
python3 -I "$B/test_fresh.py"
mkdir "$W/build"
for x in D J; do
    flags="-C target-cpu=x86-64-v3"
    if [ "$x" = J ]; then
        flags+=" -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
    fi
    target="$W-$x"
    mkdir "$target"
    RUSTFLAGS="$flags" cargo build -v --locked --release --manifest-path bench/physical_m3a/child/Cargo.toml \
        --target-dir "$target" 2> "$W/build-$x.txt"
    cp "$target/release/child" "$W/build/$x"
done
sha256sum "$W"/build/{D,J} > "$W/build.sha256"
python3 -I "$B/fresh.py" dry "$W/run" "$W/build" "$C"
(cd "$W/run" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
