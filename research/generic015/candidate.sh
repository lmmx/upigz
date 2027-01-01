#!/bin/bash
# Rebuild the library change from the checked-out source, separate from trial/.
set -eu
here=$(dirname "$(realpath "$0")")
mkdir candidate
tar xf upigz.crate -C candidate
cp "$here/../../src/decode/replay.rs" candidate/upigz-0.1.5/src/decode/replay.rs
diff -r "$here/../../src" candidate/upigz-0.1.5/src
(
    cd candidate
    bash "$here/other.sh"
    bash "$here/profiles.sh" dep-g-j
    bash "$here/build.sh" g v g-j n
)
for tag in dep-g dep-v dep-g-j g v g-j n; do
    ln -s "candidate/$tag-api" "fix-$tag-api"
    if [[ -f candidate/$tag ]]; then ln -s "candidate/$tag" "fix-$tag"; fi
done
