#!/usr/bin/env bash
# Use a new scratch directory. This is the only input acquisition step.
set -euo pipefail
: "${S:?}" "${R:?}"
[[ $S == /* ]]
root=$(git rev-parse --show-toplevel)
mkdir "$S/corpus" "$S/sil" "$S/tag"
curl -fsSL --retry 3 https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$S/base.crate"
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $S/base.crate" | sha256sum -c -
tar -xzf "$S/base.crate" -C "$S"
tag=82faf6d60cc887c1d3dec695ffca30dd523f5ca1
git archive "$tag" src tests Cargo.toml Cargo.lock | tar xf - -C "$S/tag"
grep -q "$tag" "$S/upigz-0.1.5/.cargo_vcs_info.json"
diff -qr "$S/tag/src" "$S/upigz-0.1.5/src"
diff -qr "$S/tag/tests" "$S/upigz-0.1.5/tests"
cmp "$S/tag/Cargo.lock" "$S/upigz-0.1.5/Cargo.lock"
cmp "$S/tag/Cargo.toml" "$S/upigz-0.1.5/Cargo.toml.orig"
git show 9a76bfdeeed84de68fa05a8dd64de30a084acd74:wd-256.json.gz > "$S/corpus/wd-256.gz"
bash "$root/bench/compete/silesia.sh" https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip "$S/sil" "$S/corpus/silesia.gz" gzip
for f in wd-256 silesia; do
  gzip -dc "$S/corpus/$f.gz" > "$S/corpus/$f.raw"
done
(cd "$S" && grep -E '^[a-f0-9]{64}  (corpus/|base.crate)' "$R/data/host.txt" | sha256sum -c -)
cargo fetch --locked
cargo fetch --manifest-path "$S/upigz-0.1.5/Cargo.toml" --locked
