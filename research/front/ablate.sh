#!/usr/bin/env bash
# Keep the representation and emission, suppress pair construction only.
set -euo pipefail
: "${S:?}" "${P:?}"
mkdir "$S/single"
cp -r "$1/src" "$1/Cargo.toml" "$1/Cargo.lock" "$S/single"
sed -i 's/^                join_literals(\&mut self.lit);/                \/\/ singleton diagnostic/' "$S/single/src/decode/tokens.rs"
grep -q 'singleton diagnostic' "$S/single/src/decode/tokens.rs"
bash "$P/stages.sh" "$S/single" "$S/st-single" "$S/single-stages"
bash "$P/build.sh" single D "$S/single"
