"""Reconcile development profiles, including the separate length-compilation function."""
from collections import defaultdict
import gzip
import json
from statistics import median
import sys

from inspect_work import DATA, count, report, service

ORDER = ('packed','turn','split','cursor','length','fields','count','runway')
HEADS = ('3d62f35','c6bbdb8','4fb62f9','a6774aa','dd3e12f','14aff53','fb6277c','cb5bb6f')
INPUTS = ('wd-256','silesia')


def function_ir(path, target):
    total=0
    with gzip.open(path,'rt') as stream:
        for line in stream:
            if line.startswith('events:'):
                index=line.split().index('Ir')
            elif line.startswith('fn='):
                func=line[3:].strip()
            elif line[:1].isdigit() and func==target:
                total+=int(line.split()[index])
    return total


def calculate(extra=False):
    arms=['base','single',*ORDER]
    if extra:
        arms+=['joinoff','sparse']
    data=report([a+'-'+c for a in arms for c in INPUTS])
    for c in INPUTS:
        key='length-'+c
        full=function_ir(DATA/(key+'.cg.gz'),'upigz::decode::tokens::complete_lengths')
        assert full>0
        data['here'][key]['length_part_of_other_Ir']=full
    data['phases_ms']={}
    clocks=defaultdict(list)
    for line in (DATA/'clocks.log').read_text().splitlines():
        if line.startswith('round '):
            clocks[k].append(json.loads(line.split('phases ')[1]))
        elif not line.startswith('exact'):
            k=line
    for key,v in clocks.items():
        assert len(v)==6
        data['phases_ms'][key]=[round(median(a)/1e6,5) for a in zip(*v,strict=True)]
    data['probes']={}
    for a,h in zip(ORDER,HEADS,strict=True):
        ref=json.loads((DATA/(a+'-model.json')).read_text())
        log='length-alone' if a=='length' else a
        measured=service(DATA/(log+'.log'))
        assert ref['services']==measured
        stage={}
        for c in INPUTS:
            release=measured[c+'/base']
            candidate=measured[c+'/'+a]
            assert release[0]==candidate[0]==6
            stage[c]=[candidate[i]/release[i] for i in (1,3,4)]
        assert stage['wd-256']==[ref[k] for k in ('first','worker','striped')]
        f='forecast.json' if a=='packed' else a+'-forecast.json'
        pre=json.loads((DATA/f).read_text())
        data['probes'][a]=dict(head=h,forecast_P1=pre['first'],services=stage,
                               forecast=pre['16']['ranges']['rate'][1],
                               modeled=ref['16']['ranges']['rate'][1],at12=ref['16']['at12'])
    data['possible_overlap']=service(DATA/'length.log')
    if extra:
        data['ablation']={l:service(DATA/f'ablation-{l}.log') for l in ('D','J')}
    return data


