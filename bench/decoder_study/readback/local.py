"""Independent local arithmetic check and optional offline chart. No i9 decisions."""

import csv
import gzip
import hashlib
import json
import math
import statistics as stats
import sys
from collections import defaultdict
from pathlib import Path


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def readback(root):
    complete = json.loads((root / "complete.json").read_text())
    for filename, digest in complete["hashes"].items():
        require(hashlib.sha256((root / filename).read_bytes()).hexdigest() == digest, filename)
    m = json.loads((root / "manifest.json").read_text())
    require(m["host"]["profile"] == "local", "VM bundle only")
    samples = defaultdict(dict)
    with gzip.open(root / "samples.jsonl.gz", "rt") as f:
        for line in f:
            s = json.loads(line)
            pin = m["inputs"][s["corpus"]]
            require(
                s["sha256"] == pin["raw_sha256"]
                and s["bytes"] == pin["raw_bytes"]
                and not s["status"],
                s,
            )
            key = (s["corpus"], s["cpus"], s["mode"], s["arm"])
            require(s["round"] not in samples[key], "duplicate round")
            samples[key][s["round"]] = s
    require(len(samples) == 204, "wrong cell count")
    with (root / "cells.csv").open() as f:
        rows = list(csv.DictReader(f))
    unseen = {
        (*k, t)
        for k in samples
        for t in (
            ("call", "call+release")
            if k[2] == "fresh"
            else ["process" if k[2] == "cli" else "call"]
        )
    }
    for r in rows:
        cell = (r["corpus"], int(r["cpus"]), r["mode"])
        arm = r["arm"]
        key = (*cell, arm)
        unseen.remove((*key, r["fence"]))

        def times(label):
            group = samples[(*cell, label)]
            return [
                group[i]["ns"] + (group[i]["release_ns"] if r["fence"] == "call+release" else 0)
                for i in range(6)
            ]

        def estimate(label):
            obs = times(label)
            ctrl = times("repaired")
            # Recompute directly from products of paired times, with independent t critical value.
            diffs = [
                math.log((obs[i] * obs[i + 1]) / (ctrl[i] * ctrl[i + 1])) / 2 for i in (0, 2, 4)
            ]
            x = sum(diffs) / 3
            h = 4.302652729696142 * math.sqrt(sum((v - x) ** 2 for v in diffs) / 6)
            return math.exp(x), math.exp(x - h), math.exp(x + h)

        point, lo, hi = estimate(arm)
        _, a, b = estimate("duplicate")
        require((r["aa_ok"] == "True") == (a >= 0.95 and b <= 1.05), key)
        t = times(arm)
        pin = m["inputs"][cell[0]]
        expected = dict(
            n=6,
            ratio=point,
            lo=lo,
            hi=hi,
            mean_ms=sum(t) / 6e6,
            median_ms=stats.median(t) / 1e6,
            GB_s=6 * pin["raw_bytes"] / sum(t),
            compressed_GB_s=6 * pin["gz_bytes"] / sum(t),
            cv=stats.stdev(t) * 6 / sum(t),
            max_process_MiB=max(x["peak_kib"] for x in samples[key].values()) / 1024,
        )
        if r["fence"] != "call+release":
            expected["cpu_ms"] = sum(x["cpu_us"] for x in samples[key].values()) / 6000
        for field, value in expected.items():
            require(math.isclose(float(r[field]), value, rel_tol=1e-6), (field, key))
    require(not unseen, "missing rows")
    print(f"Verified {len(samples) * 6} raw VM samples and {len(rows)} reported rows")
    return rows, m


if __name__ == "__main__":
    data, manifest = readback(Path(sys.argv[1]))
    if len(sys.argv) > 2:
        payload = dict(
            rows=data,
            model=manifest["host"]["model"],
            commit=manifest["commit"],
            pins=manifest["inputs"],
        )
        template = Path(__file__).with_name("local.html.in").read_text()
        Path(sys.argv[2]).write_text(
            template.replace(
                "__PAYLOAD__", json.dumps(payload, separators=(",", ":")).replace("<", "\\u003c")
            )
        )
