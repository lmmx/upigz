"""Untimed output, writer, CLI rejection and address-space checks on all three binaries."""
import csv
from itertools import product
import json
import os
from pathlib import Path
import resource
import subprocess
import sys

from grid import WORKERS, ARMS, binaries, digest, run
from scope import DATA

HERE = Path(__file__).parent
OLD = Path(os.environ['G']) / 'research/successor'
P = Path(os.environ['P'])
LAYOUTS = ('D','J')
BAD = ('crc','history','size','trailer','block','reset','header')
GOOD = ('matrix','long','both')
OUT = DATA/'guards'


def drivers():
    members = s/'members'
    members.mkdir()
    with (OUT/'files.json').open('x') as stream:
        subprocess.run(['python3',OLD/'members.py',members],check=True,stdout=stream)
    assert (OUT/'files.json').read_bytes() == (OLD/'data/members.json').read_bytes()
    writes = (P/'writers.rs').read_text()
    assert writes.count('for t in [4, 10, 20]') == 1
    (s/'writers.rs').write_text(writes.replace('for t in [4, 10, 20]', 'for t in [1, 4, 10, 16, 20]'))
    for arm in ARMS:
        src = (s/'upigz-0.1.5') if arm == 'base' else s/'grid'/arm
        flags = ['-C','target-cpu=x86-64-v3']
        target = s/('guard-checked-'+arm)
        subprocess.run(['cargo','build','--offline','--locked','--lib','--profile','checked',
                        '--target-dir',target],check=True,cwd=src,
                       env={**os.environ,'RUSTFLAGS':' '.join(flags)})
        lib = target/'checked'
        exe = s/('members-'+arm)
        subprocess.run(['rustc','--edition=2021','-O','-C','overflow-checks=yes',
                        '-C','debug-assertions=yes',*flags,'--extern',f'upigz={lib}/libupigz.rlib',
                        '-L',f'dependency={lib}/deps',OLD/'members.rs','-o',exe],check=True)
        with (OUT/f'members-{arm}.txt').open('x') as f:
            subprocess.run([exe,members],check=True,stdout=f)
        for layout in LAYOUTS:
            opts = flags if layout == 'D' else flags+['-C','llvm-args=-x86-align-branch-boundary=32',
                                                      '-C','llvm-args=-x86-align-branch=jcc+fused+jmp']
            lib = s/'grid'/f'cargo-{arm}-{layout}/release'
            exe = s/f'writers-{arm}-{layout}'
            subprocess.run(['rustc','--edition=2021','-D','warnings','-O',*opts,'--extern',
                            f'upigz={lib}/libupigz.rlib','-L',f'dependency={lib}/deps',
                            s/'writers.rs','-o',exe],check=True)
            with (OUT/f'writers-{layout}-{arm}.csv').open('x') as f:
                subprocess.run([exe,s/'corpus'],check=True,stdout=f)
    # Actual CLI stdout and rejection text, both layouts. A failed CLI may
    # already have written a prefix, so record its length and hash as well.
    with (OUT/'cli.jsonl').open('x') as log:
        for l,f,n,a in product(LAYOUTS, (*GOOD,*BAD), WORKERS, ARMS):
            exe = s/'grid'/l/('upigz-'+a)
            path = s/'out-guard'
            with path.open('wb') as out:
                res = subprocess.run([exe,'-p',str(n),f+'.gz'],env=run.CHILD_ENV,
                                     cwd=members,stdout=out,stderr=subprocess.PIPE,timeout=60)
            print(json.dumps([l,f,n,a,res.returncode,res.stderr.decode(),path.stat().st_size,digest(path)]),
                  file=log,flush=True)
            if f in GOOD:
                subprocess.run(['cmp',path,members/(f+'.raw')],check=True)


