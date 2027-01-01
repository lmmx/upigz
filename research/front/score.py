"""Render all locked cells, controls and guards. No sampling or exclusions."""
from collections import defaultdict
import json
from statistics import geometric_mean

from grid import CELLS, COLUMNS, verify
from scope import DATA

HERE = DATA.parent
ARMS = ('cursor','runway')


def ratio(q):
    v,lo,hi = q
    return f'{v:.3f} [{lo:.3f}, {hi:.3f}]'


def flags(s):
    wall,lo,_ = s['wall']
    return [name for name,hit in [('wall > 1.03',wall>1.03),('wall CI > 1',lo>1),
                                  ('RSS > 1.03',s['rss'][0]>1.03)] if hit]


def memory():
    # Process peak RSS and API retained RSS answer different questions.
    raw = defaultdict(lambda:defaultdict(list))
    lines = (DATA/'grid/samples.jsonl').read_text().splitlines()
    for line in lines[1:-1]:
        cell,_,rows=json.loads(line)
        for arm,values in rows:
            raw[tuple(cell)][arm].append(values)
    table = []
    for cell in CELLS:
        stats = {}
        for arm,rows in raw[cell].items():
            metrics={}
            for k in ('rss_kib','load_kib','retained_kib','dropped_kib','faults'):
                xs = [v[COLUMNS.index(k)] for v in rows]
                metrics[k]={'max':max(xs),'geomean':round(geometric_mean(xs),3) if min(xs)>0 else None}
            stats[arm]=metrics
        table.append(dict(cell=cell,metrics=stats))
    return table


def status(rows):
    scores={}
    for arm in ARMS:
        wd = {tuple(c['cell'][2:]): c[arm] for c in rows if tuple(c['cell'][:2])==('wd-256','stream')}
        reasons=[(c['cell'],flags(c[arm])) for c in rows if flags(c[arm])]
        good = [l for l in ('D','J') if wd[16,l]['wall'][0]<=1/1.10 and wd[16,l]['wall'][2]<1
                and wd[16,l]['cpu'][0]<1 and all(wd[n,l]['wall'][0]<1 for n in (10,20))]
        peaks=[c[arm]['rss'][0] for c in rows]
        scores[arm]=dict(primary_layouts_cleared=good,flags=reasons,rss_ratio=[min(peaks),max(peaks)],
                         wd_stream={f'{n}{l}':dict(wall=wd[n,l]['wall'],cpu=wd[n,l]['cpu'],
                                                   gain_pct=round(100*(1/wd[n,l]['wall'][0]-1),2))
                                    for n in (1,4,10,16,20) for l in ('D','J')})
    controls=[c for c in rows if 'control' in c]
    scores['controls']=dict(count=len(controls),
        exclude_parity=[c['cell'] for c in controls if not c['control']['wall'][1]<=1<=c['control']['wall'][2]])
    return scores


def render(data):
    rows = data['cells']
    assert len(rows)==60 and data['observations']==5424 and data['exact']==180
    summaries = status(rows)
    lines=['# Matched process results','',
           'Each row uses the same published 0.1.5 observations for both comparisons. '
           'A ratio below one is faster or smaller. Wall shows the geometric time ratio and its '
           'two-sided 95% paired interval. CPU is the corresponding CPU time ratio. '
           'Peak is the process maximum RSS ratio. Gain is the reciprocal wall ratio minus one. '
           'All calls are fresh processes. Stream and fresh time the public API. CLI uses the '
           'whole command. D and J apply to both the library and caller.','',
           'The 4-CPU VM oversubscribes at 10, 16 and 20. These are exploratory intervals across '
           'mirrored blocks. There is no adjustment across endpoints. A dash in A/A indicates '
           'that the design had no duplicate in that cell. See [the plan](SCREEN.md), '
           '[source keys and clocks](data/grid/samples.jsonl), [all scores](data/grid-summary.json), '
           '[resident memory](data/memory.json) and [the list of flags](data/decision.json).','',
           '## Wikidata streaming at 16 workers','',
           '| Arm | Layout | Base ms | Arm ms | Wall [95%] | Gain | CPU [95%] | Peak | A/A wall [95%] |',
           '|---|---|---:|---:|---|---:|---|---:|---|']
    for arm in ARMS:
        a = 'cursor' if arm=='cursor' else 'cand'
        for row in rows:
            f,c,t,l = row['cell']
            if (f,c,t) != ('wd-256','stream',16):
                continue
            x = row[arm]
            lines.append(f"| {arm} | {l} | {x['base'][0]:.2f} | {x[a][0]:.2f} | {ratio(x['wall'])} | "
                         f"{100*(1/x['wall'][0]-1):+.1f}% | {ratio(x['cpu'])} | {x['rss'][0]:.3f} | "
                         f"{ratio(row['control']['wall'])} |")
    for f,title in (('wd-256','Wikidata'),('silesia','Silesia')):
        for c in ('stream','fresh','cli'):
            lines.extend(['',f'## {title} · {c.upper() if c=="cli" else c}','',
                '| Workers | Layout | Blocks | 0.1.5 ms | Cursor wall [95%] | CPU | Peak | Runway wall [95%] | CPU | Peak | A/A wall [95%] |',
                '|---:|---|---:|---:|---|---:|---:|---|---:|---:|---|'])
            for row in rows:
                if tuple(row['cell'][:2])!=(f,c):
                    continue
                n,l = row['cell'][2:]
                x = row['cursor']
                line = f"| {n} | {l} | {x['pairs']} | {x['base'][0]:.2f} |"
                for arm in ARMS:
                    a = row[arm]
                    desc = ratio(a['wall'])
                    if flags(a):
                        desc='**'+desc+'**'
                    line += f" {desc} | {a['cpu'][0]:.3f} | {a['rss'][0]:.3f} |"
                lines.append(line+' '+(ratio(row['control']['wall']) if 'control' in row else '–')+' |')
    lines.extend(['','## Guard flags','',
        'Bold entries meet at least one predeclared guard criterion. The test uses the '
        'archived ratios before display rounding. Flags prompt caution even when an interval '
        'is wide. A/A is never subtracted.',''])
    for arm in ARMS:
        obj=summaries[arm]
        lo,hi=obj['rss_ratio']
        lines.append(f"* **{arm}** has {len(obj['flags'])} flagged cells. Peak RSS ratios span {lo:.4f}–{hi:.4f}.")
        for (f,c,t,l),why in obj['flags']:
            lines.append(f"  * {f} {c}, {t} workers {l} ({', '.join(why)})")
    q=summaries['controls']
    lines.append(f"* {len(q['exclude_parity'])} of {q['count']} A/A wall intervals exclude parity.")
    return '\n'.join(lines)+'\n'


def derived():
    scores=verify(DATA/'grid')
    records={DATA/'grid-summary.json':scores,DATA/'memory.json':memory(),
             DATA/'decision.json':status(scores['cells'])}
    return {**{p:json.dumps(v,indent=2)+'\n' for p,v in records.items()},HERE/'GRID.md':render(scores)}


if __name__=='__main__':
    assert __debug__
    for path,body in derived().items():
        path.write_text(body)
