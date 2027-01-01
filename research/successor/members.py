"""Construct gzip members with known pairs, packet boundaries and damaged tails."""

import gzip
from hashlib import sha256
import json
from pathlib import Path
from struct import pack
import sys
import zlib


def canonical(lengths):
    """Return (reversed code, width) in symbol order for a complete tree."""
    table = [None] * len(lengths)
    code = 0
    for width in range(1, max(lengths) + 1):
        code <<= 1
        for i, n in enumerate(lengths):
            if width == n:
                assert code < 1 << width
                table[i] = (int(f"{code:0{width}b}"[::-1], 2), width)
                code += 1
    assert code == 1 << max(lengths)
    return table


fixed = canonical([8] * 144 + [9] * 112 + [7] * 24 + [8] * 8)
cl_order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]
cl = [4] * 16 + [0] * 3
cl_codes = canonical(cl)
distances = {1: (0, 0, 0), 2: (1, 0, 0), 64: (11, 15, 4), 32768: (29, 8191, 13)}
dist = [2 if i in {0, 1, 11, 29} else 0 for i in range(30)]
dist_codes = canonical(dist)
lengths = {3: (257, 0, 0), 64: (276, 5, 3), 258: (285, 0, 0)}


class Member:
    """Emit a gzip bitstream alongside its output oracle."""

    def __init__(self):
        self.raw = bytearray()
        self.data = bytearray.fromhex("1f8b08000000000000ff")
        self.valid_history = True
        self.bits = 0
        self.n = 0

    def add(self, value, n):
        """Append n bits least significant first."""
        assert 0 <= value < (1 << n)
        self.bits |= value << self.n
        self.n += n
        while self.n >= 8:
            self.data.append(self.bits & 255)
            self.n -= 8
            self.bits >>= 8

    def finish(self):
        """Terminate the last byte and append the gzip trailer."""
        self.add(0, -self.n % 8)
        return bytes(self.data) + pack("<II", zlib.crc32(self.raw), len(self.raw))

    def seed(self):
        """One non-final stored block gives every distance a valid origin."""
        self.add(0, 8)
        self.data.extend(pack("<HH", 32768, 32767))
        self.raw.extend(bytes((i ^ (i >> 8)) & 255 for i in range(32768)))
        self.data.extend(self.raw)

    def align(self, target):
        """Move the next dynamic block's first code to a specific bit position."""
        # A fixed block adds 10+9k bits, this dynamic header 3+14+57+316*4.
        k = (target - self.n - 10 - 1338) % 8
        self.add(2, 3)
        for _ in range(k):
            self.add(*fixed[144])
            self.raw.append(144)
        self.add(*fixed[256])

    def dynamic(self, first, d, second, e, final):
        """Write all code lengths literally, with explicit short codes for two bytes."""
        ll = [0] * 286
        ll[first], ll[second] = d, e
        for sym in (256, 257, 276, 285):
            ll[sym] = 4
        free = 128 - sum(1 << (7 - n) for n in ll if n)
        for i in range(256):
            if not ll[i] and free:
                ll[i] = 7
                free -= 1
        self.table = canonical(ll)
        self.add(4 + int(final), 3)
        self.add(29, 5)
        self.add(29, 5)
        self.add(15, 4)
        for i in cl_order:
            self.add(cl[i], 3)
        for n in ll + dist:
            self.add(*cl_codes[n])

    def match(self, length, distance):
        """Emit a match and perform its ordered expansion in the oracle."""
        code, extra, n = lengths[length]
        self.add(*self.table[code])
        self.add(extra, n)
        code, extra, n = distances[distance]
        self.add(*dist_codes[code])
        self.add(extra, n)
        if len(self.raw) >= distance:
            start = len(self.raw) - distance
            prefix = self.raw[start : start + min(distance, length)]
            self.raw.extend((prefix * ((length + distance - 1) // distance))[:length])
        else:
            assert not self.valid_history


def matrix():
    """Cover each supported first width, second byte and start offset."""
    m = Member()
    m.seed()
    visited = set()
    for d in (4, 5, 6):
        for b in range(256):
            a = b ^ 0xFF
            for offset in range(8):
                m.align(offset)
                m.dynamic(a, d, b, 11 - d, (d, b, offset) == (6, 255, 7))
                assert m.n == offset
                visited.add((d, b, m.n))
                # Eight short runs, the 16-byte refusal boundary, then a literal tail.
                for run, length, distance in (
                    (6, 3, 1),
                    (2, 64, 64),
                    (15, 258, 32768),
                    (0, 258, 2),
                    (3, 3, 64),
                    (1, 64, 2),
                    (12, 3, 2),
                    (5, 258, 64),
                    (16, 258, 32768),
                    (0, 3, 1),
                ):
                    for i in range(run):
                        sym = (a, b)[i % 2]
                        m.add(*m.table[sym])
                        m.raw.append(sym)
                    m.match(length, distance)
                m.add(*m.table[a])
                m.add(*m.table[b])
                m.raw.extend((a, b))
                m.add(*m.table[256])
    assert len(visited) == 6144
    return m.finish(), bytes(m.raw)


def long_run():
    """Cross the 23-bit literal-only escape and many 64 KiB reservations."""
    m = Member()
    m.dynamic(0, 4, 255, 4, True)
    n = (1 << 22) + 113
    value = m.table[0][0] | (m.table[255][0] << 4)
    m.add(value, 8)
    m.data.extend(bytes([((value << m.n) & 255) | m.bits]) * (n - 1))
    m.raw.extend(bytes([0, 255]) * n)
    m.match(258, 2)
    m.add(*m.table[256])
    return m.finish(), bytes(m.raw)


def damaged_tail(history):
    """Create an invalid late block type or an absent match origin."""
    m = Member()
    m.dynamic(0, 5, 255, 6, not history)
    for sym in (0, 255) * 3:
        m.add(*m.table[sym])
        m.raw.append(sym)
    m.valid_history = history
    m.match(64, 2 if history else 32768)
    m.add(*m.table[256])
    if history:
        m.add(7, 3)  # BTYPE=3 after a complete joined block
    return m.finish()


def generate(dest):
    """Cross-check the oracle with gzip, then record every file digest."""
    full, raw = matrix()
    long, expected = long_run()
    records = {}
    for name, compressed, reference in (
        ("matrix", full, raw),
        ("long", long, expected),
        ("both", long + full, expected + raw),
        ("crc", full[:-8] + bytes([full[-8] ^ 1]) + full[-7:], None),
        ("size", full[:-4] + pack("<I", len(raw) - 1), None),
        ("trailer", full[:-1], None),
        ("block", damaged_tail(True), None),
        ("history", damaged_tail(False), None),
        ("reset", full + damaged_tail(False), None),
        ("header", long + full[:32838], None),
    ):
        try:
            decoded = gzip.decompress(compressed)
        except (gzip.BadGzipFile, zlib.error, EOFError):
            assert reference is None
        else:
            assert reference is not None and decoded == reference
        record = {}
        for ext, payload in (("gz", compressed), ("raw", reference)):
            if payload is not None:
                (dest / f"{name}.{ext}").write_bytes(payload)
                record[ext] = [len(payload), sha256(payload).hexdigest()]
        records[name] = record
    print(json.dumps(records, indent=2))


if __name__ == "__main__":
    assert __debug__
    generate(Path(sys.argv[1]))