def pressures():
    mib = 1 << 20
    with (OUT/'pressure.jsonl').open('x') as log:
        for f,n,extra in product(('wd-256','silesia'),WORKERS,(3,12,28,64)):
            gz = s/'corpus'/(f+'.gz')
            limit = (gz.stat().st_size + mib-1)//mib + extra
            def restrict():
                resource.setrlimit(resource.RLIMIT_CORE,(0,0))
                resource.setrlimit(resource.RLIMIT_AS,(limit*mib,limit*mib))
            for a in ARMS:
                exe = s/'grid/D'/('upigz-'+a)
                proc = subprocess.run([exe,'-t','-p',str(n),gz.name],env=run.CHILD_ENV,cwd=gz.parent,
                                      preexec_fn=restrict,timeout=60,capture_output=True)
                print(json.dumps([f,n,extra,limit,a,proc.returncode,proc.stdout.decode(errors='replace'),
                                  proc.stderr.decode(errors='replace')]),file=log,flush=True)


def report():
    result = dict(members={},writes={},cli={},pressure={})
    files = json.loads((OUT/'files.json').read_text())
    assert (OUT/'files.json').read_bytes() == (OLD/'data/members.json').read_bytes()
    for a in ARMS:
        path = OUT/f'members-{a}.txt'
        assert path.read_bytes() == (OLD/'data/members.txt').read_bytes()
        lines = path.read_text().splitlines()
        assert len(lines) == 220
        result['members'][a] = dict(exact=len(lines),invalid=sum(' invalid ' in x for x in lines))
        for l in LAYOUTS:
            path = OUT/f'writers-{l}-{a}.csv'
            assert path.read_bytes() == (OUT/'writers-D-base.csv').read_bytes()
            rows = list(csv.DictReader(path.read_text().splitlines()))
            assert len(rows)==60
            for row in rows:
                assert row['exact_prefix']==row['error_propagated']=='true'
                assert int(row['recovery_bytes']) == run.CORPORA[row['corpus']]['decoded_bytes']
            result['writes'][f'{l}/{a}'] = dict(injected=len(rows),recovered=len(rows))
    rows = iter(map(json.loads,(OUT/'cli.jsonl').read_text().splitlines()))
    expected = {}
    for l,f,n,a in product(LAYOUTS, (*GOOD,*BAD), WORKERS, ARMS):
        ll,ff,nn,aa,status,msg,size,sha = next(rows)
        assert (ll,ff,nn,aa)==(l,f,n,a)
        if f in GOOD:
            assert status==0 and not msg and [size,sha]==files[f]['raw']
        else:
            assert status==1 and msg and 'panicked' not in msg
        ref = expected.setdefault((l,f,n),[status,msg,size,sha])
        counts = result['cli'].setdefault(a,dict(calls=0,invalid=0,error_changes=[],prefix_changes=[]))
        counts['calls'] += 1
        counts['invalid'] += f in BAD
        if ref[:2] != [status,msg]:
            counts['error_changes'].append([l,f,n])
        if ref[2:] != [size,sha]:
            counts['prefix_changes'].append([l,f,n])
    assert next(rows,None) is None
    pressure = iter(map(json.loads,(OUT/'pressure.jsonl').read_text().splitlines()))
    for f,n,extra,a in product(('wd-256','silesia'),WORKERS,(3,12,28,64),ARMS):
        ff,nn,xx,limit,aa,status,out,err=next(pressure)
        assert (ff,nn,xx,aa)==(f,n,extra,a)
        assert limit == (run.CORPORA[f]['gzip_bytes']+1048575)//1048576+extra
        if status==0 and not err and not out:
            category = 'ok'
        elif status==1 and err and 'panicked' not in err and not out and 'memory' in err.lower():
            category = 'oom'
        elif status < 0:
            category = 'signal'
        else:
            category = 'other'
        r = result['pressure'].setdefault(a,dict(ok=0,oom=0,signal=0,other=0,violations=[]))
        r[category]+=1
        if category in ('signal','other'):
            r['violations'].append([f,n,limit,status])
    assert next(pressure,None) is None
    return result


if __name__ == '__main__':
    assert __debug__
    if sys.argv[1:]==['collect']:
        s = Path(os.environ['S'])
        with (DATA/'grid/samples.jsonl').open() as f:
            pins = json.loads(next(f))['binaries']
        assert binaries(s/'grid') == pins
        OUT.mkdir()
        pressures()
        drivers()
        assert binaries(s/'grid') == pins
    print(json.dumps(report(),indent=2))
