#!/usr/bin/env bash
# Optional repeat of development probes in a disposable checkout with an empty data directory.
set -euo pipefail
: "${S:?}" "${P:?}" "${R:?}" "${G:?}"
test ! -e "$R/data/base-wd-256.cg.gz"
mkdir -p "$R/data"
export RUSTFLAGS='-C target-cpu=x86-64-v3'
bash "$P/stages.sh" "$S/upigz-0.1.5" "$S/st-base" "$S/base-stages"
bash "$P/stages.sh" "$G" "$S/st-group" "$S/group-stages"
bash "$P/build.sh" base D "$S/upigz-0.1.5"
bash "$R/probe.sh" reference base group group base
bash "$R/cache.sh" base
python3 "$R/inspect_work.py" base-wd-256 base-silesia > "$R/data/before.json"
python3 "$R/structure.py" > "$R/data/structure.txt"
python3 "$R/density.py" > "$R/data/density.txt"
arm_probe() {
    local arm=$1 id=$2 other=$3
    local source=$S/source-$arm
    mkdir "$source"
    git archive "$id" src Cargo.lock Cargo.toml tests README.md | tar xf - -C "$source"
    (cd "$source" && cargo test --locked --offline --lib)
    bash "$P/stages.sh" "$source" "$S/st-$arm" "$S/$arm-stages"
    bash "$P/build.sh" "$arm" D "$source"
    if [[ $arm == packed ]]; then
        bash "$R/ablate.sh" "$source"
        bash "$R/cache.sh" single
    fi
    bash "$R/probe.sh" "$arm" base "$other" "$arm" "$arm" "$other" base
    bash "$R/cache.sh" "$arm"
    local log=$arm
    if [[ $arm == length ]]; then
        log=length-alone
        bash "$R/probe.sh" "$log" base "$other" "$arm" "$arm" "$other" base
    fi
    python3 "$R/model.py" "$log.log" "$arm" > "$R/data/$arm-model.json"
}
arm_probe packed 3d62f35f72eebca309f08491bba43483dd2ee4cf single
arm_probe turn c6bbdb8bc4e9df60ebeedce4f3bf87fbe90ad680 packed
arm_probe split 4fb62f9038c264c33faf1a28543f31a2073c651a packed
python3 "$R/phases.py" base "$S/upigz-0.1.5"
python3 "$R/phases.py" group "$G"
python3 "$R/phases.py" split "$S/source-split"
bash "$R/probe.sh" clocks base-clock group-clock split-clock split-clock group-clock base-clock
arm_probe cursor a6774aa2d629058fbe63b6c21f009ae1154cb869 split
taskset -c 0-3 python3 "$P/screen.py" "$S" "$R/data/first.jsonl" packed split cursor --layouts D \
    --cells wd-256:stream:4 wd-256:stream:16 wd-256:stream:20 silesia:stream:16 --pairs 6 --seed 1071 --aa
python3 "$P/errors.py" "$S/upigz-0.1.5" "$S/source-cursor" "$S/error-cursor" > "$R/data/errors-cursor.json"
arm_probe length dd3e12f55403cde66e4bab95bc5c473de947967b cursor
arm_probe fields 14aff53850cde0b7bb994ccff8d331e9abf6b732 cursor
arm_probe count fb6277c82e2963e75f5571e18856c48aabb42c3b cursor
arm_probe runway cb5bb6fbfa496d9948d0116008ca28b30083f52f cursor
taskset -c 0-3 python3 "$P/screen.py" "$S" "$R/data/second.jsonl" cursor runway --layouts D \
    --cells wd-256:stream:4 wd-256:stream:16 silesia:stream:4 silesia:stream:16 --pairs 8 --seed 1091 --aa
