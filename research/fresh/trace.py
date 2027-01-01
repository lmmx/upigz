"""One process per call, one member only. See probe.py for event fields."""

import ast
import gzip
import json
import os
import subprocess as sp
from pathlib import Path

lab = Path(os.environ["LAB"])
root = lab.parent / "corpus"
os.sched_setaffinity(0, range(4))
with gzip.open(os.environ["OUT"], "wt") as f:
    for name in ("wd-256", "silesia"):
        for n in (4, 10, 16, 20):
            for i, touch in enumerate([0, 1] * 1 + [0, 1, 1, 0] * 2):
                check = i < 2
                cmd = [
                    lab / (os.getenv("BIN", "probe") + "-D-api"),
                    root / (name + ".gz"),
                    str(n),
                    "fresh",
                    "check" if check else "time",
                ]
                with open(lab / "tmp.raw" if check else "/dev/null", "wb") as dst:
                    rows = sp.run(
                        cmd,
                        env=dict(os.environ, **({"TOUCH": "1"} if touch else {})),
                        stdout=dst,
                        stderr=sp.PIPE,
                        text=True,
                        check=True,
                    ).stderr.splitlines()
                if check:
                    sp.run(["cmp", lab / "tmp.raw", root / (name + ".raw")], check=True)
                ev = [ast.literal_eval(r[3:]) for r in rows if r.startswith("EV ")]
                assert sum(x[0] == "first" for x in ev) == sum(x[0] == "replay" for x in ev) > 1
                metrics = None if check else list(map(int, rows[-1].split()))
                print(json.dumps([name, n, touch, metrics, ev]), file=f, flush=True)
