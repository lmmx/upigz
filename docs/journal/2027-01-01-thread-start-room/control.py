import subprocess, math, random, statistics as st

E = {
    "base": "/tmp/w/b_v015/target/release/b",
    "base2": "/tmp/w/b_base2",
    "fix": "/tmp/w/b_fix/target/release/b",
    "nop": "/tmp/w/b_nop/target/release/b",
}
import shutil

shutil.copy(E["base"], E["base2"])
f = "/root/.cache/upigz/qual-0.1.5/wd-256.gz"
run = lambda a, m, t: int(
    subprocess.run([E[a], m, str(t), f], capture_output=True, text=True, check=True).stdout.split()[
        0
    ]
)
random.seed(2)
for m in ("fresh", "stream"):
    for t in (4, 20):
        L = {a: [] for a in E}
        for i in range(40):
            o = list(E)
            random.shuffle(o)
            d = {a: 0 for a in E}
            for a in o + o[::-1]:
                d[a] += math.log(run(a, m, t)) / 2
            for a in E:
                L[a].append(d[a] - d["base"])
        for a in ("base2", "nop", "fix"):
            bs = sorted(st.mean(random.choices(L[a], k=40)) for _ in range(3000))
            print(
                m,
                t,
                a,
                "%.4f [%.4f, %.4f]" % tuple(math.exp(x) for x in (st.mean(L[a]), bs[75], bs[2924])),
                flush=True,
            )
