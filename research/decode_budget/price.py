"""Sensitivity model of the existing bounded stream, for ranking kernels only."""

import csv
import json
import statistics as st
import sys
from heapq import heappop, heappush
from pathlib import Path


def services(path):
    """Read median service time in milliseconds for each chunk."""
    by_chunk = {}
    for row in csv.DictReader(path.open()):
        by_chunk.setdefault(int(row["chunk"]), []).append(row)
    return [
        [
            st.median(int(x[key + "_ns"]) for x in rows) / 1e6
            for key in ("p1", "pass", "replay", "head", "combine")
        ]
        for rows in by_chunk.values()
    ]


def run(work, threads, speeds, caller=True):
    """Greedy list schedule on unchanged queues. Vary who wins a tie for head replay.

    Mutex covers the entire ordered commit. Only a worker can begin a drain.
    Sequence numbers are zero-based. No speculative recovery in these inputs.
    """
    tokens = threads + min(threads * 2 // 5, 4)
    outputs = min((threads + 1) // 2, 6)
    n = len(work)
    t = start = commit = issued = written = locked = 0
    free = threads
    active = used = stolen = 0
    p1done, ready = set(), set()
    q = []
    writing = False
    while written < n:
        if t >= locked and free and commit in p1done:
            # A commit batch holds the same worker and lock through all ready chunks.
            locked = t
            free -= 1
            while commit in p1done:
                locked += work[commit][1] * speeds[1]
                commit += 1
            heappush(q, (locked, "commit", commit))
        if t >= locked:
            if not writing and written in ready:
                writing = True
                heappush(q, (t + work[written][4] + 0.001, "write", written))
            if caller and not writing and written == issued and issued < commit:
                writing = True
                heappush(q, (t + work[issued][3] * speeds[2] + work[issued][4], "head", issued))
                issued += 1
                stolen += 1
            while free and issued < commit and used < outputs and issued <= written + outputs:
                heappush(q, (t + work[issued][2] * speeds[2], "replay", issued))
                used += 1
                issued += 1
                free -= 1
            while free and active < tokens and start < n:
                heappush(q, (t + work[start][0] * speeds[0], "p1", start))
                free -= 1
                active += 1
                start += 1
        assert q
        t = max(q[0][0], locked)
        while q and q[0][0] <= t:
            _, kind, k = heappop(q)
            if kind in ("p1", "commit", "replay"):
                free += 1
            if kind == "p1":
                p1done.add(k)
            elif kind == "replay":
                active -= 1
                ready.add(k)
            elif kind in ("head", "write"):
                assert k == written
                written += 1
                writing = False
                if kind == "write":
                    used -= 1
                else:
                    active -= 1
        assert 0 <= free <= threads and 0 <= active <= tokens and 0 <= used <= outputs
    return t, stolen


def estimate(work, phys, variants):
    """Compare interventions across the predeclared occupancy and contention scenarios."""
    out = {}
    sums = [sum(x) for x in zip(*work)]
    for th in (10, 20):
        qual = phys[1][str(th)]
        release = phys[2][str(th)]
        # Weight useful work by the service mix; leave residual time unaccelerated.
        # Vary the CPUs charged to useful pipeline work, P2 contention, and head assistance.
        cases = []
        for fraction in (0.83, 0.91, 0.96):
            for pressure in (0.9, 1.0, 1.2):
                for assist in (False, True):
                    scale = (
                        qual["cpu_ms"]
                        * fraction
                        / (sums[0] + sums[1] + pressure * sums[2] + sums[4])
                    )
                    adjusted = [
                        [x * scale * (pressure if k in (2, 3) else 1) for k, x in enumerate(line)]
                        for line in work
                    ]
                    base, head = run(adjusted, th, [1, 1, 1], assist)
                    residual = release["ms"] - base
                    if residual < 0:
                        continue
                    cases.append(
                        dict(
                            residual=residual,
                            heads=head,
                            **{
                                name: base - run(adjusted, th, s, assist)[0]
                                for name, s in variants.items()
                            },
                        )
                    )
        out[th] = {
            k: [round(f(x[k] for x in cases), 4) for f in (min, st.median, max)] for k in cases[0]
        }
        out[th]["cases"] = len(cases)
    return out


if __name__ == "__main__":
    where = Path(sys.argv[1])
    service = services(where / "wd-256-base.csv")
    phys = json.loads((where / "physical.json").read_text())
    variants = dict(
        pass1_10=[0.90, 1, 1],
        handoff_50=[1, 0.5, 1],
        replay_20=[1, 1, 0.80],
        copy_pair=[0.92, 1, 0.85],
        combined=[0.92, 0.5, 0.85],
        pass1_15=[0.85, 1, 1],
        crc_100=[1, 1, 0.935],
    )
    print(json.dumps(estimate(service, phys, variants), indent=2))
