"""Deterministic VM work and cache-fill proxies for each exact screen executable."""
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import gzip
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from grid import ARMS, binaries, route, run
from scope import DATA
from inspect_work import count, cost

PROBES = [(f,l,c,n,a) for f in ('wd-256','silesia') for l in ('D','J')
          for c,n in (('stream',1),('fresh',1),('cli',1),('stream',4),('stream',16))
          for a in ARMS]
DIRECT = '<upigz::decode::direct::DirectScratch>::'
SHARED = '<upigz::decode::tables::lit_entry as core::ops::function::Fn<(usize, u32)>>::call'
EVENTS = 'Ir Dr Dw Bc Bcm D1mr D1mw DLmr DLmw'.split()


def filename(key):
    f,l,c,n,a = key
    return f'{f}-{l}-{c}-{n}-{a}'


def header():
    with (DATA/'grid/samples.jsonl').open() as f:
        return json.loads(next(f))['binaries']


def collect(dest):
    sys.path.insert(0,os.environ['P'])
    from cli_guard import assembly
    s = Path(os.environ['S'])
    source = s / 'grid'
    refs = header()
    assert binaries(source) == refs
    dest.mkdir()
    shapes = {}
    for layout in ('D','J'):
        for label in ('upigz-api-','upigz-'):
            for arm in ARMS:
                path = source/layout/(label+arm)
                shapes[str(path.relative_to(source))] = {
                    method: assembly(path,method) for method in ('body','tables_opt')}
    (dest/'direct.json').write_text(json.dumps(shapes,indent=2)+'\n')

    def capture(key):
        f,l,c,n,a = key
        folder, selected = route(source,l,a)
        cmd = run.command(folder,s/'corpus'/(f+'.gz'),c,selected,n,True)
        name = filename(key)
        with tempfile.TemporaryDirectory(dir=s) as tmp:
            raw = Path(tmp)/'events'
            output = Path(tmp)/'out'
            with output.open('wb') as fp:
                proc = subprocess.run(['valgrind','--tool=cachegrind','--cache-sim=yes',
                                       '--branch-sim=yes','--D1=32768,8,64','--LL=262144,4,64',
                                       f'--cachegrind-out-file={raw}',*cmd],
                                      stdout=fp,stderr=subprocess.PIPE,text=True,timeout=300)
            assert proc.returncode == 0, (key,proc.stderr[-1500:])
            subprocess.run(['cmp', output, s/'corpus'/(f+'.raw')], check=True)
            data = re.sub(r'[^\s=]+/registry/src/', '$CARGO_HOME/registry/src/',raw.read_text())
            (dest/(name+'.cg.gz')).write_bytes(gzip.compress(data.encode(),mtime=0))
        print(name, 'exact', flush=True)

    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(capture,PROBES))
    assert binaries(source) == refs


def kernels(path):
    funcs = defaultdict(Counter)
    with gzip.open(path,'rt') as fp:
        for line in fp:
            if line.startswith('events:'):
                events = line.split()[1:]
            elif line.startswith('fn='):
                name = line[3:].strip()
            elif line[0].isdigit():
                funcs[name].update(dict(zip(events,map(int,line.split()[1:]),strict=True)))
    cold = [k for k in funcs if any(q in k for q in ('TokenDecoder','::replay::','State>::commit'))
            and funcs[k]['Ir']]
    assert not cold, (path,cold)
    # The old 4T partition includes this shared builder callback in discovery.
    # Direct uses exactly the same callback. Reject every other attributed function.
    charged={name for name,v in funcs.items() if v['Ir'] and
             cost(name) in ('body','join','reserve','other_first','overlap16','replay')}
    assert charged=={SHARED}, (path,charged)
    rows = {'shared_lit_entry':[funcs[SHARED][x] for x in EVENTS]}
    for method in ('body','tables_opt'):
        hot = funcs[DIRECT+method]
        assert hot['Ir'] > 0
        rows[method] = [hot[x] for x in EVENTS]
    return rows


def summary(dest):
    records = dict(direct_columns=EVENTS, profiles={}, assembly_order=['base','cursor','cand'], assembly=[], work=[])
    shapes = json.loads((dest/'direct.json').read_text())
    refs = header()
    for layout in ('D','J'):
        for label in ('upigz-','upigz-api-'):
            for method in ('body','tables_opt'):
                keys = [layout+'/'+label+a for a in ('base','cursor','cand')]
                digests = [shapes[k][method]['normalized_sha256'] for k in keys]
                offsets = [shapes[k][method]['offset_mod_64'] for k in keys]
                records['assembly'].append([layout,label,method,len(set(digests))==1,offsets])
    singles = {}
    for probe in PROBES:
        key = filename(probe)
        path = dest/(key+'.cg.gz')
        f,l,c,n,a = probe
        with gzip.open(path,'rt') as fp:
            lines = [next(fp).strip() for _ in range(6)]
        assert '32,768' in ''.join(lines) or '32768' in ''.join(lines)
        assert '262,144' in ''.join(lines) or '262144' in ''.join(lines)
        cmd, = [line for line in lines if line.startswith('cmd:')]
        wanted = l+'/'+('upigz-' if c=='cli' else 'upigz-api-')+a
        path_name = cmd.split()[1].split('/grid/')[-1]
        assert refs[wanted] == refs[path_name]
        d = count(path)
        r = dict(binary=wanted, sha256=refs[wanted], counts=d)
        if n == 1:
            direct = kernels(path)
            assert d.get('replay',[0])[0]==0
            assert d['first'][0]==direct['shared_lit_entry'][0]
            # Preserve the raw historical partition, and label its direct-only attribution.
            r['shared_only_in_first']=True
            r['direct'] = direct
            # Read/write/branch and instruction counts only. Cache misses can differ by address.
            work = [row[:4] for row in direct.values()]
            same = singles.setdefault((f,l,c), work) == work
            records['work'].append([f,l,c,a,same])
        else:
            assert d['first'][0] > 0 and d['replay'][0] > 0
        records['profiles'][key] = r
    return records


if __name__ == '__main__':
    assert __debug__
    dest = DATA/'profiles'
    if sys.argv[1:] == ['collect']:
        collect(dest)
    else:
        print(json.dumps(summary(dest),indent=2))
