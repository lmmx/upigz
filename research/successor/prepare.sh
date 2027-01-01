#!/bin/bash
# New absolute scratch root. Run from the repository with the pinned toolchain.
set -euo pipefail
: "${S:?set an absolute path}"
[[ $S == /* ]]
mkdir "$S"
T="$S/tools"
mkdir "$T" "$S/corpus" "$S/sil"
git archive 36319fbcd16c8531236ad18d2784dff86f743d81 | tar xf - -C "$T"
git show 9a76bfdeeed84de68fa05a8dd64de30a084acd74:wd-256.json.gz > "$S/corpus/wd-256.gz"
bash "$T/bench/compete/silesia.sh" https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip "$S/sil" "$S/corpus/silesia.gz" gzip
for name in wd-256 silesia; do
 gzip -dc "$S/corpus/$name.gz" > "$S/corpus/$name.raw"
done
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$S/base.crate"
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $S/base.crate" | sha256sum -c
tar xf "$S/base.crate" -C "$S"
diff -qr "$S/upigz-0.1.5/src" "$T/src"
cmp "$S/upigz-0.1.5/Cargo.lock" "$T/Cargo.lock"
cargo fetch --locked --manifest-path "$S/upigz-0.1.5/Cargo.toml"
for rev in root:0e170328c974479542b666f85dd38f9ae677ad6b pack:ab8664947bdaa6f057454a55b092cd9c93a2ce71 emit:5f8ba3d37ffe991a341973c477527701b96159bd combo:1c7f3cbe742f36d300d1e7041529a561eccceb24; do
 dir="$S/${rev%:*}"
 mkdir "$dir"
 git archive "${rev#*:}" src tests Cargo.toml Cargo.lock README.md | tar xf - -C "$dir"
done
cp -r "$S/combo" "$S/pairs"
cp "$T/src/decode/replay.rs" "$S/pairs/src/decode/"
cp -r "$S/pack" "$S/over"
python3 - "$T/src/decode/replay.rs" "$S/over/src/decode/replay.rs" <<'PY'
from pathlib import Path
import sys
base,over=map(Path,sys.argv[1:])
def tail(s):
    return s[s.index('#[inline(always)]\nfn copy_match_u8'):]
over.write_text(over.read_text().removesuffix(tail(over.read_text()))+tail(base.read_text()))
PY
P="$T/research/decode_budget"
for layout in D J; do
 bash "$P/build.sh" base "$layout" "$S/upigz-0.1.5"
 bash "$P/build.sh" combo "$layout" "$S/combo"
done
for a in root over pack pairs emit; do bash "$P/build.sh" "$a" D "$S/$a"; done
bash "$P/stages.sh" "$S/upigz-0.1.5" "$S/st-base" "$S/base-stages"
for a in root over pack combo emit; do bash "$P/stages.sh" "$S/$a" "$S/st-$a" "$S/$a-stages"; done
bash research/successor/check.sh "$T" "$S/combo" guard
