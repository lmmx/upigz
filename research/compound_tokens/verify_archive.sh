#!/usr/bin/env bash
# Offline. No builds, new timings, changes to source, remote access or workstation commands.
# From the root of a full research checkout. Pass the published .crate to verify the release too.
set -euo pipefail
P=research/compound_tokens
export PYTHONDONTWRITEBYTECODE=1
compare_report() {
    local document=$1 script=$2
    shift 2
    python3 "$P/$script.py" "$@" | diff -u "$P/$document" -
    printf 'Recomputed %s\n' "$document"
}
test "$#" -le 1
test "$(git rev-parse HEAD:src)" = c1cd2d3a859677f8ea982ce49a71d5ed61e2e63b
git diff --exit-code 1f1d9166609471bdb29802d959895e801dbdd553 HEAD -- src Cargo.toml Cargo.lock tests
git diff --exit-code 8e0b991e24758fcd5c908270e6d4a004c84fb09d HEAD -- Cargo.toml Cargo.lock tests src/decode/direct.rs bench
# Check the isolated blobs and prove that the combined source uses exactly those edits.
release=8e0b991e24758fcd5c908270e6d4a004c84fb09d
r1=75d97a66e29b4632374cdddff48757bc9ce7d06f
s1=8bfbe671b5101ebe9e6b27f0498216656c6392b4
test "$(git diff --name-only "$release" "$r1" -- src)" = src/decode/replay.rs
test "$(git diff --name-only "$release" "$s1" -- src)" = src/decode/tokens.rs
test "$(git diff --name-only "$r1" HEAD -- src)" = src/decode/tokens.rs
test "$(git diff --name-only "$s1" HEAD -- src)" = src/decode/replay.rs
git diff --exit-code "$r1" HEAD -- src/decode/replay.rs
git diff --exit-code "$s1" HEAD -- src/decode/tokens.rs
if test "$#" = 1; then
    compare_report data/published.json published "$1"
    compare_report data/release.json curve
    compare_report data/model16.json read_model
    compare_report data/i9-read.json hardware
    compare_report data/i9-prices.json i9_prices
    compare_report data/c13-followon.txt followon
    compare_report data/c13-budget-review.txt followon --review
else
    printf '%s\n' 'Guest archive only. Pass the .crate with v0.1.6 and full master and evidence histories present to include the physical release records.'
fi
python3 "$P/audit.py"
python3 "$P/pressure_audit.py"
python3 "$P/boundary_audit.py"
compare_report RESULTS.md scorecard
compare_report C8-sensitivity.md sensitivity c8-confirm c8 center r1 s1 --targets
compare_report C8-targets-sensitivity.md sensitivity c8-targets c8 center r1 s1
compare_report C8-rates.md rates c8 c8-targets c8-confirm c8-grid
compare_report C8-intervals.svg intervals
compare_report C8-control-rates.md rates c8 c8-one c8-members c8-ordinary
compare_report C8-repeats.md replication c8 r1
compare_report CONSISTENCY.md consistency
compare_report CONTROL-DETAIL.md control_summary
PYTHONPATH="$P" python3 -c 'from recipe import recipe, RUNS; recipe(RUNS)' | bash -n
printf '%s\n' 'Verified archive and rebuild script syntax. Recorded failures remain failures.'
