"""Inspect only the reviewed local machinery archive. No decoder or benchmark launches."""
from collections import defaultdict
from functools import lru_cache
from hashlib import sha256
import json
import math
from pathlib import Path, PurePosixPath
import random
import re
import statistics as st
import sys
import tarfile
import tempfile
from scipy.stats import t

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source import HEAD, PIN, PLAN, blob, check_build, digest

ARMS = ('cand-D','same-D','ctrl-D','cand-J','same-J','ctrl-J')
COMP = {'ctrl':'ab','same':'aa'}

def distinct(pairs):
    result = dict(pairs)
    assert len(result)==len(pairs)
    return result

def json_of(s):
    return json.loads(s,object_pairs_hook=distinct)

def lines(path):
    return [json_of(line) for line in path.read_text().splitlines()]

def unpack(archive, expected, target):
    assert digest(archive.read_bytes())==expected
    names=set()
    with tarfile.open(archive,mode='r:gz') as tar:
        for info in tar:
            p = PurePosixPath(info.name)
            assert info.isfile() and 0<=info.size<49*1024**2 and len(p.parts)>1
            assert re.fullmatch(r'\d{8}T\d{6}Z',p.parts[0])
            assert str(p)==info.name and '..' not in p.parts and info.name not in names
            names.add(info.name)
            path=target.joinpath(*p.parts)
            path.parent.mkdir(exist_ok=True,parents=True)
            with path.open('xb') as f:
                f.write(tar.extractfile(info).read())
    root,=target.iterdir()
    files={p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()}
    listed={}
    for line in (root/'SHA256SUMS').read_text().splitlines():
        h,p=line.split('  ',1)
        assert p in files and p not in listed and digest((root/p).read_bytes())==h
        listed[p]=h
    assert files==set(listed)|{'SHA256SUMS'}
    print('archive',root.name,expected,'checksummed files',len(listed))
    return root

def read(path):
    return json_of(path.read_bytes())

def panel_name(p):
    return f"guard-oneshot-calloc_4k-{p['corpus']}-{p['threads']}-vs-{p['ctrl'].replace(':','_')}"

def dry_schedule(plan):
    rng=random.Random(plan['seed'])
    batches=[]
    for p in plan['panels']:
        shift=rng.random()
        for i in range(p['batches']):
            batches.append(((i+shift)/p['batches'],panel_name(p),i,p))
    return sorted(batches)

def metadata(root):
    meta=read(root/'attempt.json')
    pin=json_of(blob(HEAD,PIN))
    assert meta['dry'] is True and meta['id']==root.name and pin['status']=='held'
    assert meta['source']=={'head':HEAD,'pin':pin}
    assert (root/'exit-status.txt').read_text()=='0\n'
    assert (root/'outcome.txt').read_text().startswith('DRY ONLY. No qualification.')
    assert (root/'outcome.txt').read_text().strip() in (root/'console.log').read_text().splitlines()
    run=root/'run'
    assert not any((run/name).exists() for name in ('failed-child.json','stopped.txt'))
    plan=read(run/'plan.json')
    full=json_of(blob(HEAD,PLAN))
    short=[dict(p,batches=2) for p in full['panels'] if (p['corpus'],p['threads']) in [('binary',20),('heldout-docs',10)]]
    assert plan==dict(full,rounds_per_batch=12,panels=short)
    assert meta['files']=={c['file']:c['gz_sha256'] for c in full['corpora'].values()}
    flags=set()
    layout=read(run/'layout.json')
    for tag in 'DJ':
        assert digest((root/'build'/tag).read_bytes())==meta['builds'][tag]
        flags.add(check_build((root/f'build-{tag}.txt').read_text(),tag))
        count,miss=layout[tag]
        assert count>0 and count>=miss>=0
    assert len(flags)==1 and meta['builds']['D']!=meta['builds']['J']
    assert layout['D'][1]>0 and layout['J'][1]*20<=layout['D'][1]
    compiler,linker=flags.pop()
    log=(root/'toolchain.txt').read_text()
    assert f'compiler: {compiler}\n' in log and 'release: 1.99.1\n' in log and 'cargo 1.99.1 ' in log
    print('compiler',Path(compiler).parent.parent.name,'linker',linker,'branches',layout)
    print('builds',meta['builds'])
    builds={arm:meta['builds'][arm[-1]] for arm in ARMS}
    for arm,h in builds.items():
        assert digest((run/'bin'/arm).read_bytes())==h
    machine=read(root/'machine.json')
    timeline=read(root/'timeline.json')
    assert machine['cpus']==meta['cpus']==timeline['affinity']
    assert f"{meta['model']}\n" in (root/'lscpu.txt').read_text()
    print('dry machine',meta['model'],'quota',machine['quota'],'cpus',machine['cpus'])
    assert read(root/'first-batch.json')==dict(id=root.name,first_batch=timeline['first_batch'])
    assert 0<timeline['first_batch']<timeline['elapsed']<=read(root/'scored.json')['elapsed']<=3600
    assert timeline['children']==12+24+288 and 0<=timeline['waited']<=900
    assert (run/'complete.txt').read_text()==f"4 batches, {timeline['waited']:.0f} s waited for a quiet machine\n"
    assert len(timeline['batch_ends'])==4
    print('timeline',timeline,'report',read(root/'scored.json'))
    return plan,builds,machine,timeline

