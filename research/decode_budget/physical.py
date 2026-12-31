"""Replay the three historical scorers and keep distinct inputs to the cost model."""

import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ARCHIVES = [
    (
        "qual_0_1_4",
        "2b0ed8e5d95cf7d9b45e5bd1a0ca64be55ff0a7a",
        "i9-qual-0-1-4/20261231T110949Z",
        "355245975a2a847d05900e4fec5ac455ffd79c25c3a525eb22ee48cb876fbc0a",
    ),
    (
        "qual_0_1_4_v2",
        "f71ba55526835e1e98a9fe28ee115ce2287d95d4",
        "i9-qual-0-1-4-v2/20261231T125124Z",
        "c13080a93ec9c81840d48f4a65a9a2f255f88ac14935130892a1749c33b90875",
    ),
    (
        "scaling",
        "b38620ebf2d6312435fe17b1f7ac02f3ea9e723d",
        "i9-release-0-1-4-v2/20261231T155008Z",
        "17b553ab5d25d7ac6bd84a34cc0e0be8dd5267318d41688b2f8740b0a5c25772",
    ),
]


def get(ref, name):
    """Read one blob at its immutable evidence commit."""
    return subprocess.check_output(["git", "show", f"{ref}:{name}"], cwd=ROOT)


def readback(protocol, ref, name, digest):
    """Verify the archive, hardware, health, byte checks and score from the raw samples."""
    release = protocol == "scaling"
    spec = importlib.util.spec_from_file_location(
        protocol, ROOT / "bench" / protocol / "protocol.py"
    )
    p = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(p)
    with tempfile.TemporaryDirectory() as temp:
        file = Path(temp) / "data.tar.gz"
        file.write_bytes(get(ref, name + ".tar.gz"))
        assert digest == hashlib.sha256(file.read_bytes()).hexdigest()
        assert digest == get(ref, name + ".tar.gz.sha256").split()[0].decode()
        with tarfile.open(file) as archive:
            archive.extractall(temp, filter="data")
        d = Path(temp) / Path(name).name
        subprocess.run(["sha256sum", "-c", "--quiet", "SHA256SUMS"], cwd=d, check=True)

        def rows(stem):
            return [json.loads(x) for x in (d / f"{stem}.jsonl").read_text().splitlines()]

        meta = json.loads((d / "identity.json").read_text())
        assert not meta.get("dry")
        if release:
            p.check_machine(meta["machine"], meta["pin"])
        else:
            p.check_machine(meta["machine"])
        p.check_health(rows("health"))
        checks = rows("checks")
        if release:
            assert len(checks) == 32 and all(x[-1] == meta["pin"]["decoded_sha256"] for x in checks)
        else:
            assert len(checks) == 68 and all(
                x[4:] == [True, p.CORPORA[x[0]]["decoded_bytes"], p.CORPORA[x[0]]["decoded_sha256"]]
                for x in checks
            )
        samples = rows("samples")
        report = p.score(samples)
        assert report == json.loads((d / "report.json").read_text())
        verdict = (d / "outcome.txt").read_text().strip()
        data = {
            "archive": name,
            "sha256": digest,
            "verdict": verdict,
            "head": meta["head"],
            "rows": len(samples),
            "checks": len(checks),
        }
        if release:
            for c in report["stream"]["points"]:
                if c["threads"] in (10, 16, 20):
                    ns = meta["pin"]["decoded_bytes"] / c["gbps"][0]
                    data[c["threads"]] = {
                        "ms": ns / 1e6,
                        "gbps": c["gbps"],
                        "to_target_ms": (ns - meta["pin"]["decoded_bytes"] / 10) / 1e6,
                    }
        else:
            for c in report["cells"]["wd-256:stream"]:
                t = c["threads"]
                if t in (4, 10, 20):
                    zs = [
                        x
                        for x in samples
                        if x[:2] == ["wd-256", "stream"] and x[2] > 0 and x[3:5] == ["cand", t]
                    ]
                    data[t] = {
                        "ms": 268.385295 / c["cand_gbps"][0],
                        "gbps": c["cand_gbps"],
                        "cpu_ms": sum(x[7] for x in zs) / len(zs) / 1e6,
                        "busy": c["cand_cpus"],
                        "rss_mib": c["cand_rss_med_mib"],
                        "minor_faults": c["cand_minflt_med"],
                    }
        return data


if __name__ == "__main__":
    if not __debug__:
        sys.exit("checks require Python without -O")
    print(json.dumps([readback(*a) for a in ARCHIVES], indent=2))
