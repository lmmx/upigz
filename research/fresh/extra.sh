#!/bin/bash
# Run after prepare.sh, from a clean copy (harness and model are separate).
set -euo pipefail
: "${LAB:?absolute scratch directory}"
D=$LAB/isal
mkdir -p "$D"
for name in libisal-dev libisal2; do
  f=${name}_2.31.1-1.1_amd64.deb
  [[ -f $LAB/$f ]] || curl -fsSL "https://deb.debian.org/debian/pool/main/libi/libisal/$f" -o "$LAB/$f"
done
(cd "$LAB" && sha256sum -c - <<'DIGESTS'
ded9bc96d2c795ad10499e83e70a62c68be81ffa87cc26abcfe882a1b56410a5  libisal-dev_2.31.1-1.1_amd64.deb
871f684c9b91c2534988c7534860443ce39900709e58cc1c0a2e655c920cb6a9  libisal2_2.31.1-1.1_amd64.deb
DIGESTS
)
for name in libisal-dev libisal2; do
  dpkg-deb -x "$LAB/${name}_2.31.1-1.1_amd64.deb" "$D"
done
export C_INCLUDE_PATH=$D/usr/include
export LIBRARY_PATH=$D/usr/lib/x86_64-linux-gnu
export LD_LIBRARY_PATH=$LIBRARY_PATH
cargo build --release --locked --manifest-path harness/Cargo.toml
harness/target/release/upigz_harness spectest 50
mkdir -p "$LAB/witness/research"
cp -r research/resource_model "$LAB/witness/research/"
git archive 31c27262c2daf3418be45b71641b6883ff6e1ae8 Cargo.lock Cargo.toml src README.md | tar xf - -C "$LAB/witness"
(
  cd "$LAB/witness/research/resource_model"
  cargo run --release -- witnesses target/storage_effects.json
  cmp evidence/storage_effects.json target/storage_effects.json
  sha256sum target/storage_effects.json
)
