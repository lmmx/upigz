#!/bin/bash
# Reconstruct the declined implementation without changing this checkout.
set -euo pipefail
case ${1:-} in
  timed) source=cfeb1d286f65064cd1cfacef8dd32eb6a17c3ff3 ;;
  tested) source=31c27262c2daf3418be45b71641b6883ff6e1ae8 ;;
  *) echo "usage: bash research/fresh/extract.sh timed|tested new-directory" >&2; exit 2 ;;
esac
dir=${2:?new destination required}
mkdir -- "$dir"
git archive "$source" .cargo rust-toolchain.toml Cargo.toml Cargo.lock README.md CHANGELOG.md LICENSE tests src |
  tar xf - -C "$dir"
