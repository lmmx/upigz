"""Independent check of local justification. Read-only. No use of the physical decision code."""
import csv
import io
import json
import math
from pathlib import Path
import random
import statistics as st
import sys
sys.path.insert(0,str(Path(__file__).resolve().parent))
from source import CONTROL,EVIDENCE,FIRST,HEAD,SELECTED,PLAN,blob,digest
from dry import interval

def records(group):
    data={}
    for line in blob(EVIDENCE,group+'.sha256').decode().splitlines():
        want,name=line.split('  ./',1)
        raw=blob(EVIDENCE,f'{group}/{name}')
        assert digest(raw)==want and name not in data
        data[name]=raw
    return data

def order(meta):
    rng=random.Random(meta['seed'])
    draws=[]
    arms=meta['arms']
    n=len(arms)
    for file,threads in meta['cells']:
        for p in range(meta['pairs']):
            if p%n==0:
                base=rng.sample(arms,n)
            shifted=[base[(p+1+k)%n] for k in range(n)]
            draws.extend((file,threads,p,l,shifted) for l in 'DJ')
    rng.shuffle(draws)
    for name,t,p,l,v in draws:
        for rev in (0,1):
            for pos,a in enumerate(v[::1-2*rev]):
                yield name,t,l,p,rev,pos,a

plan=json.loads(blob(HEAD,PLAN))
for group,seed,pairs,count,npre in [('validate',2991,60,8640,72),('extra',2992,24,1536,32),('small',2993,12,288,12)]:
    data=records(group)
    m=json.loads(data['inputs.json'])
    summary=json.loads(data['summary.json'])
    assert m['seed']==seed and m['pairs']==pairs and m['cand']==m['same']==SELECTED==m['harness']
    if group!='small':
        assert m['ctrl']==CONTROL
    if group!='validate':
        assert m['base']==FIRST
    else:
        assert m['cells']==[[p['corpus'],p['threads']] for p in plan['panels']]
        assert m['arms']==['cand','same','ctrl']
    pins=plan['corpora']|m.get('extra_inputs',{})
    pre=[json.loads(s) for s in data['preflight.jsonl'].splitlines()]
    assert len(pre)==npre
    for r,(c,l,a) in zip(pre,[(c,l,a) for c in m['cells'] for l in 'DJ' for a in m['arms']],strict=True):
        pin=pins[c[0]]
        assert (r['cell'],r['layout'],r['arm'])==(c,l,a)
        assert r['sha256']==pin['raw_sha256'] and r['hash']==pin['hash'] and r['out_bytes']==pin['raw_bytes']
        assert r['path']==('w3_m3a_lin_composed' if a=='ctrl' else 'm3a_repaired')
        if a!='ctrl':
            assert r['chunks_kept']>=2
            if c[0]=='small':
                assert (r['stretches'],r['chunks_kept'],r['fp_recoveries'])==(1027,1027,0)
            else:
                assert r['stretches']==1
    rows={}
    for entry,spec in zip(csv.DictReader(io.StringIO(data['samples.csv'].decode())),order(m),strict=True):
        key=tuple(entry[k] for k in ('file','threads','layout','pair','reverse','position','arm'))
        assert key==tuple(map(str,spec))
        c,t,l,p,r,_,a=spec
        assert entry['hash']==pins[c]['hash'] and int(entry['bytes'])==pins[c]['raw_bytes']
        x,d,rss=[float(entry[k]) for k in ('api_ms','drop_ms','rss_kib')]
        assert all(math.isfinite(v) and v>0 for v in [x,d,rss])
        rows[c,t,l,p,r,a]=(x,x+d,rss)
    assert len(rows)==count
    print('local',group,'manifest',len(data),'files,',count,'timed,',npre,'preflights')
    inside=0
    flagged=set()
    for c,t in m['cells']:
        stored=summary[f'{c}/{t}']['ratios']
        def vals(a,k,layouts):
            return [st.mean(math.log(rows[c,t,l,p,r,a][k]) for l in layouts for r in (0,1)) for p in range(pairs)]
        def contrast(a,b,k,layouts):
            logs=[x-y for x,y in zip(vals(a,k,layouts),vals(b,k,layouts),strict=True)]
            return interval(logs,1)
        def rss(a):
            return st.median(v[2] for key,v in rows.items() if key[:2]==(c,t) and key[-1]==a)
        for a in stored:
            assert abs(stored[a]['rss']-rss('cand')/rss(a))<1e-9
            for k,label in enumerate(('api_ms','incl')):
                ratios={l:contrast('cand',a,k,l) for l in ('D','J','DJ')}
                for l,v in ratios.items():
                    assert all(abs(x-y)<5.001e-6 for x,y in zip(v,stored[a][label][l],strict=True))
                    if a=='same' and l!='DJ' and v[1]>=.95 and v[2]<=1.05:
                        inside+=1
                if a=='ctrl' and group=='validate':
                    d,j,dj=ratios.values()
                    risk=max(d[0],j[0],dj[2])>1.03 if pins[c]['primary'] else max(d[2],j[0],dj[2])>1.05
                    if risk or rss('cand')/rss(a)>1.1:
                        flagged.add((c,t))
                    if (c,t) in [('heldout-docs',10),('heldout-docs',20),('binary',20),('wd-256',10)]:
                        print('sensitivity same/ctrl',c,t,label,*[f'{x:.6f}' for x in contrast('same','ctrl',k,'DJ')])
                if a!='same':
                    print(c,t,label,'cand/'+a,'D,J,pooled,lo,hi',*[f'{v:.6f}' for v in (ratios['D'][0],ratios['J'][0],*ratios['DJ'])])
    print('copy intervals within [0.95,1.05]',inside,'of',len(m['cells'])*4)
    if group=='validate':
        print('full precision local followup cells',sorted(flagged))
        assert not flagged and inside==19
    else:
        assert inside==0
print('Local diagnostics MATCH. No workstation inference.')
