"""Recompute both development screens from their original row order and seed."""
import json
import os
from pathlib import Path
from random import Random
import sys

from scope import DATA
sys.path.insert(0,os.environ['P'])
from screen import score


def check(filename,variants,pairs,seed,cells):
    lines=iter(map(json.loads,(DATA/filename).read_text().splitlines()))
    header=next(lines)
    assert header['cpus']==[0,1,2,3] and (header['seed'],header['pairs'])==(seed,pairs)
    names=['base',*variants]
    assert set(header['hashes'])=={a+'-D' for a in names}
    for f,n in cells:
        for arm in names:
            assert next(lines)==dict(check=[f,'stream',n,'D',arm],equal=True)
    names.append('dup')
    rng=Random(seed)
    results=[]
    for f,n in cells:
        key=[f,'stream',n,'D']
        observations={a:[] for a in names}
        for i in range(pairs):
            order=names.copy()
            rng.shuffle(order)
            for j,a in enumerate(order+order[::-1]):
                cell,x,y,arm,row=next(lines)
                assert cell==key and (x,y,arm)==(i,j,a)
                assert len(row)==5 and min(row[:4])>0 and row[0]<=row[1]
                observations[a].append(row)
        computed=dict(cell=key,scores=score(observations))
        assert next(lines)==computed
        results.append(computed)
    assert next(lines,None) is None
    return header['hashes'],results


if __name__=='__main__':
    assert __debug__
    wd,sil='wd-256','silesia'
    a,one=check('first.jsonl',['packed','split','cursor'],6,1071,[(wd,4),(wd,16),(wd,20),(sil,16)])
    b,two=check('second.jsonl',['cursor','runway'],8,1091,[(wd,4),(wd,16),(sil,4),(sil,16)])
    for key in ('base-D','cursor-D'):
        assert a[key]==b[key]
    print(json.dumps(dict(first=one,second=two),indent=2))