def valid_child(r,c):
    assert r['termination']=='success' and r['err']=='' and r['hash']==c['hash'] and r['out_bytes']==c['raw_bytes']
    assert len(r['api_ms'])==1 and not r['warm_ms'] and r['rss_kb']>0
    assert all(math.isfinite(x) and x>0 for x in [r['api_ms'][0],r['drop_ms'],r['wall'],r['cpu']])
    assert (r['read_ms']+r['api_ms'][0]+r['drop_ms'])<=1000*r['wall']+0.001
    assert math.isfinite(r['others_s'])

def check_records(root,plan,builds,machine,timeline):
    run=root/'run'
    pre=lines(run/'exactness.jsonl')
    order=[(p,a) for p in plan['panels'] for a in ARMS]
    assert len(pre)==12 and timeline['first_batch']>sum(r['wall'] for r in pre)
    for r,(p,a) in zip(pre,order,strict=True):
        c=plan['corpora'][p['corpus']]
        assert r['panel']==panel_name(p) and r['arm']==a
        valid_child(r,c)
        assert r['sha256']==c['raw_sha256']
        if a.startswith('ctrl'):
            assert r['path']=='w3_m3a_lin_composed'
        else:
            assert r['path']=='m3a_repaired' and r['stretches']==1 and r['chunks_kept']>=2
            if a=='cand-D':
                print('exact',p['corpus'],'chunks',r['chunks_kept'],'recoveries',r['fp_recoveries'])
    raw=lines(run/'samples.jsonl')
    batches=lines(run/'batches.jsonl')
    assert len(raw)==288 and len(batches)==4
    pos=0
    seen=defaultdict(dict)
    previous=timeline['first_batch']
    epoch=0
    total_floor=total_wall=total_outside=0
    loads=[]
    for (rank,name,i,p),batch,end in zip(dry_schedule(plan),batches,timeline['batch_ends'],strict=True):
        c=plan['corpora'][p['corpus']]
        assert (batch['panel'],batch['index'])==(name,i)
        assert batch['machine']==dict(machine,files={c['file']:c['gz_sha256']},executables=builds)
        assert epoch<batch['at'] and 0<=batch['others_before']<=1.5
        epoch=batch['at']
        outside=wall=0
        for rr in range(12*i,12*(i+1)):
            arms=ARMS[rr%6:]+ARMS[:rr%6]
            if (rr//6)%2:
                arms=arms[::-1]
            for place,arm in enumerate(arms):
                r=raw[pos]
                pos+=1
                assert (r['panel'],r['batch'],r['round'],r['position'],r['arm'],r['threads'],r['file'])==(
                    name,i,rr,place,arm,p['threads'],c['file'])
                valid_child(r,c)
                assert (rr,arm) not in seen[p['corpus']]
                seen[p['corpus']][rr,arm]=r
                outside+=r['others_s']
                wall+=r['wall']
        total_wall+=wall
        total_outside+=max(0,outside)
        loads.append(max(0,outside)/wall)
        floor=wall+2+78*.1
        total_floor+=floor
        assert floor-.001<=batch['effort_seconds']<=end-previous+.001
        previous=end
        print('batch',p['corpus'],i,'wall',round(wall,6),'mean outside',round(loads[-1],6))
    effort=sum(b['effort_seconds'] for b in batches)
    assert previous<=timeline['elapsed'] and total_floor+timeline['waited']<=effort+.004
    print('grid 12 exact + 24 discarded + 288 measured. All recorded outputs match.')
    return seen,total_outside/total_wall,sum(x>2 for x in loads)/len(loads)

@lru_cache(None)
def quantile(df):
    return float(t.ppf(.975,df))

def interval(logs,block):
    assert len(logs)%block==0
    vals=[st.mean(logs[j:j+block]) for j in range(0,len(logs),block)]
    m=st.mean(vals)
    h=quantile(len(vals)-1)*st.stdev(vals)/math.sqrt(len(vals))
    return [math.exp(x) for x in (m,m-h,m+h)]

def recalculate(root,seen,mean,high):
    report=read(root/'report.json')
    assert len(report['cells'])==4 and list(report['decisions'])==['guard oneshot']
    assert abs(report['outside']['mean_cpus']-mean)<1e-10 and abs(report['outside']['batches_over_2']-high)<1e-10
    print('outside mean, fraction over two',mean,high)
    checked=[]
    def compare(got,want):
        for x,y in zip(got,want,strict=True):
            checked.append(abs(x-y))
            assert math.isclose(x,y,rel_tol=2e-9,abs_tol=2e-9),(got,want)
    passed=0
    cells=set()
    for x in report['cells']:
        file=x['corpus']
        metric=x['metric']
        cells.add((file,metric))
        by=seen[file]
        def get(rr,a):
            r=by[rr,a]
            return r['api_ms'][0]+(r['drop_ms'] if metric=='drop_inc' else 0)
        def rss(a):
            return st.median(v['rss_kb'] for (r,arm),v in by.items() if arm.startswith(a))
        compare([x['rss_ratio']],[rss('cand')/rss('ctrl')])
        for a in ('cand','ctrl'):
            compare(x['layout'][a],interval([math.log(get(rr,a+'-J'))-math.log(get(rr,a+'-D')) for rr in range(24)],6))
        for arm,label in COMP.items():
            log={l:[math.log(get(rr,'cand-'+l))-math.log(get(rr,arm+'-'+l)) for rr in range(24)] for l in 'DJ'}
            log['pooled']=[st.mean(pair) for pair in zip(log['D'],log['J'],strict=True)]
            compare(x[label+'_by_batch'],interval(log['pooled'],12))
            ok=[]
            for l,v in log.items():
                got=interval(v,6)
                compare(x[label][l],got)
                if label=='aa' and l!='pooled':
                    ok.append(got[1]>=.95 and got[2]<=1.05)
                print('dry',file,metric,label,l,*[f'{z:.8f}' for z in got])
            if label=='aa':
                assert all(ok)==x['aa_pass']
                passed+=sum(ok)
    assert cells=={(x,y) for x in ['binary','heldout-docs'] for y in ['api','drop_inc']}
    assert report['outcome'].startswith('DRY ONLY. No qualification.')
    if passed!=8 or mean>1 or high>.1:
        assert report['decisions']['guard oneshot']['verdict']=='INVALID'
    print('matched scalar values',len(checked),'max absolute difference',max(checked))
    print('A/A intervals inside',passed,'of 8')
    print(report['outcome'])

def main(archive,expected):
    with tempfile.TemporaryDirectory() as td:
        root=unpack(archive,expected,Path(td))
        recalculate(root,*check_records(root,*metadata(root)))
    print('Independent dry-only checks MATCH')

if __name__=='__main__':
    main(Path(sys.argv[1]),sys.argv[2])
