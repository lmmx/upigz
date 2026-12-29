"""Construct every (length, distance) pair once. Correctness only, no timings."""

import concurrent.futures as futures
import gzip
import hashlib
import json
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import zlib

EXE = Path("target/release/fresh_next")
CUTS = Path("target/release/cuts")
WINDOW = 32768
GROUP = 512
PREFIX = 8 * 16384
LENGTH = [
    3,
    4,
    5,
    6,
    7,
    8,
    9,
    10,
    11,
    13,
    15,
    17,
    19,
    23,
    27,
    31,
    35,
    43,
    51,
    59,
    67,
    83,
    99,
    115,
    131,
    163,
    195,
    227,
    258,
]
DIST = [
    1,
    2,
    3,
    4,
    5,
    7,
    9,
    13,
    17,
    25,
    33,
    49,
    65,
    97,
    129,
    193,
    257,
    385,
    513,
    769,
    1025,
    1537,
    2049,
    3073,
    4097,
    6145,
    8193,
    12289,
    16385,
    24577,
]


def require(condition, text):
    """Reject a failed check even under optimized Python."""
    if not condition:
        raise ValueError(text)


def sha(b):
    """Return the SHA-256 of one immutable input."""
    return hashlib.sha256(b).hexdigest()


def rev(v, n):
    """Reverse a fixed-width integer for the bit writer."""
    return int(f"{v:0{n}b}"[::-1], 2)


def fixed(x):
    """Encode a fixed literal, length or end-of-block symbol."""
    if x <= 143:
        return rev(0x30 + x, 8), 8
    if x <= 255:
        return rev(0x190 + x - 144, 9), 9
    if x <= 279:
        return rev(x - 256, 7), 7
    return rev(0xC0 + x - 280, 8), 8


def codes(length):
    """Precompute every length or distance and its extra bits."""
    # RFC 1951 3.2.5. The Huffman code is MSB first, extra bits LSB first.
    base, end = (LENGTH, 259) if length else (DIST, 32769)
    table = [None] * end
    for i, lo in enumerate(base):
        hi = base[i + 1] if i + 1 < len(base) else end
        v, size = fixed(257 + i) if length else (rev(i, 5), 5)
        extra = (hi - lo - 1).bit_length()
        for k in range(lo, hi):
            table[k] = (v | ((k - lo) << size), size + extra)
    return table


LC, DC = codes(True), codes(False)
LITERALS = [fixed(i) for i in range(256)]


class Writer:
    """Append low-order bits and align stored blocks."""

    def __init__(self):
        self.data = bytearray()
        self.word = self.used = 0

    def put(self, v, n):
        """Append the next n bits of v."""
        self.word |= v << self.used
        self.used += n
        while self.used >= 8:
            self.data.append(self.word & 255)
            self.word >>= 8
            self.used -= 8

    def stored(self, raw):
        """Emit a nonfinal stored block."""
        self.put(0, 3)
        self.put(0, -self.used % 8)
        self.data.extend(struct.pack("<HH", len(raw), 65535 - len(raw)))
        self.data.extend(raw)


def distance(i):
    """Permute all 32,768 valid distances."""
    return (12347 * i) % WINDOW + 1


def length(d, j):
    """Permute all 256 valid lengths for the current distance."""
    return 3 + (157 * j + 17 * d) % 256


