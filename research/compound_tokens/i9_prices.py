"""Read the published #100 coefficients and existing i9 probes. No refitting."""

import gzip
from hashlib import sha256
from io import BytesIO
import json
import math
import subprocess
import tarfile

from hardware import NAME, REV, SHA
from screen import ROOT, CORPORA, need

PRICES = "49c3fae11337a955887bee70131e8f198c58a365"
BASE = "research/timing_model/published/"


def show(ref, path):
    """Read an immutable blob without changing the checkout."""
    return subprocess.check_output(["git", "show", ref + ":" + path], cwd=ROOT)


def read():
    """Check the exported evidence against the timing archive, keep stage ablations separate."""
    bundle = show(REV, "i9-timing/" + NAME + ".tar.gz")
    need(sha256(bundle).hexdigest() == SHA, "bundle")
    result = {
        "price_revision": PRICES,
        "archive_revision": REV,
        "archive_sha256": SHA,
        "exports": {},
    }
    with tarfile.open(fileobj=BytesIO(bundle), mode="r:gz") as t:
        for what in ["prices", "causes", "account", "score", "exposure"]:
            file = what + "-0.1.6-i9.json"
            raw = show(PRICES, BASE + file)
            d = json.loads(raw)
            result["exports"][file] = sha256(raw).hexdigest()
            if what == "prices":
                need(d["crate"] == "0.1.6", "version")
                result["prices"] = {
                    k: v
                    for k, v in d["prices"].items()
                    if not k.startswith(("one_pass", "left_over"))
                }
            else:
                inside = json.load(t.extractfile(NAME + "/" + what + ".json"))
                need(inside == d, what + " export mismatch")
        probe = json.loads(gzip.decompress(t.extractfile(NAME + "/evidence/probe.json.gz").read()))
    result["reps"] = probe["reps"]
    result["files"] = {}
    for f, spec in CORPORA.items():
        for kib in [1024, 256]:
            name = f + "/" + str(kib)
            rows = [
                dict(zip(probe["fields"], r, strict=True)) for r in probe["files"][name]["chunks"]
            ]
            counts = {k: sum(r[k] for r in rows) for k in probe["fields"] if not k.endswith("_ns")}
            need(
                counts["out"]
                == spec["decoded_bytes"]
                == counts["match_bytes"] + counts["lits"] + counts["stored"],
                name,
            )
            # Use the published definition of the input mix, not a measured branch count.
            h = 0
            for r in rows:
                n = r["lits"] + r["cmds"]
                for m in (r["lits"], r["cmds"]):
                    if m:
                        h -= m * math.log2(m / n)
            counts["turns"] = round(h, 2)
            service = {
                k: round(sum(r[k] for r in rows) * 1e-6, 4)
                for k in probe["fields"]
                if k.endswith("_ns")
            }
            result["files"][name] = dict(
                chunks=len(rows),
                counts=counts,
                **{"service_ms": {k[:-3]: v for k, v in service.items()}},
            )
    return result


if __name__ == "__main__":
    print(json.dumps(read(), indent=2))
