"""Untuned real-file extension. No changes to d9984e9 or its primary score."""
import json
import random
import subprocess
import sys
import time
import zipfile
from collections import defaultdict
from pathlib import Path
from statistics import geometric_mean

from forecast import read, observations, affine, sha
from inputs import HERE, digest
from measure import keys, key, run, meta, BLOCKS, SEED
from model import baselines, predict
from score import load, need

NAMES = ("git", "enwik8")
GIT = "f4c4e98667800585d218dfdf415eb72f73baa7abcac4569e2ce497970f8d6665"
ZIP = "547994d9980ebed1288380d652999f38a14fe291a6247c157c3d33d4932534bc"


def cells():
    return [k for k in keys(NAMES) if k[1] == "v3"]


def sequence():
    rng = random.Random(SEED)
    for i in range(BLOCKS):
        order = cells()
        rng.shuffle(order)
        for k in order + order[::-1]:
            yield i, k


def prepare(s):
    need(digest((s / "git.gz").read_bytes()) == GIT, "Git tar")
    need(digest((s / "enwik8.zip").read_bytes()) == ZIP, "enwik8")
    with zipfile.ZipFile(s / "enwik8.zip") as z:
        (s / "enwik8.gz").write_bytes(subprocess.check_output(["gzip", "-6n"], input=z.read("enwik8")))
    data = {}
    for name in NAMES:
        src = s / (name + ".gz")
        raw = s / (name + ".raw")
        raw.write_bytes(subprocess.check_output(["gzip", "-dc", src]))
        chunks = defaultdict(list)
        for line in subprocess.check_output([s / "counts", src, raw], text=True).splitlines():
            size, members, *values = map(int, line.split())
            need(members == 1 and values[2] == values[3] + values[5] + values[6], "trace")
            chunks[str(size)].append(values)
        u = raw.stat().st_size
        need(len(chunks) == 2 and all(sum(r[2] for r in rows) == u for rows in chunks.values()),
             "work totals")
        data[name] = dict(u=u, isize=u, members=1, c=src.stat().st_size, chunks=chunks,
                          gzip_sha256=digest(src.read_bytes()), decoded_sha256=digest(raw.read_bytes()))
    return data


def extend(data):
    f = load()
    _, blocks = read(HERE / "train.jsonl", "train")
    work = json.loads((HERE / "work.json").read_text())
    obs = observations("v3", blocks)
    rates = baselines(work, obs, 4)
    vm, physical = {}, {}
    for k in cells():
        n, b, c, t = k
        x = data[n]
        u = x["u"] / 1e6
        a, slope = affine(work, obs, c, t)
        vm[key(k)] = [predict(x, t, c, f["prices"][b]), *(v*u for v in rates[c, t]), a+slope*u]
        physical[key(k)] = predict(x, t, c, f["prices"][b], machine=f["i9_transfer"][key((c, t))])
    return dict(inputs=data, vm_ms=vm, i9_scenario_ms=physical,
                bands=f["vm_q90_factors"], original=sha("forecast.json"))


def measure(s, dest):
    info = meta(s)
    need(info == load()["vm"], "scope changed")
    data = json.loads((HERE / "archives.json").read_text())["inputs"]
    for n, x in data.items():
        for ext, field in [("gz", "gzip_sha256"), ("raw", "decoded_sha256")]:
            need(digest((s / f"{n}.{ext}").read_bytes()) == x[field], n)
    for k in cells():
        run(s, k, True, data[k[0]])
    with dest.open("x") as f:
        print(json.dumps(dict(meta=info, forecast=sha("archives.json"), start_ns=time.time_ns())), file=f)
        for i, k in sequence():
            print(json.dumps([i, key(k), run(s, k, False, data[k[0]])]), file=f, flush=True)


if __name__ == "__main__":
    if sys.argv[1] == "prepare":
        print(json.dumps(extend(prepare(Path(sys.argv[2]))), sort_keys=True))
    elif sys.argv[1] == "measure":
        measure(Path(sys.argv[2]), Path(sys.argv[3]))
    else:
        raise ValueError("prepare or measure")
