#!/bin/sh
set -eu
cd "$(git rev-parse --show-toplevel)/lean"
audit=../research/w35_audit
lake build Upigz.EndToEnd Upigz.BoundaryDiscovery Upigz.ParallelSchedule \
    Upigz.MultiMemberPlan Upigz.CheckpointEncoder Upigz.RingReplay
python3 "$audit/links.py"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat "$audit/Frontier.lean" > "$tmp/Check.lean"
python3 "$audit/links.py" --lean >> "$tmp/Check.lean"
if ! lake env lean -DwarningAsError=true "$tmp/Check.lean" > "$tmp/types"; then
    cat "$tmp/types"
    exit 1
fi
if [ "${SHOW_TYPES:-0}" = 1 ]; then cat "$tmp/types"; fi
python3 - "$tmp/types" <<'PY'
import re
import sys
from pathlib import Path

seen = set()
for name, axioms in re.findall(r"'([^']+)' (?:depends on axioms: \[([^\]]*)\]|does not depend on any axioms)", Path(sys.argv[1]).read_text()):
    unexpected = set(map(str.strip, axioms.split(","))) - {"", "propext", "Classical.choice", "Quot.sound"}
    if unexpected:
        sys.exit(f"{name} uses {unexpected}")
    seen.add(name)
expected = {line.split()[2] for line in Path(sys.argv[1]).with_name("Check.lean").read_text().splitlines()
            if line.startswith("#print axioms ")}
if expected - seen:
    sys.exit(f"missing axiom receipts for {expected - seen}")
print(f"Checked declarations with only standard axioms: {len(seen)}")
PY
