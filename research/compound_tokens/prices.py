"""Sum the model team's measured release diagnostics. No fitting or schedule extrapolation."""

import csv
import gzip
import hashlib
import json
import subprocess
import sys

REV = "749eb07af0436bf0d1dd774959d8ba5b9823b836"
FILE = "research/timing_model/evidence/0.1.6-vm/probe.json.gz"
digest = "e85c792507a430dbc987f1be48628a874481bd2a40b8aaeb48db23232faa77ac"

if __name__ == "__main__":
    src = subprocess.check_output(["git", "show", REV + ":" + FILE])
    assert hashlib.sha256(src).hexdigest() == digest
    x = json.loads(gzip.decompress(src))
    fields = [k for k in x["fields"] if k.endswith("_ns")]
    w = csv.writer(sys.stdout, lineterminator="\n")
    w.writerow(["file/cut_KiB", "chunks"] + [k[:-2] + "ms" for k in fields])
    for f in ("wd-256", "silesia"):
        for size in (1024, 256):
            name = f"{f}/{size}"
            d = x["files"][name]
            assert d["starts"] == d["kept"] and d["recovered"] == d["several"] == 0
            totals = dict(zip(x["fields"], map(sum, zip(*d["chunks"], strict=True)), strict=True))
            w.writerow([name, d["kept"]] + [round(totals[k] * 1e-6, 3) for k in fields])
