"""Fresh-output sensitivity. Milliseconds, single-member ordinary inputs only."""

import csv
import io
import itertools
import statistics
import subprocess
from collections import defaultdict
from functools import cache
from heapq import heappop, heappush
from pathlib import Path


@cache
def services(name, suffix):
    """Read per-chunk stage medians from the prior study."""
    blob = (
        "36319fbcd16c8531236ad18d2784dff86f743d81:research/decode_budget/evidence/"
        + name
        + "-ship-"
        + suffix
        + ".csv"
    )
    table = subprocess.check_output(["git", "show", blob], text=True)
    rows = defaultdict(list)
    for r in csv.DictReader(io.StringIO(table)):
        rows[int(r["chunk"])].append(r)
    result = []
    for i in range(len(rows)):
        b = rows[i]
        p, h, r, c, z = [
            statistics.median(int(s[k + "_ns"]) for s in b) / 1e6
            for k in ("p1", "pass", "replay", "crc", "combine")
        ]
        # c is an independent checksum diagnostic. Split replay, never add c.
        result.append((p, h, r - min(r, c), min(r, c), z, int(b[0]["out"])))
    return result


def run(work, t, scale=(1, 1, 1, 1, 1, 1)):
    """Nonpreemptive pool. Each worker takes an ordered batch before further dispatch.

    The lock stays occupied through publication. Completion bookkeeping has priority
    over redispatch at ties. One live token until the replay returns.
    """
    q = []
    n = len(work)
    a = b = d = retired = 0
    now = 0
    free = t
    done = set()
    hashes = set()
    cpu = [0.0] * 6

    def cost(i, j):
        x = work[i][j] * scale[j]
        cpu[j] += x
        return x

    while retired < n:
        # Complete returns under the lock. While it is held no new task can start.
        while q and q[0][0] <= now:
            _, kind, k = heappop(q)
            free += 1
            if kind == "p":
                done.add(k)
            else:
                hashes.add(k)
                while retired in hashes:
                    now += cost(retired, 4)
                    retired += 1
        if free and b in done:
            while b in done:
                now += cost(b, 1)
                b += 1
            continue
        # Replays precede new first passes, even when order is temporarily blocked.
        while free and d < b:
            heappush(q, (now + cost(d, 2) + cost(d, 3) + cost(d, 5), "r", d))
            free -= 1
            d += 1
        while free and a < n and a - d + sum(k == "r" for _, k, _ in q) < t + 2:
            heappush(q, (now + cost(a, 0), "p", a))
            free -= 1
            a += 1
        if q:
            now = q[0][0]
        else:
            assert retired == n
    assert a == b == d == retired == n and free == t
    assert sum(cpu) <= now * t + 1e-6
    return now, cpu


def calibrated(name, t, physical):
    """Cross the service and attribution assumptions at one worker count."""
    # Local price at published-source arithmetic means. No forecast from VM wall ratios.
    w, u = physical[name, t, "fresh"]
    _, s = physical[name, t, "stream"]
    for source, pc, delta, weight in itertools.product(
        ["m1", "m2"], [0.83, 0.91, 0.96], [0.6, 1, 1.2], [0.9, 1, 1.2]
    ):
        rows = services(name, source)
        size = sum(r[-1] for r in rows)
        extra = (u - s) * delta
        common = pc * u - extra
        # Keep the total productive CPU fixed; vary the composition.
        weighted = [(p, h, r * weight, c, z) for p, h, r, c, z, _ in rows]
        factor = common / sum(map(sum, weighted))
        work = [
            tuple(x * factor for x in v) + (rows[i][-1] * extra / size,)
            for i, v in enumerate(weighted)
        ]
        span, cpu = run(work, t)
        assert abs(sum(cpu) - pc * u) < 1e-5
        residual = w - span
        if residual < 0:
            continue
        yield work, span, cpu, residual


def scenarios(name, t, physical):
    """Measure the sensitivities of each feasible calibration."""
    out = []
    for work, span, cpu, residual in calibrated(name, t, physical):
        result = {"residual": residual, "model_idle": span - sum(cpu) / t}
        for j, k in enumerate(("p1", "commit", "byte", "crc", "combine", "extra")):
            result[k + "_cpu"] = cpu[j]
            result[k + "_10pc"] = span - run(work, t, [0.9 if i == j else 1 for i in range(6)])[0]
        for pct in (0, 45, 65, 85, 100):
            saved = span - run(work, t, [1] * 5 + [1 - pct / 100])[0]
            result["recover" + str(pct)] = saved - (0.35 if pct else 0)
        out.append(result)
    print(name, t, "retained", len(out), "of 54")
    assert out
    for key in out[0]:
        v = [r[key] for r in out]
        print(key, *(f"{f(v):.4f}" for f in (min, statistics.median, max)))


if __name__ == "__main__":
    physical = {}
    for line in (Path(__file__).parent / "data/i9.txt").read_text().splitlines()[1:]:
        f, n, m, _, w, u, *rest = line.split()
        physical[f, int(n), m] = float(w), float(u)
    for name in ("wd-256", "silesia"):
        for t in (10, 20):
            scenarios(name, t, physical)
