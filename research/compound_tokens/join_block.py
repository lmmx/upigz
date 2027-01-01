"""Independent cases which end a run with a potentially joined match at the rewind threshold."""

import zlib
from screen import need


def make_joined(n, good, kind):
    """Two literal widths, upper-byte literals and an optional extra bit before the distance."""
    # 1 four-bit and 30 five-bit codes. The precode has four two-bit codes.
    # Distance 0 has length 1. The unassigned bit gives a deliberate malformed case.
    seq = [*range(27), 255, 256, 257, 265]
    widths = [4 if i == 0 else 5 if i in seq else 0 for i in range(266)]
    used = 0
    packed = 0

    def put(x, width, code=False):
        nonlocal used, packed
        need(0 <= x < 1 << width, (x, width))
        if code:
            x = int(f"{x:0{width}b}"[::-1], 2)
        packed |= x << used
        used += width

    put(5, 3)
    put(266 - 257, 5)
    put(0, 5)
    put(18 - 4, 4)
    order = (16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1)
    pre = (0, 1, 4, 5)
    for sym in order:
        put(2 if sym in pre else 0, 3)
    for width in [*widths, 1]:
        put(pre.index(width), 2, True)

    def emit(sym):
        put(0 if sym == 0 else seq.index(sym) + 1, widths[sym], True)

    end = [255, 1, 0, 26, 255, 0, 26, 1, 255]
    used += widths[0] * (n - len(end))
    for value in end:
        emit(value)
    emit(257 if kind == 0 else 265)
    if kind:
        put(kind - 1, 1)
    put(int(not good), 1)
    # Ensure that a potentially split third literal is followed by multiple fast turns.
    for value in end * 4:
        emit(value)
    emit(256)
    result = packed.to_bytes((used + 7) // 8, "little")
    if good:
        data = bytes(n - len(end)) + bytes(end) + bytes([255]) * (3, 11, 12)[kind] + bytes(end * 4)
        need(zlib.decompress(result, -15) == data, "different data")
    else:
        try:
            zlib.decompress(result, -15)
        except zlib.error as e:
            need("invalid distance code" in str(e), e)
        else:
            raise AssertionError("bad distance accepted")
    return result
