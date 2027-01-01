import subprocess, math, random, statistics as st, sys

E = {"base": "/tmp/w/b_v015/target/release/b", "fix": "/tmp/w/b_fix/target/release/b"}
f = "/root/.cache/upigz/qual-0.1.5/wd-256.gz"


def run(a, m, t):
    x, n = subprocess.run(
        [E[a], m, str(t), f], capture_output=True, text=True, check=True
    ).stdout.split()
    assert int(n) == 268385295
    return int(x)


random.seed(1)
for m in ("stream", "fresh"):
    for t in (4, 20):
        r = []
        b = []
        for i in range(24):
            o = ["base", "fix", "fix", "base"] if i % 2 else ["fix", "base", "base", "fix"]
            d = {"base": [], "fix": []}
            for a in o:
                d[a].append(run(a, m, t))
            r.append(sum(map(math.log, d["fix"])) / 2 - sum(map(math.log, d["base"])) / 2)
            b += d["base"]
        bs = sorted(st.mean(random.choices(r, k=24)) for _ in range(4000))
        print(
            m,
            t,
            "ratio %.4f [%.4f, %.4f]" % tuple(math.exp(x) for x in (st.mean(r), bs[100], bs[3899])),
            "base ms %.1f" % (st.median(b) / 1e6),
            flush=True,
        )
