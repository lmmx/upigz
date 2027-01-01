"""Draft physical research receipt. No queue, ready signal, dispatch or submission."""
import json
import random
import subprocess
import time
from pathlib import Path

from inputs import HERE, TEST, TRAIN, digest
from measure import BLOCKS, SEED, binaries, key, keys, run
from qual_0_1_5.protocol import check_health, check_machine


def plan(names):
    rng = random.Random(SEED)
    for i in range(BLOCKS):
        for name in rng.sample(names, len(names)):
            order = keys([name])
            rng.shuffle(order)
            for k in order + order[::-1]:
                yield i, k


def check_records(records, samples):
    if len(records) != samples + 1:
        raise ValueError("health count")
    check_machine(records[0]["machine"])
    for record in records:
        check_health([record], preflight=True)
        for k in ("throttles", "governors"):
            if record[k] != records[0][k]:
                raise ValueError("host conditions changed")


def collect(s, dest, mode):
    from qual_0_1_5.run import machine, health
    from score import load, FROZEN

    f = load()
    names = TEST if mode == "physical" else TRAIN
    x = json.loads((HERE / "work.json").read_text())
    host = machine(s, False)
    check_machine(host)
    check_health([health()], preflight=True)
    compiler = subprocess.check_output(["rustc", "-Vv"], text=True)
    if compiler != f["vm"]["compiler"]:
        raise ValueError("compiler changed")
    meta = dict(binaries=binaries(s), compiler=compiler, work=f["sha256"]["work.json"],
                cpu=host["cpu"], affinity=host["affinity"], quota="max (ancestors checked)",
                blocks=BLOCKS, seed=SEED, forecast=FROZEN)
    for n in names:
        for ext, field in [("gz", "gzip_sha256"), ("raw", "decoded_sha256")]:
            if digest((s / f"{n}.{ext}").read_bytes()) != x[n][field]:
                raise ValueError(n)
    for k in keys(names):
        run(s, k, True, x[k[0]])
    with dest.open("x") as raw, Path(str(dest) + ".health").open("x") as log:
        print(json.dumps(dict(mode=mode, meta=meta, start_ns=time.time_ns())), file=raw)
        first = health() | {"machine": host}
        print(json.dumps(first), file=log)
        for i, k in plan(names):
            ns = run(s, k, False, x[k[0]])
            record = health()
            print(json.dumps(record), file=log)
            check_records([first, record], 1)
            print(json.dumps([i, key(k), ns]), file=raw)
    if meta["binaries"] != binaries(s):
        raise ValueError("binary changed")


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scratch", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--registered-study", required=True, choices=("physical", "calibration"))
    args = parser.parse_args()
    collect(args.scratch, args.destination, args.registered_study)
