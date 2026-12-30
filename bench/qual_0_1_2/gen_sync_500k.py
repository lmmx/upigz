"""Deterministic, library-independent RFC 1951/1952 generator for sync-500k.gz.

Produces 500,000 42-byte log lines (21,000,000 decoded bytes), each encoded as a valid
fixed-Huffman DEFLATE block with LZ77 back-references across the preceding Z_SYNC_FLUSH
empty stored block (00 00 ff ff). Byte-for-byte identical on every platform regardless of
the system zlib version.
"""

import hashlib
import struct
import sys
import zlib
from pathlib import Path

LINES = 500_000
LINE_PREFIX = b"2026-12-30T18:00:00Z seq="
LINE_SUFFIX = b" status=ok\n"
GZIP_HEADER = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"


def _rev(val: int, width: int) -> int:
    out = 0
    for _ in range(width):
        out = (out << 1) | (val & 1)
        val >>= 1
    return out


# RFC 1951 §3.2.6 fixed Huffman codes (reversed for LSB-first bit packing)
_LIT8 = tuple(_rev(48 + b, 8) for b in range(144))
# Fixed length code 270 (base 23, 2 extra bits -> len 25: extra = 2), dist code 10 (base 33, 4 extra -> dist 42: extra = 9)
_MATCH_PREFIX = (_rev(270 - 256, 7)) | (2 << 7) | (_rev(10, 5) << 9) | (9 << 14)  # 18 bits total
# Fixed length code 265 (base 11, 1 extra bit -> len 11: extra = 0), dist code 10 (extra = 9)
_MATCH_SUFFIX = (_rev(265 - 256, 7)) | (0 << 7) | (_rev(10, 5) << 8) | (9 << 13)  # 17 bits total
# Precompute 3-bit BFINAL=0,BTYPE=01 + 18-bit match_prefix = 21 bits
_LINE_HEAD = 0b010 | (_MATCH_PREFIX << 3)
# Precompute 17-bit match_suffix + 7-bit EOB(0) + 3-bit BFINAL=0,BTYPE=00 = 27 bits
# Total bits per line = 21 + 48 (6 ASCII digits) + 27 = 96 bits = 12 bytes exactly.
_LINE_TAIL_SHIFT = 21 + 48
_DIGIT_LIT = tuple(_LIT8[ord("0") + d] for d in range(10))


def _encode_first_line(line0: bytes) -> bytes:
    bits = 0b010  # BFINAL=0, BTYPE=01 (fixed Huffman)
    nbits = 3
    for b in line0:
        bits |= _LIT8[b] << nbits
        nbits += 8
    nbits += 7  # EOB (256 -> 7 zero bits)
    nbits += 3  # BFINAL=0, BTYPE=00 (empty stored block header)
    nbytes = (nbits + 7) // 8
    return bits.to_bytes(nbytes, "little") + b"\x00\x00\xff\xff"


def generate(dest: Path) -> tuple[int, str, int, str]:
    """Write deterministic sync-500k.gz to dest and return (gz_len, gz_sha, raw_len, raw_sha)."""
    out = bytearray()
    out.extend(GZIP_HEADER)

    line0 = LINE_PREFIX + b"000000" + LINE_SUFFIX
    out.extend(_encode_first_line(line0))

    crc = zlib.crc32(line0)
    raw_hash = hashlib.sha256(line0)
    raw_len = len(line0)

    # Precompute 3-digit (000..999) 24-bit chunks for fast line assembly.
    tri = [0] * 1000
    tri_bytes = [b""] * 1000
    for n in range(1000):
        d0, r = divmod(n, 100)
        d1, d2 = divmod(r, 10)
        tri[n] = _DIGIT_LIT[d0] | (_DIGIT_LIT[d1] << 8) | (_DIGIT_LIT[d2] << 16)
        tri_bytes[n] = f"{n:03d}".encode("ascii")

    tail_shifted = _MATCH_SUFFIX << _LINE_TAIL_SHIFT
    sync_bytes = b"\x00\x00\xff\xff"
    to_bytes = int.to_bytes

    # Build in 1,000-line batches to keep memory small and speed high (~0.5 s in pure Python).
    for hi in range(LINES // 1000):
        hi_bits = _LINE_HEAD | (tri[hi] << 21) | tail_shifted
        hi_prefix = LINE_PREFIX + tri_bytes[hi]
        start_lo = 1 if hi == 0 else 0
        raw_chunk = bytearray()
        for lo in range(start_lo, 1000):
            word = hi_bits | (tri[lo] << 45)
            out.extend(to_bytes(word, 12, "little"))
            out.extend(sync_bytes)
            raw_chunk.extend(hi_prefix)
            raw_chunk.extend(tri_bytes[lo])
            raw_chunk.extend(LINE_SUFFIX)
        crc = zlib.crc32(raw_chunk, crc)
        raw_hash.update(raw_chunk)
        raw_len += len(raw_chunk)

    # Final empty fixed-Huffman block (BFINAL=1, BTYPE=01, EOB=0000000 -> 10 bits = 0x03, 0x00)
    out.extend(b"\x03\x00")
    out.extend(struct.pack("<II", crc & 0xFFFFFFFF, raw_len & 0xFFFFFFFF))

    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(out)
    gz_sha = hashlib.sha256(out).hexdigest()
    return len(out), gz_sha, raw_len, raw_hash.hexdigest()


if __name__ == "__main__":
    target = Path(sys.argv[1])
    gz_len, gz_sha, raw_len, raw_sha = generate(target)
    print(f"{gz_len} {gz_sha} {raw_len} {raw_sha}")
