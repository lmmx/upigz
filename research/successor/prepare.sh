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
python3 - "$S" "$T" <<'PY2'
import json, sys, hashlib
from pathlib import Path
s,tools=map(Path,sys.argv[1:])
sys.path.insert(0,str(tools/"bench/qual_0_1_5"))
from protocol import CORPORA
assert __debug__
vcs=json.loads((s/"upigz-0.1.5/.cargo_vcs_info.json").read_text())
assert vcs=={"git":{"sha1":"82faf6d60cc887c1d3dec695ffca30dd523f5ca1"},"path_in_vcs":""}
for name, spec in CORPORA.items():
    for suffix,field in [("gz","gzip"),("raw","decoded")]:
        with (s/"corpus"/f"{name}.{suffix}").open("rb") as f:
            assert hashlib.file_digest(f,"sha256").hexdigest()==spec[field+"_sha256"]
PY2
diff -qr "$S/upigz-0.1.5/src" "$T/src"
cmp "$S/upigz-0.1.5/Cargo.lock" "$T/Cargo.lock"
cargo fetch --locked --manifest-path "$S/upigz-0.1.5/Cargo.toml"
for rev in review:7e6f5214d44bc61c26e9f1a74f3c7d019be71d46 root:0e170328c974479542b666f85dd38f9ae677ad6b pack:ab8664947bdaa6f057454a55b092cd9c93a2ce71 emit:5f8ba3d37ffe991a341973c477527701b96159bd combo:1c7f3cbe742f36d300d1e7041529a561eccceb24; do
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
# The snapshot-only ablation predated rustfmt. Restore its original source spans.
s=over.read_text()
s=s.replace('    snapshot(block, WINDOW, len, WINDOW - source);\n','    snapshot(block, WINDOW, len, WINDOW-source);\n')
s=s.replace('            if len <= j + 64 {\n                break;\n            }\n        }\n    } else {\n        overlap(block, at, len, dist);\n    }\n','            if len <= j + 64 { break; }\n        }\n    } else { overlap(block,at,len,dist); }\n')
s=s.replace('fn overlap<T: Copy>(block: &mut [T], at: usize, len: usize, dist: usize) {\n    let source = at - dist;\n','fn overlap<T: Copy>(block:&mut [T], at:usize,len:usize,dist:usize) {\n    let source=at-dist;\n')
over.write_text(s)
import hashlib
assert hashlib.sha256(over.read_bytes()).hexdigest()=="085333fd6029680a6b8017b2049f3aff6f8d2f84643e0c0d0e80a1ee446e74e8"
PY
P="$T/research/decode_budget"
for layout in D J; do
 bash "$P/build.sh" base "$layout" "$S/upigz-0.1.5"
 bash "$P/build.sh" combo "$layout" "$S/combo"
 bash "$P/build.sh" review "$layout" "$S/review"
done
for a in root over pack pairs emit; do bash "$P/build.sh" "$a" D "$S/$a"; done
bash "$P/stages.sh" "$S/upigz-0.1.5" "$S/st-base" "$S/base-stages"
for a in root over pack combo emit; do bash "$P/stages.sh" "$S/$a" "$S/st-$a" "$S/$a-stages"; done
# Replay the original API driver filename in file! and panic metadata.
# The bin/ history programs already use paths relative to their worktree.
bash research/successor/check.sh "$T" "$S/combo" guard
bash research/successor/check.sh "$T" "$S/review" guard-review
python3 research/successor/binaries.py "$S"
python3 research/successor/identity.py "$S"
