#!/bin/bash
# Use a fresh sibling copy. The checkout remains byte-identical to release under src/.
set -eu
here=$(dirname "$(realpath "$0")")
mkdir trial
tar xf upigz.crate -C trial
patch -d trial/upigz-0.1.5 -p1 < "$here/short.patch"
(
    cd trial
    bash "$here/build.sh" g v g-j
    bash "$here/probe.sh" g
)
for tag in g v g-j; do
    for suffix in '' -api; do ln -s "trial/$tag$suffix" "short-$tag$suffix"; done
done
ln -s trial/g-probe short-g-probe