def render(data):
    lines=['# Where the first-pass work went','',
           'The archived predecessor’s **+42.386M** on Wikidata is a net first-pass change. '
           'First, the snapshot and packet version saved 34.288M in discovery. Adding the old '
           'paired codes to that version cost 76.674M. Of this, 34.754M went to the new join function, '
           '42.172M to the decode body, with a 0.252M saving elsewhere in pass one. The combined '
           'byte replay saved 129.749M. [Exact function arithmetic](FORECAST.md) · '
           '[raw predecessor counts](https://github.com/lmmx/upigz/tree/04b9c748844755eecd8cfa618b90923755ff3eda/research/successor/data/cache).','',
           'Classification is by machine function. Calls such as memcpy with no trustworthy caller '
           'attribution remain outside pass one. Setup includes ordinary tables plus the new join. '
           'Old and new joins are separate functions. Length expansion is a separate subset of '
           'the remaining first-pass functions. Most of the dispatch and storage hot path is '
           'inlined, so there is no unique instruction cost per Rust statement.','',
           '## Development probes','',
           'Six measured calls per arm, per file, at the same 256 KiB cuts. Each row uses its '
           'own interleaved 0.1.5 control. Ratios below one are faster. The percentages are '
           'service ratios, independent of the absolute model. Do not rank candidates by '
           'the best model point from different blocks. The one possible overlap is kept in '
           '[length.log](data/length.log) and superseded by [the predetermined isolated repeat](ORDER.md).','',
           '| Source | Test | WD P1 forecast | WD P1 | WD worker | WD striped | Silesia P1 | 16T forecast GB/s | 16T readback | Cases ≥12 / 54 |',
           '|---|---|---:|---:|---:|---:|---:|---:|---:|---:|']
    for a in ORDER:
        p=data['probes'][a]
        f=p['services']['wd-256']
        lines.append(f"| {p['head']} | {a} | {100*p['forecast_P1']:.1f}% | {100*f[0]:.1f}% | "
                     f"{100*f[1]:.1f}% | {100*f[2]:.1f}% | {100*p['services']['silesia'][0]:.1f}% | "
                     f"{p['forecast']:.2f} | {p['modeled']:.2f} | {p['at12']} |")
    lines.extend(['','## Four-worker History driver','',
        'Counts in millions. P1 includes all columns in the first-pass breakdown. '
        '“Added setup” is the out-of-line join plus length expansion when present. '
        'The ordinary table build and any inlined classification are in the remaining P1 cost. '
        'D1 and second are first-pass simulated data misses. Reads and writes are references, '
        'not bytes. The per-file total also includes the reverse scan, allocator, CRC, copies '
        'and unclassified functions. [All partitions, clocks and counts](data/work.json).',''])
    for c in INPUTS:
        lines.extend([f'### {c}','','| Version | P1 | Body | Added setup | P1 reads | P1 writes | P1 conditional misses | P1 D1 | P1 second | Replay | Total |',
                      '|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|'])
        for key,d in data['here'].items():
            if not key.endswith('-'+c):
                continue
            a=key.removesuffix('-'+c)
            p=d['first']
            vals=(p[0],d['body'][0],d['join'][0]+d.get('length_part_of_other_Ir',0),
                  p[1],p[2],p[4],p[5],p[6],d['replay'][0],d['total'][0])
            lines.append('| '+a+' | '+' | '.join(f'{v/1e6:.2f}' for v in vals)+' |')
        lines.append('')
    if 'ablation' in data:
        lines.extend(['## Mechanism controls','',
                     'The early “single” row above disables joins on packed. The later “joinoff” '
                     'retains cursor’s threshold and its two emission paths while disabling joins. '
                     '“sparse” uses its plain singleton loop on all trees. These extra probes did '
                     'not participate in candidate selection. Times in ms of isolated discovery.','',
                     '| Input | Layout | Cursor | Joins disabled | Singleton loop only |',
                     '|---|---|---:|---:|---:|'])
        for c in INPUTS:
            for l,rows in data['ablation'].items():
                lines.append('| '+c+' | '+l+' | '+' | '.join(f'{rows[c+"/"+a][1]:.2f}' for a in ('cursor','joinoff','sparse'))+' |')
        new=data['here']['cursor-wd-256']
        old=data['previous']['combo']
        base=data['here']['base-wd-256']
        no=data['here']['joinoff-wd-256']
        plain=data['here']['sparse-wd-256']
        def delta(a,b,k='first'):
            return (a[k][0]-b[k][0])/1e6
        lines.extend(['','### What removed the penalty','',
            f'Wikidata cursor removes {delta(old,new):.3f}M named discovery instructions relative to the '
            f'previous combination. The body accounts for {delta(old,new,"body"):.3f}M of the saving, '
            f'the join itself for {delta(old,new,"join"):.3f}M. Other P1 work increases slightly. '
            f'P1 is now {delta(base,new):.3f}M below the release. **The join still costs '
            f'{new["join"][0]/1e6:.3f}M.** The representation pays for it in the loop. '
            'Only these named categories are comparable across the two sets of profiles. '
            'See the [separate clocks](CURSOR.md) for the original setup cost.','',
            f'Removing the join while keeping the dense emitter adds {delta(no,new):.3f}M '
            'discovery instructions. This comparison alone overstates the benefit of pairs. '
            f'Against the simpler singleton loop the gain is only {delta(plain,new):.3f}M, '
            f'and the entire cursor process executes {delta(new,plain,"total"):.3f}M more. '
            f'The anonymous function bucket alone increases by {delta(new,plain,"unknown"):.3f}M. '
            'There are also 43.86 MB of dense literal initialization at the four-worker cut. '
            'The counters cannot assign specific anonymous instructions to that initialization. '
            'See [traffic](TRAFFIC.md).','',
            'Cursor gives shorter isolated Wikidata discovery than either control in both layouts. '
            'Silesia changes direction with layout. This is evidence of a limited benefit from pairing '
            'and a substantial benefit from making singleton discovery cheaper too. On Silesia, '
            'the straight singleton loop even has slightly lower P1 work than cursor. '
            'The post-selection comparisons cannot establish a gain in the public contracts.'])
    return '\n'.join(lines).rstrip()+'\n'


if __name__=='__main__':
    assert __debug__
    work=calculate(extra=sys.argv[1:] == ['all'])
    (DATA/'work.json').write_text(json.dumps(work,indent=2)+'\n')
    (DATA.parent/'WORK.md').write_text(render(work))
