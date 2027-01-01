"""Descriptive single-worker guard analysis. Keep every observation and the duplicate."""
from collections import defaultdict
import json
from statistics import median

from scope import DATA

ARMS=('base','dup','cursor','cand')


def diagnose():
    rows=defaultdict(lambda:defaultdict(list))
    log=(DATA/'grid/samples.jsonl').read_text().splitlines()
    for line in log[1:-1]:
        cell,i,group=json.loads(line)
        f,c,n,l=cell
        if n==1:
            for arm,r in group:
                rows[(f,c,l)][arm].append(r)
    summary={}
    assert len(rows)==12
    for f,c,l in sorted(rows):
        desc=summary['/'.join((f,c,l))]={}
        by_arm=rows[(f,c,l)]
        for a in ARMS:
            v=by_arm[a]
            assert len(v)==24
            fields={}
            for j,name in ((0,'wall_ms'),(2,'cpu_ms'),(4,'minor_faults')):
                xs=[r[j]/(1 if j==4 else 1e6) for r in v]
                fields[name]=[round(op(xs),3) for op in (min,median,max)]
            fields['longest_call_cpu_ms']=round(max(v,key=lambda r:r[0])[2]/1e6,3)
            fields['call_above_1_5x_release_median']=sum(
                r[0]>1.5*median(x[0] for x in by_arm['base']) for r in v)
            desc[a]=fields
    return summary


def render(summary,profiles):
    lines=['# Unchanged single-worker path','',
           'Default one-worker calls bypass parallel tokens and replay. The [source check](data/scope.json) '
           'pins the direct file and verifies that no other production path changed. Below are independent '
           'checks on the exact screen executables. A layout effect is possible even with identical source. '
           'These are diagnostics only. [All cells and flags](GRID.md).','',
           '## Execution checks','',
           'Cachegrind sees no changed decoder or replay function on the 36 direct calls. '
           'The work comparison uses direct body and table-builder instruction counts, read and write '
           'references and conditional branches. It leaves cache and predictor results free to vary. '
           'The assembly comparison strips absolute instruction addresses and RIP displacements. '
           'Offsets are bytes modulo 64 in release, cursor, runway order. '
           'The first summary check expected the four-worker discovery partition to be zero at one '
           'worker. It stopped on the unchanged shared lit_entry callback. All 36 profiles include '
           'that callback and no other discovery function. The corrected check admits just this exact '
           'symbol and verifies its counts alongside the direct body and tables. No profile was replaced. '
           '[Normalized disassembly hashes and sizes](data/profiles/direct.json) · [dynamic events](data/profiles.json).','',
           '| Layout | Executable | Method | All normalized hashes agree | Offsets |',
           '|---|---|---|---|---|']
    for l,b,m,equal,offset in profiles['assembly']:
        lines.append(f"| {l} | {'API' if b=='upigz-api-' else 'CLI'} | {m} | {'yes' if equal else 'no'} | {', '.join(map(str,offset))} |")
    assert profiles['assembly_order']==['base','cursor','cand']
    mismatches=[x[:4] for x in profiles['work'] if not x[-1]]
    lines.extend(['',f'{len(mismatches)} of 24 candidate comparisons differ in direct dynamic work.'])
    for row in mismatches:
        lines.append('* '+' '.join(row))
    lines.extend(['','## Guard observations','',
           'All 24 observations per arm in each of the one-worker cells with a wall interval '
           'wholly above one for either candidate. CPU shown alongside the longest wall time is '
           'for that same call. No removal or correction. [All single-worker summaries](data/singles.json).','',
           '| File / contract / layout | Arm | Wall min / median / max ms | CPU at max wall ms | Minor faults min / max |',
           '|---|---|---|---:|---|'])
    triggers=set()
    for row in json.loads((DATA/'grid-summary.json').read_text())['cells']:
        f,c,t,l=row['cell']
        if t==1 and any(row[a]['wall'][1]>1 for a in ('cursor','runway')):
            triggers.add('/'.join((f,c,l)))
    for k in sorted(triggers):
        for a in ARMS:
            s=summary[k][a]
            faults=s['minor_faults']
            name=dict(cand='runway',base='0.1.5',dup='duplicate',cursor='cursor')[a]
            walls=' / '.join(f'{v:.1f}' for v in s['wall_ms'])
            lines.append(f"| {k} | {name} | {walls} | {s['longest_call_cpu_ms']:.1f} | {faults[0]:.0f} / {faults[2]:.0f} |")
    lines.extend(['','## Interpretation','',
        'The long Silesia fresh calls also cost process CPU time. Their minor fault counts differ by '
        'only a few pages. The identical release duplicate reaches 839 ms in D. Both J executables '
        'move the body and table builder by 32 bytes modulo 64, so a placement effect is plausible. '
        'These observations do not identify a cause. In particular they neither isolate alignment '
        'from VM frequency changes nor justify dropping a slow call. All guard flags stand.'])
    return '\n'.join(lines)+'\n'


if __name__=='__main__':
    assert __debug__
    d=diagnose()
    (DATA/'singles.json').write_text(json.dumps(d,indent=2)+'\n')
    if (DATA/'profiles.json').exists():
        (DATA.parent/'SINGLES.md').write_text(render(d,json.loads((DATA/'profiles.json').read_text())))
