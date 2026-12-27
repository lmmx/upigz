#!/usr/bin/env python3
"""`wd-16`: the first 16 MiB of the pinned wd-64, compressed by GNU gzip -6 as wd-64 is.

  python3 bench/m3a_corpus.py make DIR      DIR holds wd-64.json.gz (bench/qual_corpus.py fetch DIR)

It is checked by its size and SHA-256, compressed and decoded, so a gzip that made other bytes is
refused, not measured.
"""

import gzip
import hashlib
import os
import subprocess
import sys

FILE = "wd-16.json.gz"
RAW = 16 << 20
GZ_BYTES, GZ_SHA256 = 2412709, "64cd6e9957e5978cb285a25c91d4c61c76e1cdf234611936ed1e6e195e6cdc2d"
RAW_SHA256 = "d34829066b535e247158a9c1fbcfc5b1fc75603be222b3d8d47fb60a0b1fd0f5"


def sha(b):
    return hashlib.sha256(b).hexdigest()


def main():
    if len(sys.argv) != 3 or sys.argv[1] != "make":
        sys.exit(__doc__)
    path = os.path.join(sys.argv[2], FILE)
    if os.path.exists(path):
        with open(path, "rb") as f:
            if sha(f.read()) == GZ_SHA256:
                print("wd-16: already made")
                return
    with gzip.open(os.path.join(sys.argv[2], "wd-64.json.gz")) as f:
        raw = f.read(RAW)
    gz = subprocess.run(["gzip", "-6", "-n"], input=raw, check=True, capture_output=True).stdout
    got = (len(gz), sha(gz), len(raw), sha(raw))
    if got != (GZ_BYTES, GZ_SHA256, RAW, RAW_SHA256):
        sys.exit(f"wd-16: made {got}, not {(GZ_BYTES, GZ_SHA256, RAW, RAW_SHA256)}")
    with open(path + ".part", "wb") as f:
        f.write(gz)
    os.replace(path + ".part", path)
    print("wd-16: made")


if __name__ == "__main__":
    main()
