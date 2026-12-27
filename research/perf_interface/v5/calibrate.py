"""Collect calibration-only service times, twin-thread interference and machine probes on a VM."""
from __future__ import annotations

import argparse
import collections
import json
import os
import platform
import random
import statistics as stats
import subprocess
import tempfile
from pathlib import Path

from .inputs import MIB, ROOT, guard, manifest, price_inputs, read, sha, write
from .observe import Probe, compact, need

K = 1024
LAYOUTS = ("default", "jcc32")
# Reuse the same geometry as single-stage controls. Include stored fallback and tiny windows.
TEST_SIZES = (64*K, 256*K, MIB)
TWIN_CASES = ("cal5-index", "cal5-packets", "cal5-prose", "cal5-interleaved", "cg_binary-8",
              "cg_source-8", "cal5-fast", "cal5-long", "cal5-stored")
TWIN_ROUTES = {
    "w3": ["m3_p1", "m3_replay", "m0_p1", "m0_resolve", "find3"],
    "w6": ["ht6_p1", "ht6_replay", "direct", "header6", "find6"],
}


def host():
    def get(path):
        p = Path(path)
        return p.read_text().strip() if p.is_file() else None
    return {"os": platform.system(), "kernel": platform.release(),
            "cpu": next(line.split(":")[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
                        if line.startswith("model name")),
            "l2_shared": {str(i): get(f"/sys/devices/system/cpu/cpu{i}/cache/index2/shared_cpu_list")
                          for i in sorted(os.sched_getaffinity(0))},
            "cpu_max": get("/sys/fs/cgroup/cpu.max"), "thp": get("/sys/kernel/mm/transparent_hugepage/enabled")}


def machine(out: Path, first: int, other: int, reps: int):
    """Warm page rewrite is a same-buffer control for incremental first touch."""
    with tempfile.TemporaryDirectory() as d:
        exe = Path(d) / "machine"
        subprocess.run(["gcc", "-O3", "-pthread", "-std=gnu11", "-march=x86-64-v3",
                        "-Wall", "-Wextra", "-Werror", str(ROOT / "v5/machine.c"), "-o", str(exe)],
                       check=True)
        with (out / "machine.tsv").open("xb") as f:
            subprocess.run([exe, str(first), str(other), str(reps)], check=True, stdout=f)
        return sha(exe.read_bytes())


def read_machine(path: Path):
    data = collections.defaultdict(list)
    for line in path.read_text().splitlines():
        k, i, j, *values = line.split()
        data[k, int(i), int(j)].append(list(map(float, values)))
    return data


def twin(probe, route, cb, cpus, reps):
    """Two independent processes reach the identical stage before each timed bracket."""
    env = dict(os.environ, CFAR_TWIN="1", CFAR_STAGES=",".join(TWIN_ROUTES[route]))
    with probe.command(route, cb, "default", reps) as cmd:
        pair = [subprocess.Popen(["taskset", "-c", str(c)] + cmd, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, text=True, env=env) for c in cpus]
        try:
            lines = [[], []]
            while True:
                signals = []
                for proc, buf in zip(pair, lines):
                    for line in proc.stdout:
                        if line.startswith("wait "):
                            signals.append(line)
                            break
                        buf.append(line)
                if not signals:
                    break
                need(len(signals) == 2 and signals[0] == signals[1], "pair desynchronized")
                for p in pair:
                    p.stdin.write("go\n")
                    p.stdin.flush()
            for p in pair:
                need(p.wait() == 0, "failed twin")
            return [probe.parse("".join(rows), route, cb, reps) for rows in lines]
        finally:
            for p in pair:
                if p.poll() is None:
                    p.kill()
                    p.wait()
                p.stdin.close()
                p.stdout.close()


def median_rows(t):
    return {i: {k: round(stats.median(x), 3) for k, x in row.items()} for i, row in t.items()}


def collect_twins(bins, data, out, cpu_pairs, reps):
    seed = random.Random(7821)
    with (out / "twins.jsonl").open("x") as f:
        for name in TWIN_CASES:
            p = Probe(bins, data, name)
            for route in TWIN_ROUTES:
                cb = MIB
                base, _ = p.observe(route, cb)
                order = list(cpu_pairs)
                seed.shuffle(order)
                for cpus in order:
                    pair = twin(p, route, cb, cpus, reps)
                    need(all(o == base for o, _ in pair), "twin semantic mismatch")
                    print(compact(dict(corpus=name, route=route, cpus=cpus, cb=cb,
                                       ns=[median_rows(t) for _, t in pair])), file=f, flush=True)
            print(f"twins {name}", flush=True)


def collect_hot(bins, data, out, cpu, reps):
    seed = random.Random(2897)
    jobs = []
    for name in sorted(guard(manifest(), data)):
        for cb in TEST_SIZES:
            if cb == 64*K and name not in ("cal5-index", "cal5-fast", "cal5-interleaved", "source-small"):
                continue
            jobs.extend((name, mode, cb) for mode in ("w3", "w5", "w6"))
        jobs.append((name, "one", 0))
    seed.shuffle(jobs)
    with (out / "service.jsonl").open("x") as f:
        for i, (name, route, cb) in enumerate(jobs):
            p = Probe(bins, data, name)
            # Check both layouts, the independently decoded lengths and the full digest first.
            geometry = [p.observe(route, cb, layout)[0] for layout in LAYOUTS]
            need(geometry[0] == geometry[1], "layout semantic mismatch")
            ns = {}
            for layout in LAYOUTS[::(1 if i % 2 else -1)]:
                observed, times = p.observe(route, cb, layout, reps, cpu)
                need(observed == geometry[0], "service semantic mismatch")
                ns[layout] = times
            print(compact(dict(observation=geometry[0], ns=ns)), file=f, flush=True)
            if i % 10 == 0 or i == len(jobs)-1:
                print(f"service {i+1}/{len(jobs)}", flush=True)


def load_data(path):
    allowed = guard(manifest())
    for line in path.read_text().splitlines():
        r = json.loads(line)
        o = r.get("observation", r)
        need(o["corpus"] in allowed, "disallowed measurement")
        if o.get("digest"):
            need(o["digest"] == allowed[o["corpus"]]["raw_sha256"], "disallowed identity")
        yield r


def pricing_data(path):
    """Keep original probe receipts intact. Filter before deriving any service price or fold."""
    approved = price_inputs()
    for r in load_data(path):
        if r.get("observation", r)["corpus"] in approved:
            yield r


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--steps", nargs="+", choices=("machine", "hot", "twins"),
                        default=("machine", "hot", "twins"))
    parser.add_argument("--solo-cpu", type=int, default=4)
    parser.add_argument("--other-cpu", type=int, default=2)
    parser.add_argument("--controls", default="0-1,0-2,2-3,2-4", help="share L2, separate L2, ...")
    parser.add_argument("--reps", type=int, default=9)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    pairs = [list(map(int, p.split("-"))) for p in args.controls.split(",")]
    meta = dict(host=host(), build=read(args.bins / "probe_build.json"), reps=args.reps,
                solo_cpu=args.solo_cpu, other_cpu=args.other_cpu, pairs=pairs)
    need(args.reps >= 5 and len(args.steps) == len(set(args.steps)), "invalid experiment")
    if "machine" in args.steps:
        meta["machine_sha256"] = machine(args.out, args.solo_cpu, args.other_cpu, args.reps)
    if "hot" in args.steps:
        collect_hot(args.bins, args.data, args.out, args.solo_cpu, args.reps)
    if "twins" in args.steps:
        collect_twins(args.bins, args.data, args.out, pairs, args.reps)
    write(args.out / "calibration.json", meta)
