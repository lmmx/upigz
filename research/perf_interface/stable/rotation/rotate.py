"""Counterbalanced VM handoff study. Retain every window and failure."""

from collections import defaultdict
import fcntl
import hashlib
from itertools import permutations, product
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import panel
from interface import old, canon, require, handoff, compare, CLOCKS

CASES = list(product(("signal", "broadcast"), ("grouped", "rotated"), ("shared", "dedicated")))
ARMS = "ABO"
FIELDS = ("wall", "mono", "cpu", "usage", "minor", "major")


def order(b):
    def rank(item):
        return hashlib.sha256(canon([7001, b // 2, item]).encode()).digest()

    cells = []
    for case in sorted(CASES, key=rank):
        if case[1] == "grouped":
            arms = "".join(a * 6 for a in sorted(ARMS, key=lambda a: rank([case, a])))
        else:
            arms = "".join(
                "".join(v) for v in sorted(permutations(ARMS), key=lambda p: rank([case, p]))
            )
        cells.append((case, arms[::-1] if b % 2 else arms))
    return cells[::-1] if b % 2 else cells


def identity():
    return {
        s: old.sha(HERE / s)
        for s in (
            "pool.c",
            "rotate.py",
            "PLAN.md",
            "PLACEMENT.md",
            "../signal/probe.c",
            "../signal/check.py",
            "../interface.py",
            "../panel.py",
            "../../independent_i9/recipe.py",
        )
    }


def collect(path):
    machine = panel.machine()
    panel.check_machine(machine)
    require(machine["cpus"] == list(range(5)), "five CPUs")
    files = identity()
    require(not old.git("status", "--porcelain", "--", *[str(HERE / s) for s in files]), "dirty")
    with open("/tmp/cfarbench", "a") as lock, tempfile.TemporaryDirectory() as d:
        fcntl.flock(lock, fcntl.LOCK_EX)
        path.mkdir()
        exe = Path(d) / "pool"
        subprocess.run(["gcc", *old.FLAGS, HERE / "pool.c", "-o", exe], check=True)
        panel.write(
            path / "manifest.json",
            dict(
                vm=machine,
                files=files,
                binary=old.sha(exe),
                flags=old.FLAGS,
                revision=old.git("rev-parse", "HEAD"),
                compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
            ),
        )
        with (path / "raw.jsonl").open("x") as f:
            for b in range(24):
                require(machine == panel.machine(), "host drift")
                for case, arms in order(b):
                    start = panel.counters()
                    raw = subprocess.check_output(
                        [exe, case[0], arms, case[2]], timeout=20, text=True
                    )
                    end = panel.counters()
                    rows = [list(map(int, s.split())) for s in raw.splitlines()]
                    print(canon([b, case, arms, start, rows, end]), file=f, flush=True)
                print("block", b, flush=True)
    panel.write(
        path / "complete.json", {s: old.sha(path / s) for s in ("manifest.json", "raw.jsonl")}
    )
    panel.write(path / "review.json", replay(path))


def parse(mode, arms, raw, elapsed):
    require(len(raw) == 19 and sorted(arms) == sorted(ARMS * 6), "shape")
    require(all(type(x) is int and 0 <= x < 2**64 for line in raw for x in line), "counters")
    outer = raw[-1]
    require(
        len(outer) == 27
        and min(outer[:4] + outer[6:]) > 0
        and outer[5] == 0
        and abs(outer[0] - outer[1]) <= 0.01 * outer[0] + 3000
        and outer[1] <= elapsed,
        "outer",
    )
    envelope = dict(zip(FIELDS, outer[:6], strict=True))
    envelope["tracked"] = sum(outer[6:])
    envelope["issuer"] = outer[6]
    windows = defaultdict(list)
    for a, r in zip(arms, raw[:-1], strict=True):
        windows[a].append(handoff.parse(r, mode, 16384, 20, 1200, 0, int(a == "O")))
    for m in ("wall", "mono", "cpu"):
        require(sum(x[m] for arm in windows.values() for x in arm) <= envelope[m], "containment")
    out = {"outer": envelope}
    for a, obs in windows.items():
        for i, r in enumerate(obs):
            out[a + str(i)] = r
        out[a] = {k: sum(x[k] for x in obs) for k in FIELDS}
    return out


def score(case, lanes):
    failures, flags, d = [], [], {}
    for key, rows in sorted(case.items()):
        require(len(rows) == 24, "incomplete")
        v = d[key] = {}
        v["misses"] = handoff.misses(rows, lanes)
        if v["misses"] > 2:
            failures.append(key + " accounting")
        if key == "outer":
            v["coverage"] = median(x["cpu"] / x["tracked"] for x in rows)
            v["min_residual"] = min(x["cpu"] - x["tracked"] for x in rows)
            v["wall_outside_share"] = median(
                1 - sum(case[a][i]["wall"] for a in ARMS) / x["wall"] for i, x in enumerate(rows)
            )
            if v["min_residual"] < 0 or not 0.85 <= v["coverage"] <= 1.5:
                failures.append("exit coverage")
        for m in CLOCKS:
            vals = [r[m] for r in rows]
            v[m] = handoff.stability(vals)
            if not v[m]["ok"]:
                failures.append(key + " " + m + " stability")
            if key[0] in "BO":
                p = v[m + "_ratio"] = compare([x[m] for x in case["A" + key[1:]]], vals)
                if not 0.85 <= p["ratio"] <= 1.15:
                    failures.append(key + " " + m + " ratio")
                if key[0] == "B":
                    if p["mad_from_one"] > 0.085:
                        failures.append(key + " " + m + " precision")
                    if p["p90"] > 0.15:
                        flags.append(key + " " + m)
    return dict(diagnostics=d, failures=failures, tails=flags)


def replay(path):
    meta = panel.read(path / "manifest.json")
    panel.check_machine(meta["vm"])
    require(meta["vm"]["cpus"] == list(range(5)), "five CPUs")
    require(meta["files"] == identity() and meta["flags"] == old.FLAGS, "identity")
    require(
        panel.read(path / "complete.json")
        == {s: old.sha(path / s) for s in ("manifest.json", "raw.jsonl")},
        "completion",
    )
    data = {k: defaultdict(list) for k in CASES}
    hot = []
    duration = 0
    last = [0] * 3
    with (path / "raw.jsonl").open() as f:
        for b in range(24):
            for case, arms in order(b):
                line = f.readline()
                i, key, letters, start, raw, end = json.loads(line)
                require(line == canon([b, case, arms, start, raw, end]) + "\n", "order")
                require(
                    len(start) == len(end) == 3
                    and all(
                        type(x) is type(y) is int and z <= x <= y
                        for x, y, z in zip(start, end, last, strict=True)
                    ),
                    "time",
                )
                elapsed = end[0] - start[0]
                duration += elapsed
                if end[1:] != start[1:]:
                    hot.append([b, *case])
                last = end
                for name, row in parse(case[0], arms, raw, elapsed).items():
                    data[case][name].append(row)
        require(not f.read(), "extra")
    results = {"/".join(c): score(data[c], 5 if c[2] == "dedicated" else 4) for c in CASES}
    gains, placement, consistent = {}, {}, {}
    for mode in ("signal", "broadcast"):
        for layout in ("shared", "dedicated"):

            def error(group):
                return results[f"{mode}/{group}/{layout}"]["diagnostics"]["B"]["wall_ratio"][
                    "mad_from_one"
                ]

            gains[mode + "/" + layout] = error("rotated") - error("grouped")
        spans = []
        for group in ("rotated", "grouped"):
            v = [
                [r["wall"] for r in data[mode, group, layout]["A"]]
                for layout in ("shared", "dedicated")
            ]
            p = placement[mode + "/" + group] = compare(*v)
            spans.append(p["mirror"])
        consistent[mode] = all(v[0] > 1 for v in spans) or all(v[2] < 1 for v in spans)
    improved = max(gains.values()) < 0
    recommend = (
        improved
        and not hot
        and all(not r["failures"] for k, r in results.items() if "/rotated/" in k)
    )
    return dict(
        cases=results,
        throttled=hot,
        elapsed_ns=duration,
        differences=gains,
        placement=placement,
        consistent=consistent,
        improved=improved,
        recommend=recommend,
        paired={},
        calibration={},
    )


if __name__ == "__main__":
    require(sys.argv[1:] in (["vm"], ["check"]), "vm or check")
    path = HERE / "placement"
    if sys.argv[1] == "vm":
        collect(path)
    result = replay(path)
    require(canon(result) == canon(panel.read(path / "review.json")), "review")
    for name, c in result["cases"].items():
        print(name, len(c["failures"]), c["diagnostics"]["B"]["wall_ratio"])
    print({k: v for k, v in result.items() if k != "cases"})
