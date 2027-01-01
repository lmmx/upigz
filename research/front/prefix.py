"""Replay CLI rejections and compare every emitted byte with the valid prefix."""
from collections import Counter
from hashlib import sha256
from itertools import product
import json
import os
import subprocess
import sys

from pathlib import Path
from guards import ARMS, WORKERS, BAD, LAYOUTS, OUT, binaries, run
from scope import DATA

ROWS=OUT/'cli-prefix.jsonl'


def prior_rows():
    records=[json.loads(line) for line in (OUT/'cli.jsonl').read_text().splitlines()]
    return [r for r in records if r[1] in BAD]


def collect():
    s=Path(os.environ['S'])
    grid=s/'grid'
    members=s/'members'
    with (DATA/'grid/samples.jsonl').open() as log:
        hashes=json.loads(next(log))['binaries']
    assert hashes==binaries(grid)
    matrix=(members/'matrix.raw').read_bytes()
    long=(members/'long.raw').read_bytes()
    with ROWS.open('x') as log:
        for l,f,n,a,status,msg,size,sha in prior_rows():
            exe=grid/l/('upigz-'+a)
            child=subprocess.run([exe,'-p',str(n),f+'.gz'],env=run.CHILD_ENV,cwd=members,
                                 capture_output=True,timeout=60)
            expected=long if f=='header' else b'' if f in ('block','history') else matrix
            assert len(expected)>=size
            matches=child.stdout==expected[:size]
            row=[l,f,n,a,child.returncode,child.stderr.decode(),len(child.stdout),
                 sha256(child.stdout).hexdigest(),matches]
            print(json.dumps(row),file=log,flush=True)
    assert hashes==binaries(grid)


def summarize():
    raw=[json.loads(line) for line in ROWS.read_text().splitlines()]
    assert len(raw)==210
    keys=product(LAYOUTS,BAD,WORKERS,ARMS)
    total=Counter()
    for row,old,k in zip(raw,prior_rows(),keys,strict=True):
        assert tuple(row[:4])==k
        assert row[:-1]==old and row[-1] is True, row
        total[(row[1],row[6])]+=1
    for (name,size),calls in sorted(total.items()):
        print(name,size,calls)


if __name__=='__main__':
    assert __debug__
    if sys.argv[1:]==['collect']:
        collect()
    summarize()
