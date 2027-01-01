"""Recheck #100's later release curve and the time budget from pinned evidence."""

import hashlib
import io
import json
import sys
import subprocess
import tarfile
from screen import CORPORA, ROOT, need


sys.path.insert(0, str(ROOT / "bench"))
from scaling import protocol

REV = "5d2ff9404fe250526d937b41abd95f74c2096ab7"
RUN = "20270101T134925Z"
BUNDLE = f"i9-release-0-1-6-v2/{RUN}.tar.gz"
SHA = "01d68a65ec964256cf7336699ca8470ca97efe9db4571f351d4dba82dd5ea8ad"


def report():
    """Extract only measurements and verify receipt hashes without executing any bundle files."""
    data = subprocess.check_output(["git", "show", f"{REV}:{BUNDLE}"], cwd=ROOT)
    sidecar = subprocess.check_output(["git", "show", f"{REV}:{BUNDLE}.sha256"], cwd=ROOT)
    need(hashlib.sha256(data).hexdigest() == SHA == sidecar.decode().split()[0], "archive")
    result = {"evidence": REV, "bundle": BUNDLE, "sha256": SHA}
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        manifest = t.extractfile(f"{RUN}/SHA256SUMS").read().decode().splitlines()
        for row in manifest:
            wanted, path = row.split(maxsplit=1)
            name = path if path.startswith(RUN + "/") else RUN + "/" + path.removeprefix("./")
            need(hashlib.sha256(t.extractfile(name).read()).hexdigest() == wanted, name)
        rows = [json.loads(line) for line in t.extractfile(f"{RUN}/samples.jsonl")]
        need(len(rows) == 8208, "records")
        result["verified_files"] = len(manifest)
        measured = protocol.score(rows)
        expected = json.load(t.extractfile(f"{RUN}/report.json"))
        need(measured == expected, "does not recompute")
    size = CORPORA["wd-256"]["decoded_bytes"]
    need(protocol.SERIES["decoded_bytes"] == size, "output length")
    result["decoded_bytes"] = size
    result["measurements"] = []
    for c in ("stream", "fresh", "cli"):
        for point in measured[c]["points"]:
            t = point["threads"]
            if t not in (1, 4, 10, 16, 20):
                continue
            gbps = point["gbps"][0]
            wall = size / gbps
            row = dict(contract=c, workers=t, ms=wall / 1e6, gbps=gbps)
            if c != "cli":
                goal = 12 if c == "stream" else 11
                row.update(
                    target=goal,
                    needed_ms=(wall - size / goal) / 1e6,
                    needed_fraction=1 - gbps / goal,
                )
            result["measurements"].append(row)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    report()
