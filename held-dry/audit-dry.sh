#!/usr/bin/env bash
set -euo pipefail
name=$1
b=target/i9-m3a-fresh
where=$S/dry-replay-$name
mkdir "$where"
out="$where/$name"
sha256sum "$b/$name.tar.gz"
tar -xzf "$b/$name.tar.gz" -C "$where"
diff -rq "$b/$name" "$out"
(cd "$out" && sha256sum -c SHA256SUMS)
python3 -I bench/physical_fresh/qualification.py replay "$out" --dry
test ! -e "$b/spent.json"
test "$(git rev-parse HEAD)" = "$(python3 -c 'import sys,json;print(json.load(open(sys.argv[1]))["source"]["head"])' "$out/attempt.json")"
python3 -I - "$out" <<'PY'
import json,hashlib,sys
from pathlib import Path
out=Path(sys.argv[1])
sys.dont_write_bytecode=True
sys.path.insert(0,str(Path('bench/physical_m3a').resolve()))
import m3a
def load(path):
    return json.loads((out/path).read_text())
def rows(stem):
    return [json.loads(v) for v in (out/('run/'+stem+'.jsonl')).read_text().splitlines()]
plan=load('run/plan.json')
assert [(p['corpus'],p['threads'],p['mode'],p['route']) for p in plan['panels']]==[('binary',20,'oneshot','guard'),('heldout-docs',10,'oneshot','guard')]
e,b,s=map(rows,['exactness','batches','samples'])
assert (len(e),len(b),len(s))==(12,4,288)
assert load('timeline.json')['children']==324
assert load('attempt.json')['dry'] and load('attempt.json')['source']['pin']['status']=='held'
r=m3a.judge_all(plan,s,b)
report=load('report.json')
assert report['outcome']=='DRY ONLY. No qualification. '+r['outcome']
report['outcome']=r['outcome']
assert r==report
print('Raw recomputation by original M3a judge: exact after dry prefix')
print('Exact calls:',len(e),'batches:',len(b),'timed rows:',len(s),'total calls:',load('timeline.json')['children'])
print('Crossings D,J:',load('run/layout.json'))
print('Checksummable exit:', (out/'exit-status.txt').read_text().strip(),'measured until:', load('timeline.json')['elapsed'], 'through report:',load('scored.json')['elapsed'])
print('A/A in band:',sum(c['aa'][l][1]>=.95 and c['aa'][l][2]<=1.05 for c in r['cells'] for l in ('D','J')),'/ 8')
print('Original machine outcome:',r['outcome'])
PY
