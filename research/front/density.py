"""Pair opportunity by short-literal prefix mass before a per-tree decision."""
import os
from pathlib import Path
import json
import subprocess
from collections import defaultdict

d = Path(os.environ['S']) / 'shape'
p = d / 'src/decode/tokens.rs'
s = p.read_text().replace('let mut stats = [0u32; 27];', '''
    let short = lit[..32].iter().filter(|&&x| x & LIT != 0 && x & 255 <= 5).count();
    let mut stats = [0u32; 27];''').replace('eprintln!("shape {stats:?}")','eprintln!("shape {short} {stats:?}")')
assert 'shape {short}' in s
p.write_text(s)
subprocess.run(['bash', Path(os.environ['P']) / 'stages.sh', d, d / 'bins', d / 'density'], check=True)
for name in ('wd-256', 'silesia'):
    c = d.parent / 'corpus'
    r = subprocess.run([d / 'density', c / (name+'.gz'), c / (name+'.raw'), '0'], check=True,
                       capture_output=True, text=True)
    table = defaultdict(lambda: [0, 0, 0])
    for line in r.stderr.splitlines():
        if line.startswith('shape '):
            _, k, rest = line.split(' ', 2)
            stats = json.loads(rest)
            row = table[int(k)]
            row[0] += 1
            row[1] += stats[0]
            row[2] += stats[13]
    for k, row in sorted(table.items()):
        print(name, k, *row)
