#!/bin/bash
# Use an empty directory outside the repository as cwd.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o upigz.crate
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  upigz.crate" | sha256sum -c -
tar xf upigz.crate
mkdir tagged
git -C "$root" archive 82faf6d60cc887c1d3dec695ffca30dd523f5ca1 src Cargo.lock | tar x -C tagged
diff -r upigz-0.1.5/src tagged/src
cmp upigz-0.1.5/Cargo.lock tagged/Cargo.lock
cargo +1.99.1 fetch --locked --manifest-path upigz-0.1.5/Cargo.toml
curl -fsSL https://pypi.org/pypi/upigz/0.1.5/json -o pypi.json
python3 - <<'PY'
import json, hashlib, urllib.request, zipfile, io, pathlib
u, = (u for u in json.load(open("pypi.json"))["urls"] if "linux" in u["filename"] and "x86_64" in u["filename"])
b = urllib.request.urlopen(u["url"]).read()
assert hashlib.sha256(b).hexdigest() == u["digests"]["sha256"] == "b49063c360e7e81f5005683cb8fd7a2568e942a1bdcc4944ef755bf8d243e135"
z = zipfile.ZipFile(io.BytesIO(b))
p = pathlib.Path("wheel")
p.write_bytes(z.read(next(n for n in z.namelist() if n.endswith("/upigz"))))
p.chmod(0o755)
PY
if ! python3 "$root/bench/ci_corpus.py" build data; then
    # Dated dumps expire. This is the qualification corpus mirror.
    git -C "$root" fetch --no-tags origin refs/heads/bench-data
    git -C "$root" show 9a76bfdeeed84de68fa05a8dd64de30a084acd74:wd-256.json.gz >data/wd-256.json.gz
    echo "630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13  data/wd-256.json.gz" | sha256sum -c -
    gzip -dc data/wd-256.json.gz >data/wd-256.json
fi
mkdir sil
bash "$root/bench/qual_0_1_4_v2/silesia.sh" https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip "$PWD/sil" "$PWD/data/silesia.gz"
cp sil/silesia.tar data/silesia
sha256sum -c "$root/research/generic015/inputs.sha256"
