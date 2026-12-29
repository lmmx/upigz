#!/usr/bin/env python3
"""Deterministic multi-member corpora for the pay-once fresh-output qualification.

  python3 bench/pay_once_corpus.py make DIR    DIR holds wd-64.json.gz (bench/qual_corpus.py fetch DIR)
  python3 bench/pay_once_corpus.py check DIR   verify existing files only

Nothing is downloaded: all three files are derived from the pinned `wd-64.json.gz` using Python's
stdlib `gzip.compress(..., compresslevel=6, mtime=0)` with the gzip OS header byte pinned to `3`
(Unix). Every file is checked by its exact compressed and decoded size and SHA-256, so any version
mismatch is refused rather than measured.

- `mm-lead2b-wd64`: 2-byte member (`[\\n`) followed by the verbatim `wd-64.json.gz` member.
- `mm-10x-wd`: 10 equal-slice members (9 x 6,709,893 B + 6,709,894 B) covering decoded `wd-64`.
- `mm-bgzf-64k`: 128 x 65,536-byte members covering the first 8 MiB of decoded `wd-64`.
"""

import gzip
import hashlib
import os
import sys

# key: (filename, gz_bytes, gz_sha256, raw_bytes, raw_sha256)
CORPORA = {
    "mm-lead2b-wd64": (
        "mm-lead2b-wd64.gz",
        10152918,
        "34d0987bd5b5034d68d547e8a2378d68f9c85432e95c709838ed4eeda2b9417c",
        67098933,
        "f5cf913cfa686fda1388338fe746f3f02729d6e59f3d52cf650be4c28be02eae",
    ),
    "mm-10x-wd": (
        "mm-10x-wd.gz",
        10198522,
        "f03997a2b5e61556297708676bb52105537ea01326b9639437b6ad682457d2ff",
        67098931,
        "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
    ),
    "mm-bgzf-64k": (
        "mm-bgzf-64k.gz",
        1204591,
        "d2fbbd0651b22fc255f195e2270c7b2da8d58407c7162cee6956ce4ae59a8200",
        8388608,
        "46ad35368b969e71e32176d80cc09746f3b1ba49a6aa1115386106895248e3c4",
    ),
}

WD64_FILE = "wd-64.json.gz"
WD64_GZ_SHA256 = "6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b"


def digest(f):
    n, h = 0, hashlib.sha256()
    for b in iter(lambda: f.read(1 << 20), b""):
        n += len(b)
        h.update(b)
    return n, h.hexdigest()


def problem(path, pins):
    """Why `path` does not match `pins`, or None."""
    if not os.path.isfile(path):
        return "missing"
    with open(path, "rb") as f:
        got = digest(f)
    if got != pins[1:3]:
        return f"compressed {got[0]} bytes, sha256 {got[1]}; pinned {pins[1]}, {pins[2]}"
    with gzip.open(path) as f:
        got = digest(f)
    if got != pins[3:5]:
        return f"decoded {got[0]} bytes, sha256 {got[1]}; pinned {pins[3]}, {pins[4]}"
    return None


def gzip_unix6(data):
    """Deterministic gzip level 6, mtime=0, OS=3 (Unix)."""
    b = bytearray(gzip.compress(data, compresslevel=6, mtime=0))
    b[9] = 3
    return bytes(b)


def build_all(wd64_gz):
    wd64_raw = gzip.decompress(wd64_gz)
    step = len(wd64_raw) // 10
    yield "mm-lead2b-wd64", gzip_unix6(b"[\n") + wd64_gz
    yield (
        "mm-10x-wd",
        b"".join(
            gzip_unix6(wd64_raw[i * step : (i + 1) * step if i < 9 else len(wd64_raw)])
            for i in range(10)
        ),
    )
    yield (
        "mm-bgzf-64k",
        b"".join(gzip_unix6(wd64_raw[i * 65536 : (i + 1) * 65536]) for i in range(128)),
    )


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "check"):
        sys.exit(__doc__)
    cmd, d = sys.argv[1], sys.argv[2]
    if cmd == "check":
        bad = [
            f"{k}: {why}"
            for k, pins in CORPORA.items()
            if (why := problem(os.path.join(d, pins[0]), pins))
        ]
        if bad:
            sys.exit("bench/pay_once_corpus.py: " + "; ".join(bad))
        return

    need = [k for k, pins in CORPORA.items() if problem(os.path.join(d, pins[0]), pins)]
    if not need:
        return
    wd64_path = os.path.join(d, WD64_FILE)
    if not os.path.isfile(wd64_path):
        sys.exit(f"bench/pay_once_corpus.py: missing {wd64_path}")
    with open(wd64_path, "rb") as f:
        wd64_gz = f.read()
    got_sha = hashlib.sha256(wd64_gz).hexdigest()
    if got_sha != WD64_GZ_SHA256:
        sys.exit(
            f"bench/pay_once_corpus.py: {WD64_FILE} sha256 {got_sha} != pinned {WD64_GZ_SHA256}"
        )

    for k, data in build_all(wd64_gz):
        if k not in need:
            continue
        pins = CORPORA[k]
        out = os.path.join(d, pins[0])
        tmp = out + ".tmp"
        with open(tmp, "wb") as f:
            f.write(data)
        why = problem(tmp, pins)
        if why:
            os.remove(tmp)
            sys.exit(f"bench/pay_once_corpus.py: generated {k} failed verification: {why}")
        os.replace(tmp, out)
        print(f"made {out} ({pins[1]} bytes)")


if __name__ == "__main__":
    main()
