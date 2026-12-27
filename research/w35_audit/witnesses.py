"""Small wire witnesses. No decoder implementation. Python 3 standard library."""
import gzip
import struct
import sys
import zlib
from pathlib import Path


def pack(bits):
    return int(bits[::-1], 2).to_bytes((len(bits) + 7) // 8, "little")


def le(x, width):
    assert 0 <= x < 2**width
    return format(x, f"0{width}b")[::-1]


def member(body, out):
    return (bytes.fromhex("1f8b08000000000000ff") + body
            + struct.pack("<II", zlib.crc32(out), len(out)))


def stored(payload, final=True):
    n = len(payload)
    return struct.pack("<BHH", final, n, n ^ 65535) + payload


def dynamic(count=1, incomplete=False):
    # 257 lit/len entries, A and EOB present. Precode canonical
    # 18 -> 0, 0 -> 10, width -> 11. 65 + 1 + 138 + 52 + 1 = 257.
    width = 2 if incomplete else 1
    order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1]
    order = order[:order.index(width) + 1]
    header = "101" + le(0, 5) + le(count - 1, 5) + le(len(order) - 4, 4)
    pre = "".join(le({18: 1, 0: 2, width: 2}.get(i, 0), 3) for i in order)

    def zeros(n):
        return "0" + le(n - 11, 7)

    ll = zeros(65) + "11" + zeros(138) + zeros(52) + "11"
    # One absent distance, or two one-bit codes then only absent entries.
    dist = "10" if count == 1 else "1111" + zeros(count - 2)
    return header + pre + ll + dist + ("0001" if incomplete else "01")


def vectors():
    empty = "110" + "0" * 7
    lit = "110" + "00110110" + "0" * 7
    assert lit[8:] == empty
    assert zlib.decompress(pack(lit), -15) == b"\x06"
    assert zlib.decompress(pack(lit)[1:], -15) == b""
    yield "interior", pack(lit)
    # Non-final empty fixed then final empty fixed, genuine cursor 10.
    yield "chain", pack("0" + empty[1:] + empty)
    # Fixed code 257, distance 1. Needs external history at a chunk start.
    ref = "110" + "0000001" + "00000" + "0" * 7
    yield "needs_history", pack(ref)
    # Fixed 284 + 31 vs 285, both decoded as length 258 by zlib.
    for name, length in [("alias", "11000100" + "11111"), ("normal", "11000101")]:
        body = pack("110" + "01110001" + length + "00000" + "0" * 7)
        assert zlib.decompress(body, -15) == b"A" * 259
        yield name, body
    for count in [1, 30, 31, 32]:
        body = pack(dynamic(count))
        if count <= 30:
            assert zlib.decompress(body, -15) == b"A"
        yield f"dist{count}", body
    # Nonfinal dynamic decoy followed immediately by a final fixed block.
    nested = pack("0" + dynamic()[1:] + empty)
    assert zlib.decompress(nested, -15) == b"A"
    yield "fake_block", stored(nested)
    inner = member(pack(empty), b"")
    outer = member(stored(inner), inner)
    assert gzip.decompress(outer + inner) == inner
    yield "fake_header.gz", outer + inner
    bad = member(pack(dynamic(incomplete=True)), b"A")
    yield "incomplete.gz", bad
    # A second member raises total compressed length to 2 * 65536.
    payload = bytes(65535)
    for delta in [0, 1]:
        tail = payload[:2 * 65536 - len(bad) - 28 - len(payload) - delta]
        large = member(stored(payload, False) + stored(tail), payload + tail)
        assert gzip.decompress(large) == payload + tail
        assert len(bad + large) == 131072 - delta
        yield ("below.gz" if delta else "threshold.gz"), bad + large
    # Reach the member-aware path with an embedded decoy inside a nonfinal
    # block. The real continuation is still inside the original member.
    decoy = bytes(12) + inner
    continued = member(stored(decoy, False) + pack(empty), decoy)
    assert gzip.decompress(continued + large) == decoy + payload + tail
    assert len(continued + large) >= 131072
    yield "replan.gz", continued + large
    yield "late.gz", large + bad + inner
    # Member 2 has the correct trailer *if* window carry were permitted.
    first = member(pack("110" + "01110001" + "0" * 7), b"A")
    assert gzip.decompress(first) == b"A"
    yield "reference_only.gz", member(pack(ref), b"AAA")
    yield "reset.gz", first + member(pack(ref), b"AAA")
    yield "empty.gz", b""
    yield "bad_crc.gz", member(pack(lit), b"\x06")[:-8] + bytes(4) + struct.pack("<I", 1)


if __name__ == "__main__":
    for label, data in vectors():
        print(label, len(data), data.hex() if len(data) <= 80 else "(generated)")
        if len(sys.argv) == 2:
            (Path(sys.argv[1]) / label).write_bytes(data)
