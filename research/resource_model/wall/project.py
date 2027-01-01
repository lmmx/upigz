"""Project a new trusted input or an existing work.json row, without refitting."""
import argparse
import json
import subprocess
from collections import defaultdict
from pathlib import Path

from forecast import comparisons
from inputs import HERE, M, digest
from measure import keys, key
from model import predict
from score import load, need


def trace(binary, gz, raw):
    counts = subprocess.check_output([binary, gz, raw], text=True)
    chunks = defaultdict(list)
    members = set()
    for line in counts.splitlines():
        size, n, *row = map(int, line.split())
        need(row[2] == row[3] + row[5] + row[6], "semantic mismatch")
        members.add(n)
        chunks[str(size)].append(row)
    need(len(members) == 1 and str(M) in chunks, "missing trace")
    data = gz.read_bytes()
    u = raw.stat().st_size
    need(0 < u < 2**32, "only nonempty sub-4GiB outputs supported")
    for rows in chunks.values():
        need(sum(r[2] for r in rows) == u, "work mismatch")
    return dict(c=len(data), u=u, members=members.pop(), gzip_sha256=digest(data),
                decoded_sha256=digest(raw.read_bytes()), isize=int.from_bytes(data[-4:], "little"),
                chunks=chunks)


def project(x, f):
    ms = {}
    for k in keys(["input"]):
        _, b, c, t = k
        vm = predict(x, t, c, f["prices"][b])
        i9 = predict(x, t, c, f["prices"][b], machine=f["i9_transfer"][key((c, t))])
        q = f["vm_q90_factors"][c]
        ms[key(k)] = dict(vm=vm, vm_band=[vm/q, vm*q], i9_scenario=i9)
    ratios = [dict(contrast=kind, numerator=a, denominator=b,
                   vm=ms[a]["vm"]/ms[b]["vm"],
                   i9_scenario=ms[a]["i9_scenario"]/ms[b]["i9_scenario"])
              for kind, a, b in comparisons(["input"])]
    return dict(input=x, ms=ms, ratios=ratios, limitations=f["i9_scope"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    which = parser.add_mutually_exclusive_group(required=True)
    which.add_argument("--name", help="name in work.json")
    which.add_argument("--trace", type=Path, nargs=3, metavar=("COUNTER", "GZIP", "REFERENCE"))
    args = parser.parse_args()
    x = trace(*args.trace) if args.trace else json.loads((HERE / "work.json").read_text())[args.name]
    print(json.dumps(project(x, load()), indent=2))
