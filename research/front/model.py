"""Recompute the inherited bounded schedule on measured or proposed service ratios."""
import json
from pathlib import Path
import sys
import os
from statistics import median
from inspect_work import OLD, DATA, service

sys.path[:0] = [os.environ['P'], str(OLD.parent)]
import price
import critical


def estimate(p, worker, head):
    work = price.services(Path(os.environ['P']) / 'evidence/wd-256-ship-m1.csv')
    sums = list(map(sum, zip(*work)))
    anchors = json.loads((OLD / 'updated.json').read_text())
    assert len(work) == 153
    out = {'first': p, 'worker': worker, 'striped': head}
    for n in (10, 16, 20):
        anchor = anchors[str(n)]
        wall = anchor['wall_ms']
        rows = []
        for active in anchor['active']:
            for useful in (0.83, 0.91, 0.96):
                for pressure in (0.9, 1, 1.2):
                    s = wall * active * useful / (sums[0] + sums[1] + pressure * sums[2] + sums[4])
                    costs = [[v * s * (pressure if i in (2, 3) else 1)
                              for i, v in enumerate(row)] for row in work]
                    for assist in (False, True):
                        before = critical.charge(price, costs, n, [1, 1, 1], assist)
                        if before > wall:
                            continue
                        def run(f, w, h, annotated=False):
                            jobs = [[a*f, b, c*w, d*h, e] for a, b, c, d, e in costs]
                            if annotated:
                                return critical.charge(price, jobs, n, [1, 1, 1], assist)
                            return price.run(jobs, n, [1, 1, 1], assist)[0]
                        after = run(p, worker, head, True)
                        gain = before - after
                        rows.append(dict(saved=gain, rate=268.385295/(wall-gain),
                                         residual=wall-before, path_before=float(before),
                                         path_after=float(after), p1_before=before.costs[0],
                                         p1_after=after.costs[0], p1_only=before-run(p, 1, 1),
                                         replay_only=before-run(1, worker, head),
                                         half=before-run((1+p)/2, (1+worker)/2, (1+head)/2)))
        assert len(rows) == anchor['cases']
        out[n] = dict(wall=wall, cases=len(rows), need=wall-268.385295/12,
                      at12=sum(r['rate'] >= 12 for r in rows),
                      ranges={k: [round(f(r[k] for r in rows), 5) for f in (min, median, max)]
                              for k in rows[0]})
    return out


if __name__ == '__main__':
    assert __debug__
    if sys.argv[1].endswith('.log'):
        rows = service(DATA / sys.argv[1])
        b = rows['wd-256/base']
        a = rows['wd-256/' + sys.argv[2]]
        result = estimate(*(a[i] / b[i] for i in (1, 3, 4)))
        result['services'] = rows
    else:
        result = estimate(*map(float, sys.argv[1:]))
    print(json.dumps(result, indent=2))
