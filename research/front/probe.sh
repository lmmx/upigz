#!/usr/bin/env bash
# Ordered same-cut stage summaries. The first round checks both replay routes and all windows.
set -euo pipefail
: "${S:?}" "${R:?}"
out="$R/data/$1.log"
shift
set -C
(
for corpus in wd-256 silesia; do
    for arm in "$@"; do
        echo "$arm $corpus"
        taskset -c 2 "$S/$arm-stages" "$S/corpus/$corpus.gz" "$S/corpus/$corpus.raw" "${ROUNDS:-3}" 2>&1 >/dev/null
    done
done
) > "$out"
