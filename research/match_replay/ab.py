"""ab.py WORK OUT.jsonl SEED PAIRS: times 0.1.8, a second copy of it and R1, in random order.

The first screen is 4 workers; with a fifth argument, the wider one."""
import json, os, random, shutil, subprocess, sys
work, out, seed, pairs = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
for l in "djg":
    shutil.copyfile(f"{work}/bins/base-{l}", f"{work}/bins/dup-{l}"); os.chmod(f"{work}/bins/dup-{l}", 0o755)
both = ("stream", "fresh")
cells = [(f, c, 4, l) for f in ("wd-256", "silesia") for c in both for l in "djg"]
if len(sys.argv) > 5:
    cells = [(f, c, t, l) for f in ("wd-256", "silesia") for c in both for t in (1, 2, 10, 20) for l in "dg"]
    cells += [(f, c, 4, l) for f in ("wd-256-64k", "runs40") for c in both for l in "dg"]
rng = random.Random(seed)
with open(out, "x") as o:
    for r in range(pairs + 1):
        for f, c, t, l in rng.sample(cells, len(cells)):
            for a in rng.sample(("base", "dup", "r1"), 3):
                with open("/dev/null", "wb") as null:
                    p = subprocess.Popen([f"{work}/bins/{a}-{l}", f"{work}/corpus/{f}.gz", str(t), c, "time"], stdout=null, stderr=subprocess.PIPE)
                    text = p.stderr.read(); _, st, ru = os.wait4(p.pid, 0)
                assert st == 0
                v = list(map(int, text.split()))
                if r:
                    o.write(json.dumps(dict(round=r, file=f, contract=c, workers=t, build=l, arm=a, wall_ns=v[1], cpu_ns=v[3], rss_kib=ru.ru_maxrss)) + "\n")
