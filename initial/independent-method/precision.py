"""Recalculate fresh precision from #34's archived samples and a proposed grid.
Only read the existing receipt. No child executions, no other campaign inputs.
Usage: python3 -I precision.py RUN_DIR PLAN_JSON
"""
from collections import defaultdict
from hashlib import sha256
from math import exp, log, sqrt
import json
from pathlib import Path
from statistics import mean, stdev
import sys

from scipy.integrate import quad
from scipy.stats import chi2, norm, nct, t

root, fresh_file = map(Path,sys.argv[1:])
old = json.loads((root/'plan.json').read_text())
fresh = json.loads(fresh_file.read_text())
assert sha256((root/'plan.json').read_bytes()).hexdigest() == '67417087272b1e86ca1a3c27b1e5428e982dc9b9f8923f225d9e9f12b368b228'
assert sha256((root/'samples.jsonl').read_bytes()).hexdigest() == '29d00de3234d6916ffe91dc94a0a321102f0ddd5cee61711af834e9b9d0be3c0'
assert fresh['prespin_ms']==100 and fresh['rounds_per_batch']==24
assert fresh['budget_seconds']==3600 and fresh['wait_seconds']==900
panels = [p for p in old['panels'] if p['mode']=='oneshot']
assert len(panels)==len(fresh['panels'])==12
assert {p['corpus'] for p in panels}==set(fresh['corpora'])
assert all(old['corpora'][c]==pin for c,pin in fresh['corpora'].items())
by = defaultdict(list)
for row in (root/'samples.jsonl').read_text().splitlines():
    r = json.loads(row)
    if r['panel'].startswith('guard-oneshot-'):
        by[r['file'],r['threads']].append(r)

def aa_coverage(n,s):
    # A single layout x metric. Use actual asymmetric log limits.
    df=n//6-1
    se=s*sqrt(2/n)
    bound=t.ppf(.975,df)
    def cover(x):
        half=bound*sqrt(x/df)
        a=log(.95)/se+half
        b=log(1.05)/se-half
        return max(0.,norm.cdf(b)-norm.cdf(a))*chi2.pdf(x,df)
    return quad(cover,0,chi2.ppf(1-1e-10,df),epsabs=1e-9)[0]
def p_primary(n,s,delta):
    # One primary in one metric. Pool equally across two independent layouts.
    df=n//6-1
    return nct.cdf(-t.ppf(.975,df),df,(log(1+delta)-log(1.03))*sqrt(n)/s)
print('case,threads,sd,planned,n,minutes,A/A_per_check,pooled_typical_halfwidth_log,p_upper_0pct,p_upper_1pct,p_upper_2pct')
budget=0
tests=0
joint=1
union=0
rounds=0
allprimary=[1]*3
for a,b in zip(panels,fresh['panels'],strict=True):
    assert {**a, 'batches': b['batches']} == b
    c,th=a['corpus'],a['threads']
    rows=by[old['corpora'][c]['file'],th]
    assert len(rows)==a['batches']*144
    values=defaultdict(list)
    for row in rows:
        for release in (False,True):
            values[row['arm'],release].append(log(row['api_ms'][0]+(row['drop_ms'] if release else 0)))
    largest=max(map(stdev,values.values()))
    s=max(largest*1.25,.05)
    n=48
    while sqrt(2/n)*s*(t.ppf(.975,n//6-1)+norm.ppf(1-.02/96)) > log(1.05):
        n+=24
    assert b['batches']*24==n
    rounds+=n
    minutes=(n*6*(25/24)*(.1+mean(r['wall'] for r in rows))+2.5*n/24)/60
    budget+=minutes
    tests+=4
    coverage=aa_coverage(n,s)
    union+=4*(1-coverage)
    joint*=coverage**4
    halfwidth=s*t.ppf(.975,n//6-1)/sqrt(n)
    power=[]
    if old['corpora'][c]['primary']:
        power=[p_primary(n,s,x) for x in (0,.01,.02)]
        allprimary=[a*p for a,p in zip(allprimary,power,strict=True)]
    print(c,th,f'{largest:.6f}',f'{s:.6f}',n,f'{minutes:.3f}',f'{coverage:.6f}',f'{halfwidth:.5f}',*[f'{v:.4f}' for v in power],sep=',')
print(f'rounds {rounds}, A/A tests {tests}, minutes {budget:.5f}, timed {rounds*6}, preflights {len(panels)*6}, discarded {rounds//24*6}')
print(f'predicted A/A all fit (independent checks) {joint:.5f}, union lower bound (same marginals) {1-union:.5f}')
print('predicted all primary upper bounds inside, one metric, independent files and threads, true 0%, 1%, 2%',*[f'{p:.4f}' for p in allprimary])
print('predicted all primary upper bounds inside, two metrics also independent, true 0%, 1%, 2%',*[f'{p*p:.4f}' for p in allprimary])
