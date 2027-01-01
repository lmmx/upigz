"""Reconcile raw VM counts and service demand. No additive cycle attribution."""
import collections
import gzip
import json
import os
from pathlib import Path
from statistics import median
import sys

DATA = Path(__file__).resolve().parent / 'data'
OLD = Path(os.environ['G']) / 'research/successor/data'


def cost(fn):
    if fn.startswith(('upigz::decode::tokens::', '<upigz::decode::tokens::',
                      '<upigz::decode::tables::lit_entry ')):
        if 'TokenDecoder>::body' in fn:
            return 'body'
        if '::join_' in fn:
            return 'join'
        if 'reserve_stripe' in fn:
            return 'reserve'
        return 'other_first'
    if fn.endswith('::overlap::<u16>'):
        return 'overlap16'
    if fn.startswith('upigz::decode::replay::'):
        return 'replay'
    if fn.startswith('crc32fast::'):
        return 'crc'
    if fn == '???':
        return 'unknown'
    return 'rest'


def count(path):
    groups = collections.defaultdict(collections.Counter)
    with gzip.open(path, 'rt') as f:
        for line in f:
            if line.startswith('events:'):
                events = line.split()[1:]
            elif line.startswith('fn='):
                name = line[3:].strip()
            elif line[0].isdigit():
                groups[cost(name)].update(dict(zip(events, map(int, line.split()[1:]), strict=True)))
            elif line.startswith('summary:'):
                total = collections.Counter(dict(zip(events, map(int, line.split()[1:]), strict=True)))
    assert sum(groups.values(), collections.Counter()) == total
    groups['total'] = total
    groups['first'] = sum((groups[k] for k in ('body', 'join', 'reserve', 'other_first', 'overlap16')),
                          collections.Counter())
    return {k: [v['Ir'], v['Dr'], v['Dw'], v['Bc'], v['Bcm'], v['D1mr'] + v['D1mw'],
                v['DLmr'] + v['DLmw']] for k, v in sorted(groups.items())}


def service(path):
    groups = collections.defaultdict(list)
    for line in path.read_text().splitlines():
        if line.startswith('round '):
            groups[(corpus, arm)].append(json.loads(line.split('stages ')[1]))
        elif line.startswith('exact '):
            assert line.startswith({'wd-256': 'exact 268385295 bytes, 153 chunks',
                                    'silesia': 'exact 211957760 bytes, 260 chunks'}[corpus])
        else:
            arm, corpus = line.split()
    return {f'{c}/{a}': [len(rows), *[round(median(x) / 1e6, 6) for x in zip(*rows, strict=True)]]
            for (c, a), rows in sorted(groups.items())}


def report(names):
    old = {key: count(OLD / 'cache' / (key + '.cg.gz')) for key in ('base', 'pack', 'combo', 'emit')}
    keys = ['body', 'join', 'overlap16', 'reserve', 'other_first', 'first', 'replay', 'total']
    diffs = {}
    for a, b in [('base', 'pack'), ('pack', 'combo'), ('base', 'combo'), ('combo', 'emit')]:
        x = diffs[f'{b} minus {a}'] = {k: old[b][k][0] - old[a][k][0] for k in keys}
        assert sum(x[k] for k in keys[:5]) == x['first']
    assert diffs['combo minus base']['first'] == 42385846
    return dict(columns=['Ir', 'Dr', 'Dw', 'Bc', 'Bcm', 'D1_misses', 'second_misses'],
                previous_deltas=diffs, previous=old,
                here={name: count(DATA / (name + '.cg.gz')) for name in names},
                stage_fields=['rounds', 'first_ms', 'handoff_ms', 'worker_ms', 'striped_ms',
                              'independent_crc_ms', 'combine_ms'],
                reference=service(DATA / 'reference.log'))


if __name__ == '__main__':
    assert __debug__
    print(json.dumps(report(sys.argv[1:]), indent=2))
