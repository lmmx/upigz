"""Cold-process validation runner. Does not submit or modify workstation jobs."""
import itertools
import json
import os
import platform
import random
import subprocess
import sys
import time
from pathlib import Path

from inputs import HERE, TEST, TRAIN, digest, validate

BUILDS = ("generic", "native", "v3")
WORKERS = (1, 2, 4, 10, 20)
CONTRACTS = ("stream", "fresh", "cli")
BLOCKS = 5
SEED = 150173
ENV = {"LC_ALL": "C"}


def keys(names):
    return list(itertools.product(names, BUILDS, CONTRACTS, WORKERS))


def key(k):
    return "/".join(map(str, k))


def binaries(s):
    return {f"{build}/{binary}": digest((s / build / "release" / binary).read_bytes())
            for build in BUILDS for binary in ("upigz", "upigz-api")}


def meta(s):
    cpu = subprocess.check_output(["lscpu"], text=True, env=ENV)
    return dict(binaries=binaries(s), work=digest((HERE / "work.json").read_bytes()),
                cpu=next(x.split(":", 1)[1].strip() for x in cpu.splitlines()
                         if x.startswith("Model name:")),
                kernel=platform.release(), affinity=sorted(os.sched_getaffinity(0)),
                quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                compiler=subprocess.check_output(["rustc", "-Vv"], text=True),
                blocks=BLOCKS, seed=SEED)


def run(s, k, check, x):
    name, build, contract, workers = k
    out = s / build / "release"
    path = s / (name + ".gz")
    cli = contract == "cli"
    cmd = ([out / "upigz", "-p", str(workers), path] if cli else
           [out / "upigz-api", path, str(workers), contract, "check" if check else "time"])
    start = time.monotonic_ns()
    p = subprocess.run(cmd, check=True, env=ENV, timeout=60, stderr=subprocess.PIPE,
                       stdout=subprocess.PIPE if check else subprocess.DEVNULL)
    elapsed = time.monotonic_ns() - start
    if check:
        if p.stderr or p.stdout != (s / (name + ".raw")).read_bytes():
            raise ValueError(k)
    elif cli:
        if p.stderr:
            raise ValueError(k)
        return elapsed
    else:
        n, ns = map(int, p.stderr.split())
        if n != x["u"] or not 0 < ns <= elapsed:
            raise ValueError(k)
        return ns


def measure(s, mode, dest):
    data = json.loads((HERE / "work.json").read_text())
    validate(data)
    info = meta(s)
    if mode == "train":
        names = TRAIN
    elif mode in ("test", "physical"):
        names = TEST
        freeze = HERE / "forecast.json"
        info["forecast"] = digest(freeze.read_bytes())
        if mode == "test" and json.loads(freeze.read_text())["vm"] != meta(s):
            raise ValueError("VM scope changed")
        if mode == "physical":
            if "i9-10900K" not in info["cpu"] or len(info["affinity"]) != 20:
                raise ValueError("wrong physical target")
    else:
        raise ValueError("use train, test or physical")
    for name in names:
        for ext, field in [("gz", "gzip_sha256"), ("raw", "decoded_sha256")]:
            if digest((s / f"{name}.{ext}").read_bytes()) != data[name][field]:
                raise ValueError(name)
    for k in keys(names):
        run(s, k, True, data[k[0]])
    rng = random.Random(SEED)
    with dest.open("x") as f:
        print(json.dumps(dict(mode=mode, meta=info, start_ns=time.time_ns())), file=f)
        for i in range(BLOCKS):
            for name in rng.sample(names, len(names)):
                order = keys([name])
                rng.shuffle(order)
                for k in order + order[::-1]:
                    print(json.dumps([i, key(k), run(s, k, False, data[name])]), file=f)
                f.flush()
            print("block", i + 1, flush=True)


if __name__ == "__main__":
    measure(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