def make(group):
    """Build a gzip stream and its independent plaintext."""
    rng = random.Random(371213 + group)
    raw = bytearray()
    w = Writer()

    def store(n):
        s = rng.randbytes(n)
        w.stored(s)
        raw.extend(s)

    # Several legal early splits ensure all test matches reach the suffix.
    for _ in range(8):
        store(16384)
    for i in range(GROUP * group, GROUP * (group + 1)):
        if i % 4 == 0:
            if i % GROUP:
                w.put(*fixed(256))
            for n in (43, 91, 67):
                store(n)
            w.put(3 if i % GROUP == GROUP - 4 else 2, 3)
        d = distance(i)
        dc, dbits = DC[d]
        for j in range(256):
            n = length(d, j)
            # Vary the offset and literal count immediately before each copy.
            for k in range((i + j) % 3):
                v = (37 * i + 73 * j + 131 * k) & 255
                w.put(*LITERALS[v])
                raw.append(v)
            lc, lbits = LC[n]
            w.put(lc | (dc << lbits), lbits + dbits)
            pos = len(raw) - d
            if d >= n:
                raw.extend(raw[pos : pos + n])
            else:
                raw.extend((raw[pos:] * ((n + d - 1) // d))[:n])
    w.put(*fixed(256))
    w.put(0, -w.used % 8)
    header = bytes.fromhex("1f8b08000000000000ff")
    gz = header + w.data + struct.pack("<II", zlib.crc32(raw), len(raw))
    require(gzip.decompress(gz) == raw, "independent gzip oracle")
    return gz, raw


def case(g):
    """Exercise both thread counts and deterministic cuts."""
    gz, raw = make(g)
    row = dict(
        group=g, size=len(raw), compressed=len(gz), sha256=sha(raw), gz_sha256=sha(gz), calls=[]
    )
    with tempfile.TemporaryDirectory() as tmp:
        file, ref = Path(tmp) / "case.gz", Path(tmp) / "truth"
        file.write_bytes(gz)
        ref.write_bytes(raw)
        cb = (16, 32, 64)[g % 3]
        for t in (10, 20):
            descriptor = f"next:{t}:{cb}"
            p = subprocess.check_output([EXE, file, descriptor, ref, str(len(raw))], timeout=90)
            x = json.loads(p)
            row["calls"].append(
                {
                    k: x[k]
                    for k in (
                        "arm",
                        "n",
                        "path",
                        "front",
                        "chunks",
                        "eff",
                        "spills",
                        "members",
                        "fp",
                        "parity",
                        "payload",
                        "largest",
                    )
                }
            )
        row["cut"] = json.loads(
            subprocess.check_output([CUTS, file, "next", str(cb), ref, str(len(raw))], timeout=90)
        )
    validate(row)
    return row


def validate(r):
    """Recompute the size and check every pair reached the suffix."""
    g = r["group"]
    cb = (16, 32, 64)[g % 3]
    expected = PREFIX + 201 * (GROUP // 4) + sum(range(3, 259)) * GROUP
    expected += sum((g * GROUP + i) % 3 + 255 for i in range(GROUP))
    require(r["size"] == expected, "output size")
    require(r["cut"]["bytes"] == expected and r["cut"]["chunks"] > 1, "cut")
    for t, x in zip((10, 20), r["calls"], strict=True):
        require(x["parity"] is True and x["n"] == expected, "parity")
        require(
            x["path"] == "single_scope_pay_once" and x["members"] == 1 and x["chunks"] > 1, "path"
        )
        require(x["arm"] == f"next:{t}:{cb}" and x["eff"] == cb * 1024, "descriptor")
        require(0 < x["front"] <= PREFIX and x["payload"] > 0, f"not all pairs in suffix {g} {x}")


def verify(d):
    """Audit coverage, caller descriptors and observed boundaries."""
    rows = [json.loads(x) for x in (d / "checks.jsonl").read_text().splitlines()]
    require([r["group"] for r in rows] == list(range(WINDOW // GROUP)), "coverage")
    require(sorted(map(distance, range(WINDOW))) == list(range(1, WINDOW + 1)), "distance coverage")
    for m in range(256):
        require(sorted(length(m, j) for j in range(256)) == list(range(3, 259)), "length coverage")
    for r in rows:
        validate(r)
    calls = [c for r in rows for c in r["calls"]]
    return dict(
        streams=len(rows),
        pairs_per_thread_count=WINDOW * 256,
        threads=[10, 20],
        generated_bytes=sum(r["size"] for r in rows),
        match_bytes=WINDOW * sum(range(3, 259)),
        verified_cuts=sum(r["cut"]["chunks"] for r in rows),
        calls=len(calls),
        direct_limit=PREFIX,
        largest_direct=max(x["front"] for x in calls),
        min_chunks=min(x["chunks"] for x in calls),
        max_chunks=max(x["chunks"] for x in calls),
        spills=sum(x["spills"] for x in calls),
        false_starts=sum(x["fp"] for x in calls),
    )


def run(d):
    """Produce standalone reproduction and parity receipts."""
    d.mkdir()
    pins = {str(p): sha(p.read_bytes()) for p in (EXE, CUTS)}
    (d / "meta.json").write_text(
        json.dumps(
            dict(binaries=pins, python=sys.version, zlib=zlib.ZLIB_RUNTIME_VERSION, seed=371213),
            indent=2,
        )
        + "\n"
    )
    with (d / "checks.jsonl").open("x") as f, futures.ProcessPoolExecutor(3) as pool:
        for r in pool.map(case, range(WINDOW // GROUP)):
            print(json.dumps(r), file=f, flush=True)
    require(pins == {str(p): sha(p.read_bytes()) for p in (EXE, CUTS)}, "build drift")
    (d / "summary.json").write_text(json.dumps(verify(d), indent=2) + "\n")


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    if len(sys.argv) == 2:
        run(folder)
    else:
        require(sys.argv[2:] == ["--verify"], "arguments")
    print(json.dumps(verify(folder), indent=2))
