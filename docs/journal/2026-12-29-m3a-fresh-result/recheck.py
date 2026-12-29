"""Works out every ratio of the fresh-output guard again from the raw samples, without the frozen scorer.
python3 -I recheck.py ATTEMPT_DIR   (the unpacked bundle's timestamped directory)"""

import collections, json, math, statistics as st, sys
from pathlib import Path

run = Path(sys.argv[1]) / "run"
T975 = {}


def tcrit(df):  # two-sided 95% Student quantile by bisection on the integrated density
    if df not in T975:
        c = math.exp(math.lgamma((df + 1) / 2) - math.lgamma(df / 2)) / math.sqrt(df * math.pi)

        def tail(x, n=4000):
            h = x / n
            f = lambda t: c * (1 + t * t / df) ** (-(df + 1) / 2)
            return 0.5 - h / 3 * (
                f(0) + f(x) + sum((4 if i % 2 else 2) * f(i * h) for i in range(1, n))
            )

        lo, hi = 1.5, 13
        for _ in range(60):
            m = (lo + hi) / 2
            lo, hi = (m, hi) if tail(m) > 0.025 else (lo, m)
        T975[df] = lo
    return T975[df]


times = collections.defaultdict(dict)
for line in (run / "samples.jsonl").open():
    r = json.loads(line)
    api = r["api_ms"][0]
    times[r["panel"]][r["batch"], r["round"], r["arm"]] = (api, api + r["drop_ms"])
report = json.loads((run.parent / "report.json").read_text())
worst, misses = 0, []
for c in report["cells"]:
    m = {"api": 0, "drop_inc": 1}[c["metric"]]
    (panel,) = [p for p in times if f"-{c['corpus']}-{c['threads']}-" in p]
    rows, keys = times[panel], sorted({k[:2] for k in times[panel]})
    for name, a, b in (("aa", "cand", "same"), ("ab", "cand", "ctrl")):
        for which, layouts in (("D", "D"), ("J", "J"), ("pooled", "DJ")):
            logs = [
                st.mean(
                    math.log(rows[(*k, f"{a}-{x}")][m] / rows[(*k, f"{b}-{x}")][m]) for x in layouts
                )
                for k in keys
            ]
            cyc = [st.mean(logs[i : i + 6]) for i in range(0, len(logs), 6)]
            mu, half = st.mean(cyc), tcrit(len(cyc) - 1) * st.stdev(cyc) / math.sqrt(len(cyc))
            got = [math.exp(v) for v in (mu, mu - half, mu + half)]
            want = c[name][which]
            worst = max(worst, *(abs(g - w) for g, w in zip(got, want)))
            if name == "aa" and which != "pooled" and not 0.95 <= got[1] <= got[2] <= 1.05:
                misses.append(
                    (c["corpus"], c["threads"], c["metric"], which, [round(g, 3) for g in got])
                )
print(f"{len(report['cells']) * 6} intervals agree with report.json to {worst:.1e}")
print(f"{len(misses)} of {len(report['cells']) * 2} A/A intervals outside [0.95, 1.05]:")
for x in misses:
    print("  ", *x)
