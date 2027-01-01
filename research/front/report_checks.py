"""Check the handoff tables against the independently reconstructed measurements."""
from hashlib import sha256
from itertools import product
import json

from scope import BASE, CURSOR, RUNWAY, SOURCES, DATA, HERE, git

FILES={'wd-256':'Wikidata','silesia':'Silesia'}
SOURCES_BY_LABEL={'base':'0.1.5','cursor':'cursor','cand':'runway'}
DATA_COMMIT='cb60145daaf13ad9ba718de63a89de3e4d6aad83'


def load(name):
    return json.loads((DATA/(name+'.json')).read_text())


def expect(doc,*values):
    row='| '+' | '.join(map(str,values))+' |'
    assert doc.splitlines().count(row)==1,row


def signed_gain(value):
    return f'{(1/value-1)*100:+.2f}%'.replace('-','−')


def decisions():
    summary=load('grid-summary')
    scores={tuple(row['cell']):row for row in summary['cells']}
    assert len(scores)==60 and summary['observations']==5424 and summary['exact']==180
    readme=(HERE/'README.md').read_text()
    paths=(HERE/'PATH.md').read_text()
    chains=load('chains')
    for arm,l in product(('cursor','runway'),'DJ'):
        for (f,c,t,layout),row in scores.items():
            if c=='stream' and layout==l:
                assert row[arm]['wall'][0] > 1/1.10
        def stream(n):
            return scores[('wd-256','stream',n,l)][arm]['wall']
        m,lo,hi=stream(16)
        primary=f'{signed_gain(m)} [{signed_gain(hi)}, {signed_gain(lo)}]'
        model=chains[l][arm]['readback']
        ranges=model['16']['ranges']
        expect(readme,arm,l,signed_gain(stream(10)[0]),primary,signed_gain(stream(20)[0]),
               f"{ranges['rate'][1]:.2f}")
        times=[f'{ranges[k][1]:.3f}' for k in ('p1_only','replay_only','saved')]
        rates=[format(model[n]['ranges']['rate'][1],'.2f') for n in ('10','16','20')]
        spread=f"{ranges['rate'][0]:.2f}–{ranges['rate'][2]:.2f}"
        expect(paths,arm,l,f"{100*(1-model['first']):.2f}%",*times,*rates,spread,model['16']['at12'])
        detail=chains[l][arm]['sensitivity']
        points=[format(detail['scenarios'][k]['rate'][1],'.2f') for k in ('half_1','half_2','chunk_shape')]
        expect(paths,arm,l,*points,f"{detail['first_median_at12_pct']}%")
    for (f,title),l,label in product(FILES.items(),'DJ',SOURCES_BY_LABEL):
        key=f+'/'+('runway' if label=='cand' else label)
        rounds,*stages=chains[l]['services'][key]
        assert rounds==10
        expect(paths,title,l,SOURCES_BY_LABEL[label],*[f'{x:.2f}' for x in stages[:4]])


def storage():
    checks=(HERE/'CHECKS.md').read_text()
    memory=load('memory')
    witness=load('witness')
    guards=load('guards')
    counts=0
    for f,title in FILES.items():
        for kib in (256,1024):
            rows=[witness[f'{f}/{kib}/{a}'] for a in SOURCES_BY_LABEL]
            r=rows[0]
            assert all(x['cap_changes']==0 and x['max_capacity']==r['max_capacity'] for x in rows)
            expect(checks,title,kib,r['chunks'],f"{r['max_capacity']:,}",0)
            counts+=r['chunks']
        for c in ('stream','fresh','cli'):
            cells=[x['metrics'] for x in memory if x['cell'][:2]==[f,c]]
            assert len(cells)==10
            peaks=[max(m[a]['rss_kib']['max'] for m in cells) for a in SOURCES_BY_LABEL]
            expect(checks,title,'CLI' if c=='cli' else c,*[f'{x:,}' for x in peaks])
    assert counts==517
    over=[]
    for a,label in SOURCES_BY_LABEL.items():
        row=guards['pressure'][a]
        expect(checks,label,row['ok'],row['oom'],row['signal'])
        assert row['other']==0
        for cell in memory:
            data=cell['metrics']
            x,y=data[a]['rss_kib'],data['base']['rss_kib']
            assert x['geomean']/y['geomean']<1.0048
            if x['max']/y['max']>1.03:
                over.append((a,cell['cell'],x['max'],y['max']))
    assert over==[('cand',['wd-256','stream',16,'J'],72048,69136)]
    assert not any(r['error_changes'] or r['prefix_changes'] for r in guards['cli'].values())
    cases=load('errors')
    for a in SOURCES_BY_LABEL:
        assert not cases[a]['changes'] and cases[a]['prior_seed_matches']
        assert [cases[a][k] for k in ('exact_valid_calls','refusals','header_calls')]==[14602,26712,686]


def pins():
    handoff=(HERE/'HANDOFF.md').read_text()
    for key in (BASE,CURSOR,RUNWAY):
        assert key in handoff and git('rev-parse',key+':src') in handoff
    assert DATA_COMMIT in handoff
    tree=git('rev-parse',DATA_COMMIT+':research/front/data')
    assert tree in handoff and tree==git('rev-parse','HEAD:research/front/data')
    assert sha256((HERE/'SHA256SUMS').read_bytes()).hexdigest() in handoff
    # Also check intermediate commits, so reverted out-of-scope code would be visible.
    files=git('log','--format=','--name-only',BASE+'..HEAD').splitlines()
    assert all(f in SOURCES or f.startswith('research/front/') for f in files if f)


def check():
    decisions()
    storage()
    pins()
    print('Handoff identities, source history, intervals, path and storage tables verified.')


if __name__=='__main__':
    assert __debug__
    check()
