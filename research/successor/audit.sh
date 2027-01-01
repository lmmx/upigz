#!/bin/bash
# Offline audit of this research head. Does not invoke either decoder or any runner.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
export PYTHONDONTWRITEBYTECODE=1
R=research/successor
T=$(mktemp -d)
trap 'rm -rf -- "$T"' EXIT
release=82faf6d60cc887c1d3dec695ffca30dd523f5ca1
tools=36319fbcd16c8531236ad18d2784dff86f743d81
timed=1c7f3cbe742f36d300d1e7041529a561eccceb24
review=7e6f5214d44bc61c26e9f1a74f3c7d019be71d46
git merge-base --is-ancestor "$release" "$timed"
git merge-base --is-ancestor "$timed" "$review"
git merge-base --is-ancestor "$review" HEAD
test "$(git rev-parse "$release:src")" = e41cd979e57fbaff517f6beaa05e81945743b290
test "$(git rev-parse "$timed:src")" = 85aea99acbdabfc7b09e0b1085aeb89dc58a7d7e
test "$(git rev-parse "$review:src")" = 0166e3a7bdfb5cfa9dcb6cf75829755a03f38d6a
git diff --exit-code "$tools" "$release" -- src Cargo.lock
git diff --exit-code "$review" -- src
git diff --exit-code "$release" -- Cargo.toml Cargo.lock .cargo tests src/lib.rs src/main.rs bench/workstation-queue.txt
git diff "$release" -- src > "$T/kernel.diff"
if grep '^+.*unsafe' "$T/kernel.diff"; then
  exit 1
fi
sha256sum --quiet -c bench/i9-qual-group.frozen
sha256sum --quiet -c "$R/SHA256SUMS"
cut -c67- "$R/SHA256SUMS" | cmp - <(git ls-files "$R/data" | LC_ALL=C sort)
git archive "$tools" research/decode_budget research/resource_model/scripts bench/qual_0_1_5 bench/qual_0_1_4_v2 | tar xf - -C "$T"
P=$T/research/decode_budget
echo 'Source objects, frozen method and data hashes verified.'
python3 "$R/readback.py" "$P"
python3 "$R/critical.py" "$P" | cmp - "$R/data/critical.json"
python3 "$R/sensitivity.py" "$P" | cmp - "$R/data/sensitivity.json"
python3 "$R/account.py" "$P/evidence" | cmp - "$R/data/account.json"
python3 "$R/exposure.py" "$R/data/trace.jsonl.gz" | cmp - "$R/data/exposure.txt"
echo 'Model, stage dependencies, ordered states and cache totals verified.'
python3 "$R/verify.py" "$T" > "$T/screen.txt"
python3 "$R/breadth.py" "$T" "$T" "$R/data" 8 905 verify > "$T/cells.txt"
python3 "$R/flag.py" "$T" "$T" "$R/data" "$R/data/flags.log" > "$T/recheck.txt"
python3 "$R/crosscheck.py"
python3 "$R/tables.py" | cmp - "$R/RESULTS.md"
python3 "$R/pressure.py" "$R/data/pressure"
python3 -I -B bench/qual_group/test_qual_group.py
echo 'Screens, 40 guard cells, recheck, pressure records and protocol tests verified.'
echo 'No qualification. Preserve both the Silesia concern and the pressure failures.'
