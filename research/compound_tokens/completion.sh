#!/usr/bin/env bash
# Non-timing safeguards on preserved comparison sources. Use a prepared scratch directory.
set -eu
work=$(realpath "$1")
p=research/compound_tokens
out="$work/results"
test -s "$out/base-errors.tsv"
test -s "$p/data/c1-check.jsonl"
for log in s1-check s1-guards s1-growth; do test ! -e "$out/$log.jsonl"; done
# The original C1 damaged-input transcript is already paired with this release.
test "$(sha256sum "$out/base-errors.tsv" | cut -d' ' -f1)" = "$(python3 -c 'import sys,json; print(json.loads(next(open(sys.argv[1])))["sha256"])' "$p/data/c1-check.jsonl")"
check_arms() {
    for arm in "$@"; do
        python3 -u "$p/check.py" "$work" "$arm" > "$out/$arm-extra.jsonl" 2> "$out/$arm-extra.log" || return 1
        echo "$arm transcript checked"
    done
}
check_arms s1 c6r &
first=$!
check_arms c4 c5 c6 &
second=$!
python3 -u "$p/guards.py" "$work" base s1 c1 c4 c5 c6 c6r > "$out/s1-guards.jsonl" 2> "$out/s1-guards.log" &
guards=$!
python3 -u "$p/growth.py" "$work" base s1 c1 c4 c5 c6 c6r > "$out/s1-growth.jsonl" 2> "$out/s1-growth.log" &
growth=$!
rc=0
for job in "$first" "$second" "$guards" "$growth"; do
    wait "$job" || rc=1
done
if test "$rc" = 0; then
    {
        cat "$out/s1-extra.jsonl"
        tail -n1 "$p/data/c1-check.jsonl"
        for a in c4 c5 c6 c6r; do cat "$out/$a-extra.jsonl"; done
    } > "$out/s1-check.jsonl"
    wc -l "$out"/s1-{check,guards,growth}.jsonl
fi
exit "$rc"
