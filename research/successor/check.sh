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
 # Change only the direct driver compile. All released code, flags, dependencies
 # and physical recipe files stay intact. Match the original source file string.
 sed 's@^  rustc --edition@  rustc --remap-path-prefix="$drivers=/tmp/latest/bench/qual_0_1_4_v2" --edition@' \
   "$tools/bench/qual_0_1_5/build.sh" >build-vm.sh
 grep -q '^  rustc --remap-path-prefix=' build-vm.sh
 bash build-vm.sh "$work" "$tools/bench/qual_0_1_4_v2" "$S/upigz-0.1.5" "$src"
)
