"""Retrieve Git blobs by object id. Reject a second member, trailing data or any drift."""

import hashlib
import json
import subprocess
import sys
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "target/data"
PINS = json.loads((HERE / "inputs.json").read_text())


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def check(path, pin):
    require(path.stat().st_size == pin["gz_bytes"] and sha(path) == pin["gz_sha256"], str(path))
    decoder = zlib.decompressobj(31)
    h = hashlib.sha256()
    n = 0
    with path.open("rb") as f:
        while block := f.read(1 << 16):
            raw = decoder.decompress(block)
            n += len(raw)
            h.update(raw)
    require(
        decoder.eof and not decoder.unused_data and not decoder.unconsumed_tail,
        "expected one member",
    )
    require(n == pin["raw_bytes"] and h.hexdigest() == pin["raw_sha256"], "reference mismatch")


def prepare(fetch):
    DATA.mkdir(parents=True, exist_ok=True)
    for name, pin in PINS.items():
        path = DATA / pin["file"]
        if fetch and not path.exists():
            ref = pin["commit"]
            git = ["git", "-C", str(HERE.parents[1])]
            if subprocess.run([*git, "cat-file", "-e", ref], stderr=subprocess.DEVNULL).returncode:
                subprocess.run([*git, "fetch", "origin", ref], check=True)
            tmp = path.with_suffix(".part")
            with tmp.open("wb") as f:
                subprocess.run([*git, "show", ref + ":" + pin["file"]], stdout=f, check=True)
            check(tmp, pin)
            tmp.replace(path)
        check(path, pin)
        print(name, pin["gz_sha256"], pin["raw_sha256"])


if __name__ == "__main__":
    prepare(sys.argv[1:] == ["fetch"])
