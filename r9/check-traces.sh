#!/usr/bin/env bash
set -euo pipefail
for item in r6:b6ef9ff r9:9c6d4ec; do
  name=${item%:*}
  rev=${item#*:}
  o="$S/climb/${name}-mechanism"
  taskset -c 0-3 python3 bench/fresh_climb/overlap.py "$o" "$rev" 10 | tee "$o.txt"
  python3 - "$o" <<'PY'
import hashlib,json,sys
from pathlib import Path
d=Path(sys.argv[1])
meta=json.loads((d/'inputs.json').read_text())
assert hashlib.sha256((d/'D').read_bytes()).hexdigest()==meta['D']
rows=[json.loads(l) for l in (d/'events.jsonl').read_text().splitlines()]
assert len(rows)==70
for k,t,e in rows:
    ex=[r for r in e if r[0]=='extension']
    assert len(ex)==(3 if k=='heldout-docs' and meta['cand'].startswith('b6ef9ff') else 0), (k,t,len(ex))
    if k in ('heldout-docs','binary'):
        assert sum(r[0]=='rjob' for r in e)==(14 if k=='heldout-docs' else 19)
PY
done
