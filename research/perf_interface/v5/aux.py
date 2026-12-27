"""Marker group audit and independent extra kernel services for W3 controls."""
from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from .calibrate import LAYOUTS, load_data
from .inputs import EVIDENCE, check, guard, manifest, read, sha
from .observe import compact, need


def supplement(obs, bins, directory, reps=0, layout="default", cpu=None):
    name = obs["corpus"]
    meta = manifest()[name]
    need(meta["raw_sha256"] == obs["digest"], "unknown data")
    path = directory / meta["filename"]
    check(path, meta)
    if reps:
        need(name in guard(manifest()), "refuse timing outside calibration")
    exe = bins / ("aux_" + layout)
    need(sha(exe.read_bytes()) == read(bins / "aux_build.json")["binaries"][layout]["sha256"],
         "changed auxiliary binary")
    with tempfile.NamedTemporaryFile() as table:
        for c in obs["chunks"]:
            table.write(f"{c['start']} {c['end']} {c['raw']}\n".encode())
        table.flush()
        cmd = [exe, path, table.name, str(reps)]
        if cpu is not None:
            cmd = ["taskset", "-c", str(cpu)] + cmd
        text = subprocess.check_output(cmd, text=True)
    counts, ns = [], {}
    digest = None
    for line in text.splitlines():
        kind, idx, *rest = line.split()
        if kind == "markers":
            need(len(counts) == int(idx), "missing marker count")
            counts.append(dict(zip(["slow8", "changes8", "marked", "flips"], map(int, rest), strict=True)))
        elif kind == "ns":
            k, divisor, *x = rest
            need(reps and len(x) == reps and min(map(int, x)) > 0 and int(divisor) > 0,
                 "missing auxiliary samples")
            ns.setdefault(idx, {})[k] = [round(int(y)/int(divisor), 3) for y in x]
        elif kind == "digest":
            digest = idx
        else:
            raise ValueError("unknown auxiliary observation")
    need(digest == obs["digest"] and len(counts) == len(obs["chunks"]), "auxiliary output mismatch")
    return counts, ns


def collect(bins, directory, calibration, out, cpu, reps):
    with out.open("x") as f:
        for i, row in enumerate(load_data(calibration / "service.jsonl")):
            o = row["observation"]
            if o["route"] not in ("w3", "one"):
                continue
            base = [supplement(o, bins, directory, layout=layout)[0] for layout in LAYOUTS]
            need(base[0] == base[1], "auxiliary semantics changed across layouts")
            times = {}
            for layout in LAYOUTS[::(1 if i % 2 else -1)]:
                counts, times[layout] = supplement(o, bins, directory, reps, layout, cpu)
                need(counts == base[0], "changed counts during timing")
            record = {k: o[k] for k in ("corpus", "digest", "route", "cb")}
            print(compact(dict(**record, counts=base[0], ns=times)), file=f, flush=True)
    shutil.copyfile(bins / "aux_build.json", out.with_name("aux_build.json"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--calibration", type=Path, default=EVIDENCE / "calibration")
    parser.add_argument("--cpu", type=int, default=4)
    parser.add_argument("--reps", type=int, default=9)
    args = parser.parse_args()
    collect(args.bins, args.data, args.calibration, args.out, args.cpu, args.reps)
