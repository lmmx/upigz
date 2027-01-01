#!/bin/bash
# Run from the research checkout with a new absolute workspace parent.
set -euo pipefail
: "${LAB:?set LAB to a new absolute directory ending in /lab}"
[[ $LAB == /*/lab ]]
S=${LAB%/lab}
mkdir -p "$S"
mkdir "$LAB" "$S/corpus" "$S/sil"
git show 9a76bfdeeed84de68fa05a8dd64de30a084acd74:wd-256.json.gz >"$S/corpus/wd-256.gz"
bash bench/compete/silesia.sh https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip "$S/sil" "$S/corpus/silesia.gz" gzip
for name in wd-256 silesia; do
    gzip -dc "$S/corpus/$name.gz" > "$S/corpus/$name.raw"
done
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$S/pkg"
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $S/pkg" | sha256sum -c
tar xf "$S/pkg" -C "$S"
base=$S/upigz-0.1.5
grep -q '82faf6d60cc887c1d3dec695ffca30dd523f5ca1' "$base/.cargo_vcs_info.json"
mkdir "$LAB/tag" "$LAB/arms"
git archive 82faf6d60cc887c1d3dec695ffca30dd523f5ca1 src Cargo.lock | tar xf - -C "$LAB/tag"
git archive cfeb1d2 Cargo.toml Cargo.lock src README.md tests | tar xf - -C "$LAB/arms"
diff -qr "$base/src" "$LAB/tag/src"
cmp "$base/Cargo.lock" "$LAB/tag/Cargo.lock"
R=research/fresh
gcc -O2 -march=x86-64-v3 bench/qual_0_1_4_v2/launch.c -o "$LAB/launch"
gcc -Wall -Wextra -O2 "$R/disable.c" -o "$LAB/disable"
bash "$R/build.sh" "$base" base
FEATURES=large-pages bash "$R/build.sh" "$LAB/arms" hint
FEATURES=shared-touch bash "$R/build.sh" "$LAB/arms" share
cp -r "$base" "$LAB/probe"
python3 "$R/probe.py" "$LAB/probe"
bash "$R/build.sh" "$LAB/probe" probe D
