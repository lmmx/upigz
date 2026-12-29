"""Compare mechanisms in a VM. No output is a calibration or a decoder price."""

import argparse
import fcntl
from hashlib import sha256
from itertools import product
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
CASES = list(product(("base", "huge"), (20, 23), (1, 2, 4)))
BLOCKS = 24
SEED = 5721
FLAGS = ["-O2", "-std=gnu11", "-pthread", "-Wall", "-Wextra", "-Werror"]


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def encode(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def identity():
    return {f: digest(HERE / f) for f in ["chase.c", "study.py", "PROTOCOL.md"]}


def schedule():
    cells = [(*key, arm) for key in CASES for arm in "ABO"]
    for b in range(BLOCKS):
        def rank(cell):
            return sha256(encode([5722, b // 2, cell]).encode()).digest()
        for cell in sorted(cells, key=rank, reverse=bool(b % 2)):
            yield (b, *cell)


def arguments(cell, cpus):
    _, mode, power, n, arm = cell
    return list(map(str, [mode, 128, 1 << power, SEED, int(arm == "O"), *cpus[:n]]))


def validate(cell, row):
    _, mode, power, n, arm = cell
    require(type(row) is list and len(row) == 12 and
            all(type(v) is int and 0 <= v < 2**64 for v in row), "counter")
    w, m, c, u, _, major, _, _, steps, thp, spans, effort = row
    require(steps == n << power and thp == (2048 * n if mode == "huge" else 0),
            "work or backing")
    if arm == "O":
        require(0 < spans <= n * w and 0 < effort <= 1.1 * spans + n * 50000,
                "observer spans")
    else:
        require(spans == effort == 0, "unexpected observer")
    require(not major and min(w, m, c, u) > 0 and abs(w - m) <= 3000 + .01 * w,
            "clock or fault")


def dispersion(v):
    mid = median(v)
    mad = median(abs(x - mid) for x in v)
    chrono = abs(median(v[:12]) - median(v[12:]))
    alt = abs(median(v[::4] + v[1::4]) - median(v[2::4] + v[3::4]))
    return mid, mad / mid, chrono / mid, alt / mid


def describe(rows, n):
    checks = []
    result = {}
    for arm, samples in rows.items():
        misses = sum(r[2] > 1.1 * n * r[0] + 50000 or
                     abs(r[2] - r[3]) > .1 * r[2] + 20000 for r in samples)
        result[arm + "_misses"] = misses
        if misses > 2:
            checks.append(arm + "_accounting")
    worst = 0
    for clock, index in [("wall", 0), ("cpu", 2)]:
        for arm, samples in rows.items():
            mid, mad, chrono, alt = dispersion([r[index] for r in samples])
            tag = arm + "_" + clock
            result[tag] = [round(x, 6) for x in (mad, chrono, alt)]
            if mid < 1000 or mad > .15 or max(chrono, alt) > .20:
                checks.append(tag)
        for arm in "BO":
            tag = arm + "_over_A_" + clock
            ratios = [b[index] / a[index] for a, b in zip(rows["A"], rows[arm], strict=True)]
            delta = sorted(abs(x - 1) for x in ratios)
            result[tag] = [round(x, 6) for x in (median(ratios), median(delta), delta[21])]
            if not .85 <= median(ratios) <= 1.15:
                checks.append(tag)
            if arm == "B":
                worst = max(worst, delta[21])
    for name, index in [("coverage_wall", 10), ("coverage_cpu", 11)]:
        ratio = median(r[2] / r[index] for r in rows["O"])
        if not .85 <= ratio <= 1.5:
            checks.append(name)
        result[name] = round(ratio, 6)
    result["occupancy"] = round(median(r[10] / (r[0] * n) for r in rows["O"]), 6)
    result["failures"] = checks
    return result, worst


def score(raw):
    rows = {key: {arm: [] for arm in "ABO"} for key in CASES}
    for cell, line in zip(schedule(), raw.splitlines(keepends=True), strict=True):
        prefix, values = json.loads(line)
        require(encode([cell, values]) + "\n" == line and prefix == list(cell), "order or encoding")
        validate(cell, values)
        rows[cell[1:-1]][cell[-1]].append(values)
    results = {}
    ranks = []
    for mode, power in product(("base", "huge"), (20, 23)):
        label = f"{mode}-{power}"
        cases, worst = {}, 0
        for n in (1, 2, 4):
            cases[str(n)], delta = describe(rows[mode, power, n], n)
            worst = max(worst, delta)
        passed = all(not c["failures"] for c in cases.values())
        results[label] = dict(widths=cases, worst_p90=round(worst, 6), passed=passed)
        ranks.append((not passed, worst, power, label))
    fail, _, _, label = min(ranks)
    return dict(cases=results, choice=None if fail else label,
                best_diagnostic=min(ranks, key=lambda x: x[1:])[-1])


def throttles():
    return int(dict(line.split() for line in Path("/sys/fs/cgroup/cpu.stat")
                    .read_text().splitlines())["nr_throttled"])


def build(exe):
    subprocess.run(["gcc", *FLAGS, "chase.c", "-o", exe], check=True, cwd=HERE)


def collect(out):
    info = Path("/proc/cpuinfo").read_text()
    cpus = sorted(os.sched_getaffinity(0))[:4]
    require(len(cpus) == 4 and "hypervisor" in info and "i9-10900K" not in info,
            "analysis VM only")
    out.mkdir()
    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfarbench", "a") as lock:
        exe = Path(tmp) / "chase"
        fcntl.flock(lock, fcntl.LOCK_EX)
        build(exe)
        meta = dict(sources=identity(), flags=FLAGS, binary=digest(exe),
                    compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
                    model=next(line.split(": ")[1] for line in info.splitlines()
                               if line.startswith("model name")),
                    kernel=platform.release(), cpus=cpus,
                    quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                    before=throttles())
        start = time.monotonic_ns()
        with (out / "raw.jsonl").open("x") as stream:
            for cell in schedule():
                output = subprocess.check_output([exe, *arguments(cell, cpus)], timeout=15)
                values = list(map(int, output.split()))
                print(encode([cell, values]), file=stream, flush=True)
        meta.update(after=throttles(), elapsed_ns=time.monotonic_ns() - start,
                    raw=digest(out / "raw.jsonl"))
        (out / "manifest.json").write_text(encode(meta) + "\n")
    (out / "review.json").write_text(encode(score((out / "raw.jsonl").read_text())) + "\n")


def check(out):
    meta = json.loads((out / "manifest.json").read_text())
    require(meta["sources"] == identity() and meta["flags"] == FLAGS and
            meta["raw"] == digest(out / "raw.jsonl"), "source or raw hash")
    report = score((out / "raw.jsonl").read_text())
    require((encode(report) + "\n").encode() == (out / "review.json").read_bytes(), "review")
    return report


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("action", choices=["collect-vm", "check"])
    cli.add_argument("out", type=Path)
    args = cli.parse_args()
    if args.action == "collect-vm":
        collect(args.out)
    review = check(args.out)
    for label, result in review["cases"].items():
        print(label, result["passed"], result["worst_p90"],
              {n: x["failures"] for n, x in result["widths"].items()})
    print("VM choice", review["choice"])
