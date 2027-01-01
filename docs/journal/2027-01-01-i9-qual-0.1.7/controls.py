"""Why 0.1.7's first i9 run was invalid, and how many pairs keep its A/A controls from ending a run on noise.

Run in the unpacked bundle i9-qual-0-1-7/20270101T143024Z, with this checkout's path as the argument. It reads
the two copies of 0.1.6 (`base` and `dup`) alone: no figure of the candidate's is used or printed.
"""

import json, collections, random, statistics as S, sys

sys.path.insert(0, sys.argv[1] + "/bench/qual_0_1_5")
import protocol
from protocol import interval
import math

z = 1.959964
for n in (24, 48, 64, 96, 128):
    d = n - 1
    protocol.T975.setdefault(
        n, z + (z**3 + z) / (4 * d) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * d * d)
    )
rows = [json.loads(l) for l in open("samples.jsonl")]
step = collections.Counter()
g = collections.defaultdict(list)
for i, (f, c, b, r, a, t, ns, cpu, rss) in enumerate(rows):
    step[f, c, b] += ns / 1e9
    if r and a != "cand":
        g[f, c, b, t, a].append(ns)
print("decode seconds by step", {k: round(v, 1) for k, v in step.items()})
for k in [k for k in g if k[4] == "dup"]:
    v = [g[(*k[:4], a)] for a in ("base", "dup")]
    print(
        k[:4], "slow share", [round(sum(x > 1.06 * S.median(w) for x in w) / len(w), 2) for w in v]
    )
R = random.Random(1)


def sim(pools, pairs, n=4000):
    bad = 0
    for _ in range(n):
        q = []
        for _ in range(pairs):
            for _ in range(2):
                q.append(R.choice(pools) / R.choice(pools))
        r = interval(q, 2)
        bad += not (r[1] >= 0.95 and r[2] <= 1.05)
    return bad / n


for k in [k for k in g if k[4] == "dup" and k[3] == 10]:
    pool = g[k] + g[(*k[:4], "base")]
    print(k[:4], {p: round(sim(pool, p), 3) for p in (32, 64, 96, 128)})
