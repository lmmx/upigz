"""Primary readback plus pre-specified shape and execution-order sensitivities."""
import gzip
import json
import os
from pathlib import Path
from statistics import median
from collections import defaultdict

from inspect_work import DATA, OLD, service
from model import price, critical, estimate


def service_by_chunk(layout, arm):
    raw = defaultdict(lambda:defaultdict(list))
    for line in gzip.open(DATA/f'cuts-{layout}.jsonl.gz','rt'):
        f,name,index,rows = json.loads(line)
        if f != 'wd-256' or name not in ('base',arm):
            continue
        for r in rows:
            raw[name][r[1]].append([r[j]/1e6 for j in (6,8,9)])
    assert all(len(raw[k][c]) == 10 for k in ('base',arm) for c in range(153))
    meds = {k: [list(map(median,zip(*raw[k][c]))) for c in range(153)] for k in ('base',arm)}
    return [[x/y for x,y in zip(a,b,strict=True)] for a,b in zip(meds[arm],meds['base'],strict=True)]


def halves(layout,arm):
    text=(DATA/f'confirm-{layout}.log').read_text().splitlines()
    raw=defaultdict(list)
    for line in text:
        if line.startswith('exact'):
            continue
        if not line.startswith('round'):
            k,f=line.split()
        elif f=='wd-256' and k in ('base',arm):
            vals=json.loads(line.split('stages ')[1])
            raw[k].append([vals[j] for j in (0,2,3)])
    assert all(len(x)==10 for x in raw.values())
    return [[median(a)/median(b) for a,b in zip(zip(*raw[arm][i:i+5]),zip(*raw['base'][i:i+5]))]
            for i in (0,5)]


def sensitivity(layout, arm, factors):
    w = price.services(Path(os.environ['P']) / 'evidence/wd-256-ship-m1.csv')
    shape = service_by_chunk(layout,arm)
    sums=list(map(sum,zip(*w)))
    anchor=json.loads((OLD/'updated.json').read_text())['16']
    wall=anchor['wall_ms']
    halves_raw=halves(layout,arm)
    cuts=[(f'half_{i+1}',a) for i,a in enumerate(halves_raw)]
    # Integer percentage reductions only. No monotonicity assumption across tie switches.
    cuts.extend((f'p1_reduction_{pct}',[1-pct/100,*factors[1:]]) for pct in range(0,26))
    points=defaultdict(list)
    for active in anchor['active']:
        for useful in (0.83,0.91,0.96):
            for pressure in (0.9,1,1.2):
                s = wall*active*useful/(sums[0]+sums[1]+pressure*sums[2]+sums[4])
                costs=[[v*s*(pressure if i in (2,3) else 1) for i,v in enumerate(row)] for row in w]
                shaped=[[a*x,b,c*y,d*z,e] for (a,b,c,d,e),(x,y,z) in zip(costs,shape,strict=True)]
                primary=[[a*factors[0],b,c*factors[1],d*factors[2],e] for a,b,c,d,e in costs]
                for assist in (False,True):
                    before=critical.charge(price,costs,16,[1,1,1],assist)
                    if before > wall:
                        continue
                    def add(label,jobs):
                        after=price.run(jobs,16,[1,1,1],assist)[0]
                        points[label].append(268.385295/(wall-(before-after)))
                    add('chunk_shape',shaped)
                    add('primary',primary)
                    for label,(u,v,t) in cuts:
                        add(label,[[a*u,b,c*v,d*t,e] for a,b,c,d,e in costs])
    assert all(len(x)==54 for x in points.values())
    def summary(r):
        return dict(rate=[round(f(r),5) for f in (min,median,max)],at12=sum(x>=12 for x in r))
    series = {k:summary(v) for k,v in points.items()}
    first = next((i for i in range(26) if
                  median(points[f'p1_reduction_{i}'])>=12),None)
    return dict(halves=halves_raw,first_median_at12_pct=first,scenarios=series)


def outcomes():
    out={}
    for layout in ('D','J'):
        rows=service(DATA/f'confirm-{layout}.log')
        group=out[layout]=dict(services=rows)
        for arm in ('cursor','runway'):
            factors=[rows['wd-256/'+arm][i]/rows['wd-256/base'][i] for i in (1,3,4)]
            sim=estimate(*factors)
            details=sensitivity(layout,arm,factors)
            assert details['scenarios']['primary']['rate']==sim[16]['ranges']['rate']
            group[arm]=dict(readback=sim,sensitivity=details)
    return out


if __name__=='__main__':
    assert __debug__
    print(json.dumps(outcomes(),indent=2))
