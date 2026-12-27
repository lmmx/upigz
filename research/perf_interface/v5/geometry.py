"""Materialize checked semantic counters. The resulting file contains no timings."""
from __future__ import annotations

import argparse
import itertools
import json
from pathlib import Path

from .aux import supplement
from .design import physical, local, geometries
from .inputs import EVIDENCE, manifest, read
from .observe import Probe, compact, need


def all_keys():
    return sorted(set(geometries(physical())) | set(geometries(local())))


def collect(bins, data, path):
    with path.open("x") as f:
        for name, jobs in itertools.groupby(all_keys(), key=lambda k: k[0]):
            p = Probe(bins, data, name)
            for _, mode, cb in jobs:
                print(name, mode, cb, flush=True)
                obs, times = p.observe(mode, cb)
                need(not times, "semantic pass cannot contain timings")
                if mode == "w3":
                    counts, times = supplement(obs, bins, data)
                    need(not times, "marker pass cannot contain timings")
                    for c, row in zip(obs["chunks"], counts, strict=True):
                        c.update(row)
                print(compact(obs), file=f, flush=True)


def load(path):
    observations = {}
    m = manifest()
    for line in path.read_text().splitlines():
        o = json.loads(line)
        need(set(o) == {"corpus", "route", "cb", "scans", "chunks", "splits", "gz", "raw", "digest"},
             "unexpected observation keys")
        key = o["corpus"], o["route"], o["cb"]
        need(key not in observations and o["digest"] == m[key[0]]["raw_sha256"] and
             o["raw"] == m[key[0]]["raw_bytes"] and o["gz"] == m[key[0]]["gz_bytes"], "geometry mismatch")
        observations[key] = o
    need(sorted(observations) == all_keys(), "incomplete geometry")
    return observations


def features(evidence=EVIDENCE):
    """Join additional untimed counters. Keep calibration data out of this path."""
    from .detail import annotate, load_tiers
    from .discard import annotate as discarded
    observations = load(evidence / "geometry.jsonl")
    discarded(observations, evidence / "discard.json")
    names = {name for name, _, _ in observations}
    m = manifest()
    need(all(m[name]["split"] != "calibration" for name in names), "calibration name in grid")
    tiers = load_tiers(evidence / "copy_tiers.jsonl", names)
    headers = read(evidence / "headers.json")
    need(set(headers) <= names, "unexpected header identity")
    for (name, route, cb), o in observations.items():
        annotate(o, tiers)
        if route in ("w5", "w6", "split"):
            pieces = headers[name][str(cb)]
            need(all(0 <= hits <= n <= o["gz"] for n, hits in pieces), "invalid header flags")
            o["headers"] = pieces
    return observations


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bins", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    collect(args.bins, args.data, args.out)
    obs = load(args.out)
    print(f"{len(obs)} routes, {sum(len(o['chunks']) for o in obs.values())} verified chunks")
