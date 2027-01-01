"""Recompute all numerical conclusions from the committed VM evidence, without timing."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from scope import DATA, HERE, BASE, START, MASTER, GROUP, TOOLS, CURSOR, RUNWAY, git, record
import score
import work
from inspect_work import OLD, service, report


def exact(path, obj):
    assert json.loads(Path(path).read_text()) == json.loads(json.dumps(obj)), path


def recompute(source, destination, *args):
    actual = subprocess.check_output([sys.executable, HERE/source, *args])
    assert actual == (DATA/destination).read_bytes(), (source, destination)


def pinned_inputs():
    for env,pin in (('G',GROUP),('T',TOOLS)):
        wd=Path(os.environ[env])
        assert git('-C',str(wd),'rev-parse','HEAD')==pin
        assert not git('-C',str(wd),'diff','HEAD','--name-only')
    assert Path(os.environ['P']).resolve() == Path(os.environ['T']).resolve()/'research/decode_budget'
    assert git('rev-parse','v0.1.5^{commit}')==BASE
    exact(DATA/'scope.json',record())
    # Every path covered by the hashes is a checked-in relative path.
    manifest=HERE/'SHA256SUMS'
    if manifest.exists():
        files=set()
        for line in manifest.read_text().splitlines():
            sha,path=line.split('  ',1)
            assert path.startswith('data/') and '..' not in path
            assert hashlib.sha256((HERE/path).read_bytes()).hexdigest()==sha,path
            assert path not in files
            files.add(path)
        assert files=={str(p.relative_to(HERE)) for p in DATA.rglob('*') if p.is_file()}
        print(len(files),'raw and derived files match SHA256SUMS')
    print('Release, source, worker-start separation and inputs verified.')


def preliminary():
    exact(DATA/'before.json',report(['base-wd-256','base-silesia']))
    recompute('precursors.py','development.json')
    calc=work.calculate(extra=True)
    exact(DATA/'work.json',calc)
    assert (HERE/'WORK.md').read_text()==work.render(calc)
    shapes={a:json.loads(b.split(' ',1)[1]) for a,b in
            (line.split(' ',1) for line in (DATA/'structure.txt').read_text().splitlines())}
    bins=[list(r.split()) for r in (DATA/'density.txt').read_text().splitlines()]
    for f in ('wd-256','silesia'):
        rows=[list(map(int,r[1:])) for r in bins if r[0]==f]
        assert sum(r[1] for r in rows)==(7632 if f=='wd-256' else 3296)
        assert [sum(r[i] for r in rows) for i in (2,3)]==[shapes[f][0],shapes[f][13]]
    assert subprocess.check_output([sys.executable,OLD.parent/'exposure.py',OLD/'trace.jsonl.gz'])==(OLD/'exposure.txt').read_bytes()
    assert subprocess.check_output([sys.executable,OLD.parent/'critical.py',os.environ['P']])==(OLD/'critical.json').read_bytes()
    print('Development screens, profile totals, shape census and earlier dependencies verified.')


def pricing():
    from model import estimate
    predata=dict(packed=(.85,.86,.86),turn=(.84,.87,.87),split=(.85,.87,.84),
                 cursor=(.85,.866,.85),length=(.86,.86,.85),fields=(.854,.87,.84),
                 count=(.87,.86,.84),runway=(.86,.865,.85))
    for name,ratios in predata.items():
        forecast='forecast.json' if name=='packed' else f'{name}-forecast.json'
        exact(DATA/forecast,estimate(*ratios))
        path='length-alone' if name=='length' else name
        d=service(DATA/(path+'.log'))
        pair=d['wd-256/'+name],d['wd-256/base']
        post=estimate(*(pair[0][i]/pair[1][i] for i in (1,3,4)))
        post['services']=d
        exact(DATA/(name+'-model.json'),post)
    recompute('chains.py','chains.json')
    print('Eight forecasts, all service readbacks, path reruns and sensitivities verified.')


def grid():
    with (DATA/'grid/samples.jsonl').open() as f:
        meta=json.loads(next(f))
    assert meta['source'][::4]==[RUNWAY,CURSOR]
    for path,digest in meta['binaries'].items():
        assert digest+'  '+path in (DATA/'build.log').read_text().splitlines()
    for path,body in score.derived().items():
        assert path.read_text()==body,path
    print('180 exact records, 60 cells, all 5,424 observations in order, all scores and memory summaries verified.')


def supporting():
    subprocess.run([sys.executable,HERE/'confirm.py'],check=True)
    recompute('profiles.py','profiles.json')
    recompute('admission.py','admission.txt')
    import traffic
    assert (HERE/'TRAFFIC.md').read_text()==traffic.render()
    import singles
    actual=singles.diagnose()
    exact(DATA/'singles.json',actual)
    assert (HERE/'SINGLES.md').read_text()==singles.render(actual,json.loads((DATA/'profiles.json').read_text()))
    recompute('guards.py','guards.json')
    recompute('errors.py','errors.json')
    recompute('headers.py','header-results.txt')
    recompute('prefix.py','prefix.txt')
    recompute('witness.py','witness.json',DATA/'witness')
    for name in ('cursor','cand'):
        log=(DATA/f'test-{name}.log').read_text()
        assert log.count('test result: ok.')==11 and 'test result: FAILED' not in log
        for cases,times in ((34,3),(22,2),(7,2),(2,2)):
            assert log.count('test result: ok. '+str(cases)+' passed; 0 failed')==times
    for f in ('symbols.txt','retention.txt'):
        lines=(DATA/f).read_text().splitlines()
        assert {r.split()[0] for r in lines}=={'base','cursor','cand'}
    symbols=(DATA/'symbols.txt').read_text().splitlines()
    assert len(symbols)==3 and len({r.split(' ',1)[1] for r in symbols})==1
    print('Work, origin and storage evidence, writer transcripts and pressure results verified.')


if __name__=='__main__':
    assert __debug__
    pinned_inputs()
    grid()
    preliminary()
    supporting()
    pricing()
    import report_checks
    report_checks.check()
    print('Evidence verified. Preserved negative results are not qualification passes.')
