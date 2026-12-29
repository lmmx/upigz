#!/bin/sh
# Run from this directory. Never writes into the checked-in evidence.
set -eu
export RUSTUP_TOOLCHAIN=1.99.1
export DEMAND_DATA=../../../target/demand
sh check.sh
python3 run.py
(
    cd "$DEMAND_DATA"
    rustc --edition=2021 --test probe.rs -o controls
    ./controls
)
for name in cells spans.csv cost.csv release.csv witness; do
    cmp "evidence/$name" "$DEMAND_DATA/$name"
done
for pair in synth:search report:summary bound:bounds early:early ledger:ledger; do
    file=${pair#*:}
    python3 "${pair%:*}.py" > "$DEMAND_DATA/$file"
    cmp "evidence/$file" "$DEMAND_DATA/$file"
done
sha256sum -c SHA256SUMS
