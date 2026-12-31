#!/bin/bash
# Run the original resource counter on digest-checked files, outside production.
set -euo pipefail
root=$(cd "$(dirname "$0")"/../.. && pwd)
work=$1
corpus=$2
dest=$3
mkdir "$work"
cp -r "$root"/research/resource_model/{Cargo.lock,Cargo.toml,src} "$work/"
sed -i "s|path = \"../..\"|path = \"$root\"|" "$work/Cargo.toml"
sed -i 's/^fn main()/fn standard_main()/' "$work/src/main.rs"
cat "$root/research/decode_budget/ledger.rs" >> "$work/src/main.rs"
echo 'fn main() {exact_ledger()}' >> "$work/src/main.rs"
cargo build --manifest-path "$work/Cargo.toml" --release --locked --offline
for f in wd-256 silesia; do
  "$work/target/release/upigz-resource-model" "$corpus/$f.gz" "$corpus/$f.raw" > "$dest/$f-ledger.json"
done
