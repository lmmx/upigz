"""Verify sealed original by digest and names only. Never decode sample rows."""

import hashlib, json, subprocess, sys, tarfile, io
from pathlib import Path

ref = "b506ddfc2beadac792d9c878bc3d166d2f8fc191"
path = "i9-pay-once/20261228T102458Z.tar.gz"
base = "6e1f79a0c23e72ea34e0b40fd2d18a73cfb61a96"


def digest(b):
    """Identify the exact archived bytes without parsing their sample records."""
    return hashlib.sha256(b).hexdigest()


blob = subprocess.check_output(["git", "-C", sys.argv[1], "show", ref + ":" + path])
if digest(blob) != "dda5e078c0feb5008ea57e4e9925b7298245b72ca5182fb59efeee9be5bcdece":
    raise ValueError("archive mismatch")
with tarfile.open(fileobj=io.BytesIO(blob)) as archive:
    names = {Path(n).name for n in archive.getnames()}
    if "complete.txt" in names or not {"plan.json", "samples.jsonl", "batches.jsonl"} <= names:
        raise ValueError("unexpected manifest")
pins = {}
for f in [
    "bench/i9-pay-once.frozen",
    "bench/physical_pay_once/plan.json",
    "docs/journal/2026-12-28-i9-pay-once-registration.md",
    "research/fresh_output_pay_once/qualification/plan_frozen.json",
]:
    data = (Path(__file__).resolve().parents[2] / f).read_bytes()
    if data != subprocess.check_output(["git", "show", base + ":" + f]):
        raise ValueError(f)
    pins[f] = digest(data)
print(
    json.dumps(
        dict(
            status="INVALID (MACHINERY)",
            registration=base,
            pins=pins,
            evidence=ref,
            archive=path,
            sha256=digest(blob),
            complete_marker=False,
            compared=False,
            retry=False,
        ),
        indent=2,
    )
)
