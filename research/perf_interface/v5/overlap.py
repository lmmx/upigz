"""Check aligned 4 KiB blocks of every evaluation input at every training byte offset.

This test has no timing input. NumPy narrows the search to possible matches.
Dictionary equality compares all bytes. Every nonzero full evaluation block is
counted once per training file, even when its payload occurs at multiple offsets.
"""
from __future__ import annotations

import argparse
import gzip
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

from .inputs import guard, manifest, sha, write
from .observe import need

BLOCK = 4096
TABLE = 1 << 24
ANCHORS = (0, 1027, 2048, 3079, BLOCK-8)


def buckets(raw, start, n, stride):
    """A direct filter for exact matching. Collisions cost comparisons only."""
    z = np.zeros(n, dtype="<u8")
    for anchor in ANCHORS:
        words = np.ndarray((n,), dtype="<u8", buffer=raw, offset=start+anchor, strides=(stride,))
        z ^= words
        z *= np.uint64(0x9e3779b97f4a7c15)
        z ^= z >> 32
    return z & (TABLE-1)


def occurrences(held, train):
    candidates = np.zeros(TABLE, dtype=bool)
    # Payloads are immutable dictionary keys. Duplicate locations contribute separately.
    locations = defaultdict(Counter)
    empty = bytes(BLOCK)
    targets = {}
    for name, raw in held:
        n = len(raw)//BLOCK
        payloads = [raw[i*BLOCK:(i+1)*BLOCK] for i in range(n)]
        nonzero = np.asarray([p != empty for p in payloads], dtype=bool)
        if n:
            candidates[buckets(raw, 0, n, BLOCK)[nonzero]] = True
        for p in payloads:
            if p != empty:
                locations[p][name] += 1
        targets[name] = dict(full_blocks=n, nonzero=int(nonzero.sum()), trailing_bytes=len(raw) % BLOCK)
    result = {}
    for name, raw in train:
        matched = set()
        count = Counter()
        step = 1 << 19
        end = len(raw)-BLOCK+1
        for i in range(0, end, step):
            slots = buckets(raw, i, min(step, end-i), 1)
            for offset in np.flatnonzero(candidates[slots]):
                j = i+int(offset)
                block = raw[j:j+BLOCK]
                if block in locations and block not in matched:
                    matched.add(block)
                    count.update(locations[block])
        result[name] = {k: count[k] for k in targets}
    return dict(block_bytes=BLOCK, evaluation=targets, matches=result)


def scan(data):
    entries = manifest()
    allowed = guard(entries)

    def decode(names):
        for name in sorted(names):
            m = entries[name]
            packed = (data/m["filename"]).read_bytes()
            need(sha(packed) == m["gz_sha256"], f"wrong compressed bytes {name}")
            raw = gzip.decompress(packed)
            need(len(raw) == m["raw_bytes"] and sha(raw) == m["raw_sha256"], f"wrong content {name}")
            yield name, raw

    return occurrences(decode(entries.keys()-allowed.keys()), decode(allowed))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    need(not args.out.exists(), "refusing to overwrite a block audit")
    result = scan(args.data)
    write(args.out, result)
    for name, matches in result["matches"].items():
        print(name, {k: v for k, v in matches.items() if v})
