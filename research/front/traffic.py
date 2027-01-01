"""Distinguish requested copy widths, executed references and simulated line fills."""
from pathlib import Path
import json
from scope import DATA


def load(key):
    return json.loads((DATA/(key+'.json')).read_text())


def render():
    probes=load('profiles')['profiles']
    counts=load('witness')
    docs=['# Work and traffic on the exact screen builds', '',
          'Read the [development decomposition](WORK.md) separately. The 24 parallel rows here are '
          'complete calls of the frozen API executables, including output and setup. Every profile '
          'used the recorded executable hash and passed a byte comparison. '
          '[Raw counters](data/profiles/) · [all machine partitions](data/profiles.json) · '
          '[single-worker checks](SINGLES.md) · [service and path](PATH.md).','',
          '## Simulated events','',
          'Ir, read references, write references and mispredicted conditional branches are in millions. '
          'Fills are decimal MB, charging 64 bytes per data miss, including misses on stores, '
          'at each level separately. D1 is 32 KiB 8-way. L2 here denotes the simulated 256 KiB 4-way '
          'last cache. Cachegrind serializes all threads into shared caches. No writebacks, hardware PMU '
          'or DRAM measurements. Each cell has one instrumented pass and can vary with interleaving. '
          'P1 includes setup, body and the named u16 overlap function. '
          'Unknown routines, in particular unnamed library calls, remain in the process total only. '
          'The API driver writes the check stream to a file. Output has a different cost from the timed null sink.','']
    labels={'base':'0.1.5','cursor':'cursor','cand':'runway'}
    for f,title in [('wd-256','Wikidata'),('silesia','Silesia')]:
        docs.extend(['### '+title,'',
            '| T | Layout | Arm | P1 Ir | P1 R | P1 W | P1 branch misses | P1 D1 | P1 L2 | Replay Ir | All Ir | All D1 | All L2 |',
            '|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|'])
        for n in (4,16):
            for layout in ('D','J'):
                for arm,label in labels.items():
                    rec=probes[f'{f}-{layout}-stream-{n}-{arm}']['counts']
                    p=rec['first']
                    tot=rec['total']
                    vs=[*p[:3],p[4],p[5]*64,p[6]*64,rec['replay'][0],tot[0],tot[5]*64,tot[6]*64]
                    docs.append(f'| {n} | {layout} | {label} | '+' | '.join(f'{z/1e6:.2f}' for z in vs)+' |')
        docs.append('')
    docs.extend(['## Logical traffic in scratch copies','',
          'The [independent storage check](witness.py) counts the requested lengths of surplus accesses. '
          'Each match entry charges both read and write for the rounded excess, using two bytes per '
          'symbol in discovery and one per output byte in replay. Replay also charges excess literal copies. '
          'Only one replay route runs per job. Dense literal stores in discovery add one unused byte '
          'and one unused u16 for each singleton. Initialization counts the length exposed by resize, '
          'including slots later overwritten. These are separate sources of work. They need not give rise '
          'to distinct machine accesses or line transfers. Values below are decimal MB. '
          'The two candidates have equal counts. [All fields and capacities](data/witness.json).','',
          '| Input | Cut KiB | Source | P1 excess matches | P1 spare stores | P1 initialization | Worker excess matches | Worker excess literals | Striped excess matches | Striped excess literals |',
          '|---|---:|---|---:|---:|---:|---:|---:|---:|---:|'])
    for f in ('wd-256','silesia'):
        for cut in (256,1024):
            assert counts[f'{f}/{cut}/cursor']==counts[f'{f}/{cut}/cand']
            for a,name in [('base','0.1.5'),('cursor','both')]:
                r=counts[f'{f}/{cut}/{a}']
                vs=[r['extra_match_symbol'],3*r['single'],r['init_bytes'],
                    r['extra_match_worker'],r['extra_lit_worker'],r['extra_match_head'],r['extra_lit_head']]
                docs.append(f'| {f} | {cut} | {name} | '+' | '.join(f'{z/1e6:.2f}' for z in vs)+' |')
    docs.extend(['','Wikidata at 256 KiB uses 7,136,206 paired emissions and 6,290,211 dense singletons. '
                 'Silesia uses 160,517 and 562,445. Both changes trade shorter instruction sequences for '
                 'additional accesses to dead bytes. Overwriting those bytes with poison preserves the '
                 'complete live tape and symbolic history on both inputs. This explains how reduced '
                 'instruction demand can coexist with more logical traffic. It does not measure the '
                 'resulting cost on a different CPU.'])
    return '\n'.join(docs)+'\n'


if __name__=='__main__':
    assert __debug__
    (DATA.parent/'TRAFFIC.md').write_text(render())
