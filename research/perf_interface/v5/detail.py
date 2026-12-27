"""Exact dynamic copy-tier counters. The extraction binary has no timer."""
from __future__ import annotations

import argparse
import json
import subprocess
import tempfile
from collections import defaultdict
from pathlib import Path

from .calibrate import load_data
from .inputs import EVIDENCE, check, manifest, read, sha
from .observe import compact, need

KEYS = ("raw matches copy runs dist_lt8 dist_lt16 dist_lt32 distance_one longer16 longer64 "
        "overlap_bytes self_copy_bytes scalar_bytes last_commands short_literals early "
        "length16_changes distance32_changes").split()
LANES = ("full", "ht5", "ht6", "f5")


def collect(bins, directory, evidence):
    exe = bins / "detail_default"
    need(sha(exe.read_bytes()) == read(bins/"detail_build.json")["binaries"]["default"]["sha256"],
         "detail binary changed")
    groups = defaultdict(lambda: defaultdict(dict))
    from .geometry import load
    for o in [x["observation"] for x in load_data(evidence/"calibration/service.jsonl")] + list(
            load(evidence/"geometry.jsonl").values()):
        for c in o["chunks"]:
            d = groups[o["corpus"]][c["start"], c["end"]]
            for lane in LANES:
                if lane in c:
                    d[c[lane]["raw"]] = c[lane]
    inputs = manifest()
    with (evidence/"copy_tiers.jsonl").open("x") as hold, (evidence/"calibration/copy_tiers.jsonl").open("x") as train:
        for name in sorted(groups):
            path = directory / inputs[name]["filename"]
            check(path, inputs[name])
            rows = []
            with tempfile.NamedTemporaryFile() as f:
                for (start, end), d in sorted(groups[name].items()):
                    sizes = sorted(d, reverse=True)
                    f.write((" ".join(map(str, [start, end, *sizes]))+"\n").encode())
                    rows.extend((start, end, d[n]) for n in sizes)
                f.flush()
                lines = subprocess.check_output([exe, path, f.name], text=True).splitlines()
            packed = []
            for line, (a, b, t) in zip(lines, rows, strict=True):
                x = list(map(int, line.split()))
                need(len(x) == len(KEYS) and x[:4] == [t[k] for k in KEYS[:4]], "invalid token prefix")
                packed.append([a, b, *x])
            out = train if inputs[name]["split"] == "calibration" else hold
            print(compact(dict(corpus=name, digest=inputs[name]["raw_sha256"], events=packed)),
                  file=out, flush=True)


def load_tiers(path, include):
    inputs = manifest()
    out = {}
    for line in path.read_text().splitlines():
        r = json.loads(line)
        name = r["corpus"]
        need(name in include, "cross-split tier data")
        need(r["digest"] == inputs[name]["raw_sha256"], "unknown tier input")
        for a, b, *row in r["events"]:
            key = name, a, b, row[0]
            need(key not in out, "duplicate tier feature")
            out[key] = dict(zip(KEYS, row, strict=True))
    need({k[0] for k in out} == set(include), "missing tier data")
    return out


def annotate(o, tiers):
    for c in o["chunks"]:
        for lane in LANES:
            if lane in c:
                t = c[lane]
                features = tiers[o["corpus"], c["start"], c["end"], t["raw"]]
                need(all(t[k] == features[k] for k in KEYS[:4]), "prefix disagreement")
                t.update(features)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("--evidence", type=Path, default=EVIDENCE)
    args = parser.parse_args()
    collect(args.bins, args.data, args.evidence)
