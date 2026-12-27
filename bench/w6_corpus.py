#!/usr/bin/env python3
"""The three corpora with stored blocks that W6's registration adds, made here from fixed seeds.

  python3 bench/w6_corpus.py make DIR      DIR holds wd-64.json.gz (bench/qual_corpus.py fetch DIR)

Nothing is downloaded: the noise is Python's seeded generator, the text is the pinned wd-64, and GNU
gzip -6 compresses it, as it does wd-64 itself. Every file is checked by its size and SHA-256,
compressed and decoded, so another gzip or Python that gave other bytes is refused, not measured.

- `stored-6`: 6 MiB of noise in stored blocks. The bytes of W6's held-out `val2-stored-6`.
- `mixed-6`: 3 MiB of noise in stored blocks, then 3 MiB of JSON lines. The bytes of W6's held-out
  `val2-mixed-stored-dyn-6`.
- `inter-96`: noise and Wikidata by turns, 4 and 8 MiB, eight times, through gzip -6. New here.
"""

import gzip
import hashlib
import os
import random
import subprocess
import sys

# key: (file, compressed bytes, compressed SHA-256, decoded bytes, decoded SHA-256)
CORPORA = {
    "stored-6": ("stored-6.gz", 6291959, "a9244d90e8ceebd40a828cf50f0738916e4fe65b0528b447767f2d7ccbc3d322", 6291456, "3fa13399e43fdae5be1e34debe3020d009bc2cec80a7b5314672e40259515dc7"),
    "mixed-6": ("mixed-6.gz", 3734044, "de8e409590a9672f0b79553b869b8f70cd5003837915022dea61a2955aceb837", 6291456, "1ce92ffdd7918a3e3a1b9559b7a50ab167f2614929566733948ec50912375e38"),
    "inter-96": ("inter-96.gz", 43727436, "19e71d3a9bc8ab2793820a7cef021a1e152df34cc92a9d64ffd9b7e79daafbab", 100653363, "c0f77575bbc79982dd46510407d0354c04f6b41f696942cb2186b722695be6c4"),
}  # fmt: skip
MIB = 1 << 20
HEADER = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"


def noise(seed, n):
    return random.Random(seed).randbytes(n)


def json_lines(seed, n, tag):
    """W6's held-out generator (research/perf_interface/scripts/build_v2_validation_corpora.py,
    `make_jsonl`, at 08209bd1), so that the bytes are its bytes."""
    rng = random.Random(seed)
    nouns = ["sensor", "gateway", "relay", "worker", "ledger", "cache", "broker", "router", "queue", "index"]
    regions = ["eu-west-2", "eu-central-1", "us-east-1", "ap-northeast-1", "uk-south"]
    states = ["ok", "warn", "retry", "drain", "idle", "sync"]
    out, size, i = [], 0, 0
    while size < n:
        line = (
            f'{{"id":"{tag}-{i:07d}","ts":{1766000000 + i * 3},'
            f'"node":"{rng.choice(nouns)}-{rng.randint(10, 99)}",'
            f'"region":"{rng.choice(regions)}","state":"{rng.choice(states)}",'
            f'"lat_us":{rng.randint(120, 48500)},"bytes":{rng.randint(64, 65535)},'
            f'"tags":["v2","{rng.choice(nouns)}","shard-{rng.randint(0, 15)}"],'
            f'"digest":"{rng.getrandbits(64):016x}"}}\n'
        ).encode()
        out.append(line)
        size += len(line)
        i += 1
    return b"".join(out)[:n]


def gzip6(raw):
    return subprocess.run(["gzip", "-6", "-n"], input=raw, check=True, capture_output=True).stdout


def stored(raw, last):
    out = bytearray()
    for at in range(0, len(raw), 65535):
        part = raw[at : at + 65535]
        out.append(int(last and at + 65535 >= len(raw)))
        out += len(part).to_bytes(2, "little") + (len(part) ^ 0xFFFF).to_bytes(2, "little") + part
    return bytes(out)


def member(deflate, raw):
    crc = gzip.zlib.crc32(raw)
    return HEADER + deflate + crc.to_bytes(4, "little") + len(raw).to_bytes(4, "little")


def build(key, d):
    """(compressed, decoded)"""
    if key == "stored-6":
        raw = noise(2026122704, 6 * MIB)
        return member(stored(raw, True), raw), raw
    if key == "mixed-6":
        a, b = noise(2026122705, 3 * MIB), json_lines(2026122706, 3 * MIB, "mixdy")
        return member(stored(a, False) + gzip6(b)[10:-8], a + b), a + b
    rng = random.Random(9)
    with gzip.open(os.path.join(d, "wd-64.json.gz")) as f:
        text = f.read()
    raw = b"".join(rng.randbytes(4 * MIB) + text[i * 8 * MIB : (i + 1) * 8 * MIB] for i in range(8))
    return gzip6(raw), raw


def sha(b):
    return hashlib.sha256(b).hexdigest()


def main():
    if len(sys.argv) != 3 or sys.argv[1] != "make":
        sys.exit(__doc__)
    d = sys.argv[2]
    for key, (file, n, digest, raw_n, raw_digest) in CORPORA.items():
        path = os.path.join(d, file)
        if os.path.exists(path):
            with open(path, "rb") as f:
                if sha(f.read()) == digest:
                    print(f"{key}: already made")
                    continue
        gz, raw = build(key, d)
        got = (len(gz), sha(gz), len(raw), sha(raw))
        if got != (n, digest, raw_n, raw_digest) or gzip.decompress(gz) != raw:
            sys.exit(f"{key}: made {got}, not {(n, digest, raw_n, raw_digest)}")
        with open(path + ".part", "wb") as f:
            f.write(gz)
        os.replace(path + ".part", path)
        print(f"{key}: made")


if __name__ == "__main__":
    main()
