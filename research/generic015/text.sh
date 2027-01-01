#!/bin/bash
# Compare executable machine code independently of DWARF, strings and build IDs.
set -eu
mkdir -p text
for f in g v g-j g-api v-api g-j-api n n-api; do
    for p in "" fix-; do
        objcopy --only-section=.text -O binary "$p$f" "text/$p$f"
    done
    sha256sum "text/$f" "text/fix-$f"
    if ! cmp -s "text/$f" "text/fix-$f"; then
        echo "$f differs"
        if [[ "$f" = v && ${1:-} = wide ]]; then exit 1; fi
    fi
done
