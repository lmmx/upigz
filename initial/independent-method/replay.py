"""Generate small synthetic records to test replay, never invoke a decoder.

Use a scratch export of the fb898e1 subtrees bench/physical{,_w5,_m3a},
bench/fresh_followup and file bench/qual_corpus.py. Run with python3 -I replay.py.
"""
import copy
import hashlib
import json
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
d=Path(__file__).resolve().parent
sys.path.insert(0,str(d/'bench'/'fresh_followup'))
import fresh
import test_physical as test

plan=fresh.plan()
def fixture():
    s,b=test.synthetic(plan,ms=10.0,sd=.005)
    for x in s:
        x.update(wall=.015,err="",cpu=.03)
    for x in b:
        x['effort_seconds']=20
        x['machine']['executables']={a:hashlib.sha256(a[-1].encode()).hexdigest() for a in fresh.m3a.panels.ARMS}
    rows=[]
    for p in plan['panels']:
        c=plan['corpora'][p['corpus']]
        for a in fresh.m3a.panels.ARMS:
            rows.append(dict(panel=fresh.m3a.name(p),arm=a,termination='success',err='',sha256=c['raw_sha256'],hash=c['hash'],
                out_bytes=c['raw_bytes'],path=fresh.m3a.M3A if a.startswith('ctrl') else fresh.m3a.CANDIDATE,
                chunks_kept=3,stretches=1))
    return s,b,rows
def first_and_second(s,b,r):
    b[0],b[1]=b[1],b[0]
    n=6*plan['rounds_per_batch']
    s[:2*n]=s[n:2*n]+s[:n]
def wrong_file(s,b,r):
    for x in b:
        x['machine']['files']={'x.gz':'0'*64}
def footprints(s,b,r):
    for x in b:
        x['machine']['executables']={a:"abc"+a[-1] for a in fresh.m3a.panels.ARMS}
def over_budget(s,b,r):
    for x in b:
        x['effort_seconds']=50.0
def release_loss(s,b,r):
    for x in s:
        if x['arm'].startswith(('cand','same')) and 'source-20-' in x['panel']:
            x['drop_ms']=1.1
def repeat():
    original=fixture()
    for name,operation in {
        "uniform reference":lambda s,b,r:None,
        "cross-panel batches exchanged":first_and_second,
        "uniformly wrong file pins":wrong_file,
        "fake executable hashes":footprints,
        "sum effort 4150 seconds":over_budget,
        "missing timed termination":lambda s,b,r:s[0].pop('termination'),
        "failed preflight, length 0":lambda s,b,r:r[0].update(termination='exit 1',err='bad',out_bytes=0),
        "nonempty file replaced by empty completion":lambda s,b,r:None,
        "bad timed output":lambda s,b,r:s[0].update(out_bytes=0),
        "candidate path mismatch":lambda s,b,r:r[0].update(path='fallback'),
        "release-only source loss":release_loss,
    }.items():
        s,b,r=copy.deepcopy(original)
        operation(s,b,r)
        with tempfile.TemporaryDirectory(dir=d) as root:
            tmp=Path(root)
            (tmp/'plan.json').write_text(json.dumps(plan))
            (tmp/'complete.txt').write_text("" if name.startswith("nonempty") else "83 batches, 0 s waited for a quiet machine\n")
            for fn,rows in (('samples',s),('batches',b),('exactness',r)):
                (tmp/(fn+'.jsonl')).write_text("".join(json.dumps(row)+"\n" for row in rows))
            answer=fresh.m3a.judge(tmp,plan)
            print(name,"=>",answer['outcome'],flush=True)
if __name__=='__main__':
    repeat()
