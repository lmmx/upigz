"""Census on the unmodified code trees and verified histories. Never time this build."""
import shutil
import os
from pathlib import Path
import subprocess
import json

S = Path(os.environ['S'])
P = Path(os.environ['P'])
dst = S / 'shape'
dst.mkdir()
base = S / 'upigz-0.1.5'
shutil.copytree(base / 'src', dst / 'src')
for f in ('Cargo.toml', 'Cargo.lock'):
    shutil.copy(base / f, dst)
path = dst / 'src/decode/tokens.rs'
code = path.read_text()
code = code.replace('let ended = if pos', '''
        let mut stats = [0u32; 27];
        let mut skip = false;
        let mut after = 0;
        let mut prior = 0;
        let ended = if pos''')
i = code.index('let mut saved = bb;')
j = code.index('if e & EXC != 0', i)
code = code[:i] + code[i:j].replace('let l = (e >> 16) as u8;', '''
        let next = lit[(bb & LM) as usize];
        let n = e & 255;
        let bits = n + ((next >> 8) & 15);
        if !skip {
            prior += 1;
            if (4..=6).contains(&n) && bits <= LB {
                if next & LIT != 0 {
                    stats[0] += 1;
                    skip = true;
                } else if next & EXC == 0 {
                    stats[1] += 1;
                    if n + (next & 255) <= LB { stats[2] += 1; }
                    after = 1;
                }
            }
        } else { skip = false; }
        let l = (e >> 16) as u8;''') + code[j:]
code = code.replace('let mut d = dist[(bb & DM) as usize];','''
        let mut d = dist[(bb & DM) as usize];
        stats[3 + 2*prior.min(4) + after] += 1;
        prior = 0;
        after = 0;
        skip = false;
        let n = e & 255;
        stats[13] += 1;
        stats[14] += (n <= LB) as u32;
        stats[15] += (d & EXC != 0) as u32;
        stats[16] += (d & EXC == 0 && (d & 255) <= DB) as u32;
        if d & EXC == 0 {
            for b in 8..=15 {
                stats[17+b-8] += (n + ((d >> 8) & 15) <= b as u32) as u32;
            }
        }
        stats[25] += ((bc & 63) < 39) as u32;
        stats[26] += ((bc & 63) < 32) as u32;''', 1)
code=code.replace('bc &= 0xff;', 'eprintln!("shape {stats:?}"); bc &= 0xff;', 1)
path.write_text(code)
subprocess.run(['bash', P / 'stages.sh', dst, dst / 'work', dst / 'probe'], check=True)
for c in ('wd-256', 'silesia'):
    run = subprocess.run([dst / 'probe', S / f'corpus/{c}.gz', S / f'corpus/{c}.raw', '0'],
                         check=True, capture_output=True, text=True)
    records = [json.loads(r[6:]) for r in run.stderr.splitlines() if r.startswith('shape ')]
    assert run.stderr.splitlines()[-1].startswith('exact ')
    print(c, len(records), list(map(sum, zip(*records, strict=True))))
