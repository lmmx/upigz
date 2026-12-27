"""Record sizes of rejected parses separately from all byte-conserving output."""
from __future__ import annotations

import argparse
import shutil
import subprocess
from pathlib import Path

from .geometry import load
from .inputs import EVIDENCE, check, manifest, read, sha, write
from .observe import need

STOP = (1 << 64)-1


def pending(observations):
    for (name, route, cb), o in observations.items():
        hits = [s for s in o["scans"] if s["hit"]]
        for j, s in enumerate(hits):
            if s["squash"]:
                stop = hits[j+1]["hit"] if j+1 < len(hits) else STOP
                yield f'{name}/{s["hit"]}/{stop}', name, s, stop


def collect(bins, data, evidence):
    exe = bins / "discard_default"
    build = bins / "discard_build.json"
    need(sha(exe.read_bytes()) == read(build)["binaries"]["default"]["sha256"], "changed binary")
    rows = {}
    for key, name, scan, stop in pending(load(evidence/"geometry.jsonl")):
        if key in rows:
            continue
        meta = manifest()[name]
        path = data / meta["filename"]
        check(path, meta)
        out = subprocess.check_output([exe, path, str(scan["hit"]), str(stop)], text=True)
        row = {}
        for line in out.splitlines():
            kind, *values = line.split()
            labels = ("ok", "raw", "extent") if kind == "m0" else (
                "ok", "raw", "lit", "cmds", "tail", "end", "blocks")
            row[kind] = dict(zip(labels, map(int, values), strict=True))
        need(set(row) == {"m0", "m3", "ht5", "ht6", "f5"}, "missing speculation result")
        rows[key] = row
    write(evidence/"discard.json", rows)
    shutil.copy2(build, evidence/build.name)


def annotate(observations, path):
    rows = read(path)
    keys = set()
    for key, _, scan, _ in pending(observations):
        scan["discard"] = rows[key]
        keys.add(key)
    need(keys == set(rows), "unexpected speculative start")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("bins", type=Path)
    p.add_argument("data", type=Path)
    p.add_argument("--evidence", type=Path, default=EVIDENCE)
    args = p.parse_args()
    collect(args.bins, args.data, args.evidence)
