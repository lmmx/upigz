"""Test longer contiguous handoff windows on this VM only."""

import argparse
from collections import defaultdict
import fcntl
import hashlib
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

if __package__:
    from . import check, vm
else:
    import check
    import vm

COUNTS = (6400, 12800, 25600)
SEED = 580522
OBS = {"a": 0, "b": 0, "o": 1}
WARM = 800


def design():
    return dict(seed=SEED, obs=OBS, warm=WARM, counts=COUNTS, parent=vm.design(),
                runner=vm.sha(Path(__file__)), plan=vm.sha(vm.HERE / "LENGTH.md"))


def order(b):
    def rank(key):
        return hashlib.sha256(vm.canonical([SEED, b // 2, key]).encode()).digest()

    return sorted([(n, t) for n in COUNTS for t in OBS], reverse=bool(b % 2), key=rank)


def throttled():
    stats = dict(s.split() for s in Path("/sys/fs/cgroup/cpu.stat").read_text().splitlines())
    return int(stats["nr_throttled"])


def collect(path):
    host = vm.vm()
    with tempfile.TemporaryDirectory() as d, path.open("x") as out:
        exe = Path(d) / "signal"
        subprocess.run(["gcc", *vm.FLAGS, vm.SOURCE, "-o", exe], check=True)

        def emit(rec):
            print(vm.canonical(rec), file=out, flush=True)

        emit(dict(design=design(), exe=vm.sha(exe), host=host))
        start = time.monotonic_ns()
        for b in range(vm.BLOCKS):
            with open("/tmp/cfarbench", "a") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                vm.require(vm.vm() == host, "VM drift")
                begin, before = time.monotonic_ns(), throttled()
                for count, tag in order(b):
                    args = [vm.K, vm.WORKERS, count, WARM, OBS[tag], *vm.LANES]
                    line = subprocess.check_output([exe, "signal", *map(str, args)],
                                                   text=True, timeout=15)
                    emit([b, count, tag, list(map(int, line.split()))])
                emit([b, time.monotonic_ns() - begin, throttled() - before])
            print(f"{b+1}/{vm.BLOCKS}", flush=True)
        emit(dict(elapsed_ns=time.monotonic_ns() - start))


def replay(path):
    lines = iter(path.read_bytes().splitlines(keepends=True))

    def take():
        line = next(lines, None)
        vm.require(line is not None, "truncated")
        obj = json.loads(line)
        vm.require(line == (vm.canonical(obj) + "\n").encode(), "noncanonical")
        return obj

    h = take()
    vm.require(vm.canonical(h["design"]) == vm.canonical(design()), "design")
    vm.require("AMD EPYC" in h["host"]["cpu"] and h["host"]["quota"] == "400000 100000"
               and h["host"]["affinity"] == [0, 1, 2, 3, 4], "vm host")
    data = defaultdict(list)
    busy = hot = 0
    for b in range(vm.BLOCKS):
        for count, tag in order(b):
            r = take()
            vm.require(len(r) == 4 and vm.canonical(r[:3]) == vm.canonical([b, count, tag]),
                       "order")
            data[count, tag].append(check.parse(
                r[3], "signal", vm.K, vm.WORKERS, count, WARM, OBS[tag]))
        trailer = take()
        vm.require(len(trailer) == 3 and all(type(x) == int for x in trailer)
                   and trailer[0] == b and trailer[1] > 0 and trailer[2] >= 0, "trailer")
        busy += trailer[1]
        hot += trailer[2]
    end = take()
    vm.require(list(end) == ["elapsed_ns"] and type(end["elapsed_ns"]) == int
               and end["elapsed_ns"] >= busy and next(lines, None) is None, "end")
    report = dict(sha256=vm.sha(path), throttles=hot, run_ns=busy,
                  elapsed_ns=end["elapsed_ns"], results={})
    eligible = []
    for count in COUNTS:
        failures = []
        result = report["results"][count] = dict(failures=failures)
        for tag in OBS:
            rows = data[count, tag]
            obs = result[tag] = dict(accounting=check.misses(rows, len(vm.LANES)))
            if obs["accounting"] > 2:
                failures.append(f"{tag}/accounting")
            if tag == "o":
                gaps = [r["longest"] * r["stamps"] / r["wall"] for r in rows]
                obs["max_to_mean_gap"] = [round(x, 3) for x in (median(gaps), max(gaps))]
            for key in ["wall", "cpu"]:
                v = [r[key] for r in rows]
                obs[key] = check.stability(v)
                if not obs[key]["ok"]:
                    failures.append(f"{tag}/{key}/stability")
                if tag != "a":
                    ratio = check.ratios([r[key] for r in data[count, "a"]], v)
                    obs[key]["paired"] = ratio
                    if not ratio["ok"]:
                        failures.append(f"{tag}/{key}/ratio")
        worst = max(result["b"][key]["paired"]["abs_pct"][1] for key in ("wall", "cpu"))
        result["worst_p90_pct"] = worst
        if not failures:
            eligible.append((worst, count))
    report["recommendation"] = min(eligible)[1] if eligible else None
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--collect", type=Path, metavar="NEW_FILE")
    p.add_argument("--read", type=Path, default=Path(__file__).with_name("length.jsonl"))
    args = p.parse_args()
    if args.collect:
        collect(args.collect)
    else:
        print(json.dumps(replay(args.read), sort_keys=True, indent=2))
