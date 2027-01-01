#!/usr/bin/env bash
# Run from a disposable checkout root. Raw observations in data/ are never replaced.
set -euo pipefail
export LC_ALL=C
B=research/owned-output
T=target/owned
export OWNED_RESULTS=$T/reproduction
mkdir -p "$OWNED_RESULTS"
R=$OWNED_RESULTS
test "$(git rev-parse v0.1.5^{commit})" = 82faf6d60cc887c1d3dec695ffca30dd523f5ca1
bash "$B/host.sh" > "$R/host.txt"
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$T/published.crate"
echo "31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197  $T/published.crate" | sha256sum -c -
tar xf "$T/published.crate" -C "$T"
diff -qr src "$T/upigz-0.1.5/src"
cmp Cargo.lock "$T/upigz-0.1.5/Cargo.lock"
python3 bench/ci_corpus.py build corpus
if ! test -f corpus/silesia.tar.gz; then
    mkdir -p corpus/silesia
    bash bench/qual_0_1_4_v2/silesia.sh https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip \
        "$PWD/corpus/silesia" "$PWD/corpus/silesia.tar.gz"
fi
python3 "$B/inputs.py"
python3 "$B/growth.py"
for f in inputs growth; do cmp "$T/$f.json" "$B/data/$f.json"; done
python3 "$B/build.py" diagD stockD stockJ diagJ overlapD overlapJ toggleD toggleJ accountD accountJ > "$R/hashes"
diff -qr "$T/stock/src" "$T/upigz-0.1.5/src"
cp -r tests "$T/overlap/"
cp "$T/inputs.json" "$T/growth.json" "$R/"
cargo test --locked --manifest-path "$T/overlap/Cargo.toml" > "$R/tests.log" 2>&1
rustc --edition=2021 -C target-cpu=x86-64-v3 -O "$B/pages.rs" -o "$T/pages"
bash "$B/pages.sh" > "$R/pages.txt"
python3 "$B/errors.py" > "$R/errors.jsonl"
for batch in price memory screen contract guards confirm ownership control; do
    python3 "$B/run.py" "$batch" > "$R/$batch.jsonl"
done
if [[ ${TRACE:-0} == 1 ]]; then
    python3 "$B/maps.py" > "$R/maps.jsonl"
    python3 "$B/analyze.py" maps
fi
python3 "$B/verify.py"
python3 "$B/summary.py" price
python3 "$B/analyze.py" pages screen contract guards memory confirm ownership control
