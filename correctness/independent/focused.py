"""Falsify continuation, fallback-order and scratch reuse assumptions at public entrypoints."""

from struct import pack
from zlib import crc32


def recover(inner, stored, member, shape, shift, k=1024, groups=6):
    stream, text = inner(shift)
    fake = stream + pack("<II", crc32(text), len(text)) + b"\x1f\x8b\x08\xe0"
    data = bytearray()
    body = bytearray()

    def block(size, at=None):
        # The final byte also forbids a spurious misaligned stored start.
        payload = bytearray(b"\xad" * (size - 5))
        if at is not None:
            offset = at - len(body) - 5
            assert offset >= 0 and offset + len(fake) < len(payload)
            payload[offset : offset + len(fake)] = fake
        body.extend(stored(payload))
        data.extend(payload)

    for i in range(groups):
        base = i * 3 * k
        assert len(body) == base
        # The first full stored block straddles a fake start. Its end is before
        # the next candidate, so an unfinished worker may extend once.
        block(k + 192, base + k + 5)
        if shape == "exact":
            # Landing on a real candidate must hand the window to its successor.
            block(k - 192)
            block(k)
        elif shape == "finish" and i + 1 == groups:
            # The continuation hits a genuine end before another member's guesses.
            break
        elif shape == "bad-worker" and i + 1 == groups:
            body.extend(b"\x07")
            break
        else:
            # The continuation straddles another fake start and must retain
            # its ring. Chaining continues into a real block or a reserved tag.
            block(k, base + 2 * k + 5)
            if shape == "bad-chain" and i + 1 == groups:
                body.extend(b"\x07")
                break
            block(k - 192)
    # A final three-byte distance-1 copy depends on retained history.
    body.extend(b"\x03\x02\x00")
    data.extend(data[-1:] * 3)
    # Deliberately include a following member with genuine stored starts.
    suffix = b"\xbd" * (k - 5)
    follow = member(suffix * 5, stored(suffix) * 4 + stored(suffix, True))
    return member(data, bytes(body), flags=30) + follow


def checks(check, inner, stored, member, false_starts, refs):
    for shape in ["exact", "resume", "bad-worker", "bad-chain", "finish"]:
        for shift in [0, 1, 6, 7]:
            gz = recover(inner, stored, member, shape, shift)
            ok = not shape.startswith("bad-")
            stats = check("focused-" + shape, gz, [1, 2, 10, 20], k=1024, valid=ok)
            if ok:
                assert stats[0] == 2 and stats[-1] >= 5 and stats[3] >= 5, stats
                if shift == 0:
                    print("focused", shape, stats, flush=True)
    gz = false_starts(1024, 0, "prefix", count=8, flags=30)
    for s in [0, 1, 2, 1023, 1024, 1025, 65536, 262144]:
        check("stored-split", gz, [1, 10, 20], k=1024, mode=(s << 8) | 4, valid=True)
    # Exercise scratch reuse at changing caps, stricter/looser code tables,
    # and with the writer returning partial progress before failure or panic.
    for g, k in [(gz, 1024), (refs, 512), (member(b"z" * 4000), 262144)]:
        for mode in [8, 8 | 16, 8]:
            check("sink-reuse", g, [20, 1, 10, 3], k=k, mode=mode, valid=True)
