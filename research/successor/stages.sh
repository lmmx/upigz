#!/bin/bash
set -eu
for c in wd-256 silesia; do
 for a in base-stages root-stages setup/probe root-stages base-stages; do
    echo "$a $c"
    taskset -c 2 "$S/$a" "$S/corpus/$c.gz" "$S/corpus/$c.raw" 5 2>&1 >/dev/null
 done
done
