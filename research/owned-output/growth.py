"""Capacity guard. Two large incompletely hinted members, then a compressible tail."""
import hashlib
import json
import subprocess
from pathlib import Path

root = Path("target/owned")
raw = (root / "wd96").read_bytes()
gz = (root / "wd96.gz").read_bytes()
tail = bytes(65 << 20)
packed = gz * 2 + subprocess.check_output(["gzip", "-6", "-n", "-c"], input=tail)
decoded = raw * 2 + tail
(root / "growth.gz").write_bytes(packed)
(root / "growth").write_bytes(decoded)
manifest = [len(decoded), hashlib.sha256(decoded).hexdigest(),
            len(packed), hashlib.sha256(packed).hexdigest(), [len(raw), len(raw), len(tail)]]
(root / "growth.json").write_text(json.dumps(manifest) + "\n")
