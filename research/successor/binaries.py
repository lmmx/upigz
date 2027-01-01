"""Check original executable digests and independently reproducible executable text."""

from pathlib import Path
import hashlib
import sys
import subprocess
import json
from tempfile import TemporaryDirectory

data = Path(__file__).resolve().parent / "data"


def binaries():
    """Map archived roles to exact original hashes, requiring equality across experiments."""
    pins = {}
    for file in ("root", "packet", "combo", "confirm", "emit", "samples"):
        header = json.loads((data / (file + ".jsonl")).read_text().splitlines()[0])
        for name, sha in header["hashes"].items():
            label = ("guard/" if file == "samples" else "bin/") + name
            assert pins.setdefault(label, sha) == sha
    assert len(pins) == 15
    return pins


def digest(path):
    """Identify a binary or an extracted text section."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def extract(root, role, guard):
    """Use objcopy to extract only the loaded .text section."""
    folder, name = role.split("/")
    f = root / (guard if folder == "guard" else folder) / name
    with TemporaryDirectory() as tmp:
        out = Path(tmp) / "text"
        subprocess.run(["objcopy", "-O", "binary", "--only-section=.text", f, out], check=True)
        return {"sha256": digest(f), "text_sha256": digest(out), "text_bytes": out.stat().st_size}


if __name__ == "__main__":
    assert __debug__
    s = Path(sys.argv[1])
    original = sys.argv[2:] == ["original"]
    guard = "guard" if original or len(sys.argv) == 2 else sys.argv[2]
    table = {}
    for role, sha in sorted(binaries().items()):
        row = extract(s, role, guard)
        if original:
            assert sha == row["sha256"]
        table[role] = row
    if original:
        print(json.dumps(table, indent=2))
    else:
        pins = json.loads((data / "binaries.json").read_text())
        assert set(pins) == set(table)
        for role, sha in binaries().items():
            assert pins[role]["sha256"] == sha
            for field in ("text_sha256", "text_bytes"):
                assert table[role][field] == pins[role][field], role
        print(f"All {len(table)} .text sections matched.")
