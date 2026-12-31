#!/bin/bash
set -euo pipefail
export CARGO_NET_OFFLINE=true
tools=$1
src=$2
tag=$3
work=$S/$tag
mkdir "$work"
(
 cd "$work"
 bash "$tools/bench/qual_0_1_5/build.sh" "$work" "$tools/bench/qual_0_1_4_v2" "$S/upigz-0.1.5" "$src"
)
