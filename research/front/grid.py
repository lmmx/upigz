"""Local mirrored release screen. Refuse any data missing a check or a planned observation."""
from collections import defaultdict
from pathlib import Path
import hashlib
import json
import math
import os
import random
import statistics
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / 'bench/qual_0_1_5'))
import run

SEED = 110715
ARMS = ('base', 'cand', 'cursor')
WORKERS = (1, 4, 10, 16, 20)
CELLS = [(f, c, n, l) for f in ('wd-256', 'silesia') for c in ('stream', 'fresh', 'cli')
         for n in WORKERS for l in ('D', 'J')]
CRIT = {12: 2.200985160082949, 24: 2.068657610419041}
COLUMNS = 'wall_ns drop_ns cpu_ns rss_kib faults load_kib retained_kib dropped_kib load_ns load_cpu_ns teardown_ns teardown_cpu_ns'.split()


def plan():
    """Randomized blocks interleave cells to spread background drift."""
    rng = random.Random(SEED)
    for i in range(24):
        cells = CELLS.copy()
        rng.shuffle(cells)
        for cell in cells:
            f, c, n, _ = cell
            primary = f == 'wd-256' and c == 'stream' and n in (10, 16, 20)
            if i >= 12 and not primary:
                continue
            order = list(ARMS)
            if primary or n == 1 or (n == 4 and c == 'stream'):
                order.append('dup')
            rng.shuffle(order)
            yield cell, i, order + order[::-1]


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def binaries(work):
    return {f'{l}/{p}': digest(work / l / p) for l in ('D', 'J')
            for p in ('upigz-api-base', 'upigz-api-cand', 'upigz-base', 'upigz-cand', 'launch',
                      'upigz-api-cursor', 'upigz-cursor', 'cursor/launch',
                      'cursor/upigz-cand', 'cursor/upigz-api-cand')}


def route(work, layout, arm):
    if arm == 'cursor':
        return work / layout / 'cursor', 'cand'
    return work / layout, arm


def exact(work, corpus, cell, arm):
    f, c, n, l = cell
    folder, selected = route(work, l, arm)
    cmd = run.command(folder, corpus / (f + '.gz'), c, selected, n, True)
    out = work / 'out'
    err = work / 'err'
    p = subprocess.run([folder / 'launch', out, err, *cmd], text=True, check=True,
                       capture_output=True, timeout=120, env=run.CHILD_ENV)
    assert int(p.stdout.split()[0]) == 0 and not err.read_bytes(), (cell, arm, err.read_text())
    subprocess.run(['cmp', out, corpus / (f + '.raw')], check=True)
    assert out.stat().st_size == run.CORPORA[f]['decoded_bytes']
    return [cell, arm, out.stat().st_size, run.CORPORA[f]['decoded_sha256']]


def collect(s, dest):
    assert sorted(os.sched_getaffinity(0)) == [0, 1, 2, 3]
    work = s / 'grid'
    corpus = s / 'corpus'
    dest.mkdir()
    before = binaries(work)
    source = (work / 'source.txt').read_text().splitlines()
    for f, spec in run.CORPORA.items():
        for ext, key in (('raw', 'decoded'), ('gz', 'gzip')):
            assert digest(corpus / (f + '.' + ext)) == spec[key + '_sha256']
    with (dest / 'checks.jsonl').open('x') as log:
        for cell in CELLS:
            for arm in ARMS:
                print(json.dumps(exact(work, corpus, cell, arm)), file=log, flush=True)
    print('180 full byte checks passed', flush=True)
    assert binaries(work) == before
    with (dest / 'samples.jsonl').open('x') as log:
        def emit(obj):
            print(json.dumps(obj, separators=(',', ':')), file=log, flush=True)
        emit(dict(binaries=before, source=source, seed=SEED, cpus=sorted(os.sched_getaffinity(0)),
                  columns=COLUMNS))
        for cell, i, order in plan():
            f, c, n, l = cell
            row = []
            for a in order:
                folder, selected = route(work, l, a)
                row.append([a, run.sample(folder, corpus / (f+'.gz'), run.CORPORA[f]['decoded_bytes'],
                                          c, selected, n, work / 'err')])
            emit([cell, i, row])
        after = binaries(work)
        assert before == after
        emit(dict(final_hashes=after))


def stats(records, arm):
    def series(row, a, col):
        return [v[col] for k, v in row if k == a]
    def interval(col):
        logs = [statistics.mean(math.log(a / b) for a, b in
                                zip(series(r, arm, col), series(r, 'base', col), strict=True))
                for r in records]
        m = statistics.mean(logs)
        h = CRIT[len(logs)] * statistics.stdev(logs) / math.sqrt(len(logs))
        return [round(math.exp(x), 6) for x in (m, m - h, m + h)]
    data = {k: interval(i) for i, k in enumerate(('wall', 'drop', 'cpu', 'rss'))}
    for a in ('base', arm):
        data[a] = [round(statistics.geometric_mean(x for r in records for x in series(r, a, i))/scale, 4)
                   for i, scale in ((0, 1e6), (2, 1e6), (3, 1024))]
    data['pairs'] = len(records)
    return data


def verify(dest):
    lines = iter(map(json.loads, (dest/'checks.jsonl').read_text().splitlines()))
    for cell in CELLS:
        for arm in ARMS:
            spec = run.CORPORA[cell[0]]
            assert next(lines) == [list(cell), arm, spec['decoded_bytes'], spec['decoded_sha256']]
    assert next(lines, None) is None
    lines = iter(map(json.loads, (dest/'samples.jsonl').read_text().splitlines()))
    meta = next(lines)
    assert meta['seed'] == SEED and meta['cpus'] == [0, 1, 2, 3] and meta['columns'] == COLUMNS
    binaries = meta['binaries']
    assert len(binaries) == 20 and len(set(binaries.values())) == 13
    for layout in ('D', 'J'):
        assert binaries[layout+'/launch'] == binaries[layout+'/cursor/launch']
        for label in ('upigz-', 'upigz-api-'):
            assert binaries[layout+'/'+label+'cursor'] == binaries[layout+'/cursor/'+label+'cand']
    assert len(meta['source']) == 8
    for start in (0, 4):
        head, *pins = meta['source'][start:start+4]
        assert len(head) == 40 and pins == subprocess.check_output(
            ['git', 'rev-parse', *(head+':'+p for p in ('src','Cargo.lock','Cargo.toml'))], text=True
        ).splitlines()
    records = defaultdict(list)
    observations = 0
    for cell, i, order in plan():
        key, j, row = next(lines)
        assert tuple(key) == cell and j == i and [a for a, _ in row] == order
        for _, v in row:
            assert len(v) == len(COLUMNS) and all(type(x) is int and x >= 0 for x in v)
            assert min(v[:4]) > 0 and v[1] >= v[0]
            observations += 1
        records[cell].append(row)
    assert next(lines) == dict(final_hashes=meta['binaries']) and next(lines, None) is None
    result = dict(observations=observations, exact=len(ARMS)*len(CELLS), cells=[])
    for cell in CELLS:
        rows = records[cell]
        item = dict(cell=cell, runway=stats(rows, 'cand'), cursor=stats(rows, 'cursor'))
        if any(a == 'dup' for a, _ in rows[0]):
            item['control'] = stats(rows, 'dup')
        result['cells'].append(item)
    return result


if __name__ == '__main__':
    assert __debug__
    path = Path(sys.argv[1])
    if sys.argv[2:] == ['collect']:
        collect(Path(os.environ['S']), path)
    else:
        assert len(sys.argv) == 2
        print(json.dumps(verify(path), indent=2))
