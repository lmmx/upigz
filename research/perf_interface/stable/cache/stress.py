"""Prospective VM challenge using the CP58 probe and scoring primitives."""

import argparse
import fcntl
from hashlib import sha256
from importlib.util import module_from_spec, spec_from_file_location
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
SPEC = spec_from_file_location("chase_study", HERE / "study.py")
study = module_from_spec(SPEC)
SPEC.loader.exec_module(study)
MODES = ("grouped", "separated")
CASES = list(product((23, 25), (1, 2, 4)))
SEED = 5723


def identity():
    return study.identity() | {f: study.digest(HERE / f) for f in ("stress.py", "STRESS.md")}


def block(b):
    def rank(label):
        return sha256(study.encode([5724, b // 2, label]).encode()).digest()
    groups = [[(*case, arm) for arm in sorted("ABO", key=lambda x: rank([case, x]))]
              for case in sorted(CASES, key=rank)]
    result = []
    for mode in sorted(MODES, key=rank):
        for group in (groups if mode == "grouped" else zip(*groups, strict=True)):
            result.extend((b, mode, *cell) for cell in group)
    return result[::-1] if b % 2 else result


def score(raw):
    cells = {(mode, *case): {arm: [] for arm in "ABO"}
             for mode, case in product(MODES, CASES)}
    schedule = (cell for b in range(24) for cell in block(b))
    for key, row in zip(schedule, raw.splitlines(keepends=True), strict=True):
        name, elapsed, values = json.loads(row)
        study.require(study.encode([key, elapsed, values]) + "\n" == row and
                      name == list(key) and type(elapsed) is int and elapsed >= values[0],
                      "encoding, order or elapsed")
        b, mode, power, n, arm = key
        study.validate((b, "huge", power, n, arm), values)
        cells[mode, power, n][arm].append(values)
    report, rank = {}, []
    for mode, power in product(MODES, (23, 25)):
        widths, worst, flags = {}, 0, []
        for n in (1, 2, 4):
            rows = cells[mode, power, n]
            widths[str(n)], delta = study.describe(rows, n)
            worst = max(worst, delta)
            for key, index in [("wall", 0), ("cpu", 2)]:
                errors = sorted(abs(b[index] / a[index] - 1)
                                for a, b in zip(rows["A"], rows["B"], strict=True))
                if median(errors) > .085:
                    flags.append(f"{n}/{key} median")
                if errors[21] > .15:
                    flags.append(f"{n}/{key} p90")
        passed = all(not r["failures"] for r in widths.values())
        label = f"{mode}-{power}"
        rank.append((not passed, worst, power, label))
        report[label] = dict(widths=widths, passed=passed, worst_p90=round(worst, 6),
                             flags=flags)
    failed, _, _, best = min(rank)
    return dict(choice=None if failed else best, cases=report)


def check(out):
    meta = json.loads((out / "manifest.json").read_text())
    study.require(meta["sources"] == identity() and meta["flags"] == study.FLAGS and
                  meta["raw"] == study.digest(out / "raw.jsonl") and len(meta["blocks"]) == 24,
                  "manifest")
    report = score((out / "raw.jsonl").read_text())
    study.require((study.encode(report) + "\n").encode() == (out / "review.json").read_bytes(),
                  "review")
    return report


def collect(out):
    info = Path("/proc/cpuinfo").read_text()
    cpus = sorted(os.sched_getaffinity(0))[:4]
    study.require(len(cpus) == 4 and "hypervisor" in info and "i9-10900K" not in info,
                  "analysis VM only")
    out.mkdir()
    with tempfile.TemporaryDirectory() as tmp, open("/tmp/cfarbench", "a") as lock:
        exe = Path(tmp) / "chase"
        fcntl.flock(lock, fcntl.LOCK_EX)
        study.build(exe)
        meta = dict(sources=identity(), flags=study.FLAGS, binary=study.digest(exe),
                    compiler=subprocess.check_output(["gcc", "--version"], text=True).splitlines()[0],
                    model=next(line.split(": ")[1] for line in info.splitlines()
                               if line.startswith("model name")),
                    kernel=platform.release(), cpus=cpus, blocks=[],
                    quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip())
        with (out / "raw.jsonl").open("x") as stream:
            for b in range(24):
                fcntl.flock(lock, fcntl.LOCK_EX)
                start, before = time.monotonic_ns(), study.throttles()
                for key in block(b):
                    _, _, power, n, arm = key
                    args = ["huge", 128, 1 << power, SEED, int(arm == "O"), *cpus[:n]]
                    t = time.monotonic_ns()
                    output = subprocess.check_output([exe, *map(str, args)], timeout=15)
                    elapsed = time.monotonic_ns() - t
                    values = list(map(int, output.split()))
                    print(study.encode([key, elapsed, values]), file=stream, flush=True)
                meta["blocks"].append([time.monotonic_ns() - start, study.throttles() - before])
                fcntl.flock(lock, fcntl.LOCK_UN)
        meta["raw"] = study.digest(out / "raw.jsonl")
        (out / "manifest.json").write_text(study.encode(meta) + "\n")
    (out / "review.json").write_text(study.encode(score((out / "raw.jsonl").read_text())) + "\n")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("action", choices=["collect-vm", "check"])
    cli.add_argument("out", type=Path)
    args = cli.parse_args()
    if args.action == "collect-vm":
        collect(args.out)
    review = check(args.out)
    for label, result in review["cases"].items():
        print(label, result["passed"], result["worst_p90"], result["flags"],
              {n: x["failures"] for n, x in result["widths"].items()})
    print("VM choice", review["choice"])
