"""limits.py WORK: 0.1.8 and R1 under address-space limits, 4 workers, fresh and streaming, builds d and g."""
import collections, hashlib, random, resource, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
work = sys.argv[1]; want = "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"
jobs = [(a, l, c, m, k) for a in ("base", "r1") for l in "dg" for c in ("stream", "fresh") for m in (60, 90, 120, 160, 200, 300, 400, 500, 600, 840, 1500) for k in range(4)]
random.Random(1).shuffle(jobs)
def run(j):
    a, l, c, m, k = j
    p = subprocess.Popen([f"{work}/bins/{a}-{l}", f"{work}/corpus/wd-256.gz", "4", c, "check"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_AS, (m << 20, m << 20)))
    h = hashlib.sha256()
    while b := p.stdout.read(1 << 20): h.update(b)
    e = p.stderr.read().decode(); rc = p.wait()
    if rc == 0: return (a, c, m), "exact" if h.hexdigest() == want else "WRONG"
    return (a, c, m), "refused" if rc == 101 and "emory" in e else f"OTHER rc={rc} {e[-90:]!r}"
with ThreadPoolExecutor(2) as ex: res = list(ex.map(run, jobs))
t = collections.defaultdict(collections.Counter)
for k, r in res: t[k][r] += 1
for c in ("stream", "fresh"):
    for m in sorted({k[2] for k in t}): print(c, m, "0.1.8", dict(t["base", c, m]), "R1", dict(t["r1", c, m]))
