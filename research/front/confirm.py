"""Same-cut native demand and ordered critical-path diagnostics, after the public screen."""
import csv
import gzip
import io
import json
import os
from pathlib import Path
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

from inspect_work import DATA, OLD

NAMES = ('base', 'cursor', 'runway')
LAYOUTS = ('D', 'J')
FILES = ('wd-256', 'silesia')
ORDER = (*NAMES, *reversed(NAMES))
CUTS = dict(zip(FILES, (153, 260)))
P = Path(os.environ['P'])


def build(pair):
    layout, name = pair
    flags = '-C target-cpu=x86-64-v3'
    if layout == 'J':
        flags += ' -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp'
    folder = s / f'confirm-{layout}-{name}'
    subprocess.run(['bash', P/'stages.sh', sources[name],folder,s/(folder.name+'-probe')],
                   env={**os.environ,'RUSTFLAGS':flags},check=True)
    if layout == 'D':
        subprocess.run(['python3', OLD.parent/'timeline.py',sources[name],s/('time'+name)],check=True)


def collect():
    # Finish every compilation before starting native service measurements.
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(build,[(l,a) for l in LAYOUTS for a in NAMES]))
    for l in LAYOUTS:
        with (DATA/f'confirm-{l}.log').open('x') as log, gzip.open(DATA/f'cuts-{l}.jsonl.gz','xt') as data:
            for f in FILES:
                for i, arm in enumerate(ORDER):
                    cmd = ['taskset','-c','2',s/f'confirm-{l}-{arm}-probe',s/'corpus'/(f+'.gz'),
                           s/'corpus'/(f+'.raw'),'5']
                    out = subprocess.run(cmd,check=True,capture_output=True,text=True)
                    print(arm,f,file=log)
                    print(out.stderr,end='',file=log,flush=True)
                    rows = [[int(x) for x in r] for r in list(csv.reader(io.StringIO(out.stdout)))[1:]]
                    assert len(rows) == 5*CUTS[f]
                    print(json.dumps([f,arm,i,rows],separators=(',',':')), file=data,flush=True)
        print(l,'stages completed',flush=True)
    # Use the published diagnostic with a second comparator and the same four calls per arm.
    text = (OLD.parent/'exposure.py').read_text()
    old = '["base", "combo", "combo", "base"] * 2'
    assert text.count(old) == 1 and text.count('("base", "combo")') == 1
    text = text.replace('("base", "combo")',repr(NAMES)).replace(old,repr(ORDER*2))
    script = s/'measure_exposure.py'
    script.write_text(text)
    with (DATA/'exposure.txt').open('x') as dest:
        subprocess.run(['taskset','-c','0-3','python3',script,DATA/'trace.jsonl.gz',s],stdout=dest,check=True)


def validate():
    for l in LAYOUTS:
        with gzip.open(DATA/f'cuts-{l}.jsonl.gz','rt') as data:
            log = iter((DATA/f'confirm-{l}.log').read_text().splitlines())
            structure = {}
            for f in FILES:
                for i,a in enumerate(ORDER):
                    assert next(log) == a+' '+f
                    assert next(log).startswith('exact '+str({'wd-256':268385295,'silesia':211957760}[f])
                                                +' bytes, '+str(CUTS[f])+' chunks')
                    corpus,arm,k,rows = json.loads(next(data))
                    assert (corpus,arm,k,len(rows)) == (f,a,i,CUTS[f]*5)
                    for j in range(5):
                        group = rows[j*CUTS[f]:(j+1)*CUTS[f]]
                        for c,r in enumerate(group):
                            assert r[:2] == [j+1,c] and len(r) == 12 and min(r) >= 0
                            assert structure.setdefault((f,c),r[2:6]) == r[2:6]
                        line = next(log)
                        assert line.startswith(f'round {j+1}, finder1 ')
                        assert json.loads(line.split('stages ')[1]) == list(map(sum,zip(*[r[6:] for r in group])))
            assert next(log,None) is None and next(data,None) is None
    with gzip.open(DATA/'trace.jsonl.gz','rt') as data:
        for f in FILES:
            for t in (4,10,16,20):
                for a in ORDER*2:
                    name,n,tag,rows = json.loads(next(data))
                    assert (name,n,tag) == (f,t,a)
                    if t >= 10:
                        assert len(rows) == CUTS[f]
        assert next(data,None) is None
    replay = subprocess.check_output(['python3',OLD.parent/'exposure.py',DATA/'trace.jsonl.gz'])
    assert replay == (DATA/'exposure.txt').read_bytes()
    print('Both layouts, 60 stage calls per corpus, 96 ordered traces, every cut and sum verified.')


if __name__ == '__main__':
    assert __debug__
    if sys.argv[1:] == ['collect']:
        s = Path(os.environ['S'])
        sources = {'base':s/'upigz-0.1.5','cursor':s/'grid/cursor','runway':s/'grid/cand'}
        collect()
    validate()
