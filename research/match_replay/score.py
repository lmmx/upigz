"""score.py ROWS.jsonl: each arm over the geometric mean of 0.1.8's two copies, with 95% t intervals."""
import json, math, sys
T = {12: 2.201, 24: 2.069}
rows = {}
for s in open(sys.argv[1]):
    d = json.loads(s); rows.setdefault((d["file"], d["contract"], d.get("workers", 4), d["build"]), {}).setdefault(d["round"], {})[d["arm"]] = d
def ci(x):
    n = len(x); m = sum(x) / n; h = T[n] * (sum((v - m) ** 2 for v in x) / (n - 1) / n) ** .5
    return "%.4f [%.4f, %.4f]" % tuple(map(math.exp, (m, m - h, m + h)))
print("| file | contract | workers | build | 0.1.8, ms | R1 / 0.1.8, wall | CPU | peak memory | copy / 0.1.8, wall |\n|---|---|---:|---|---:|---|---|---|---|")
for k in sorted(rows, key=lambda k: (["wd-256", "silesia", "wd-256-64k", "runs40"].index(k[0]), k[1] != "stream", k[2], "djg".index(k[3]))):
    rs = list(rows[k].values()); L = lambda r, a, q: math.log(r[a][q])
    c = lambda q: ci([L(r, "r1", q) - (L(r, "base", q) + L(r, "dup", q)) / 2 for r in rs])
    ms = sorted(r["base"]["wall_ns"] for r in rs)[len(rs) // 2] / 1e6
    print("|", " | ".join((*map(str, k), f"{ms:.1f}", c("wall_ns"), c("cpu_ns"), c("rss_kib"), ci([L(r, "dup", "wall_ns") - L(r, "base", "wall_ns") for r in rs]))), "|")
