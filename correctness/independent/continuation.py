"""Adversarial continuation shapes, imported by cases.py."""

from struct import pack
from zlib import crc32


def consecutive(inner, stored, member, k, groups, style):
    """Every interior proposal is false. A real chunk must continue past many of them."""
    body = bytearray()
    data = bytearray()
    stream, ref = inner(0)
    for i in range(groups):
        p = bytearray(b"\xb5") * (k * 2 - 5)
        # Reserve first gap in each range and plant dynamic probes that beat genuine stored starts.
        for off in [20, k + 20]:
            if style == "error":
                fake = stream[:-3] + b"\xff" * 16
            else:
                fake = stream + pack("<II", crc32(ref), len(ref))
                if style == "prefix":
                    fake += b"\x1f\x8b\x08\xe0" + bytes(8)
                elif style == "next":
                    fake += member(b"an optional inner member", flags=30)
                else:
                    fake += b"\x01\x01\x11\x11"
            p[off : off + len(fake)] = fake
        assert len(p) == 2 * k - 5
        data.extend(p)
        body.extend(stored(p))
    if style == "real-damage":
        body.extend(
            b"\x07\x00"
        )  # reserved BTYPE = 3, trailer still matches the preceding output
    elif style == "distance":
        # Last fixed block requests a 3-byte distance-1 copy.
        body.extend(b"\x03\x02\x00")
        data.extend(data[-1:] * 3)
    else:
        body.extend(stored(b"", True))
    return member(bytes(data), body)


def uneven(inner, stored, member, k, groups):
    """Many speculative continuations in one stretch, interleaving exact and inexact overshoots."""
    body = bytearray()
    data = bytearray()
    fake, ref = inner(0)
    fake += pack("<II", crc32(ref), len(ref)) + b"\x1f\x8b\x08\xe0"
    for i in range(groups):
        for n in (k + 30, k - 30, k * 3, k, k * 2):
            p = bytearray(b"\x6d") * (n - 5)
            if n >= k * 2:
                # Recovered starts at arbitrary byte offsets, not just chunk multiples.
                pos = k + 5
                p[pos : pos + len(fake)] = fake
                if n >= k * 3 and i % 2 == 0:
                    pos = 2 * k + 17
                    p[pos : pos + len(fake)] = fake
            data.extend(p)
            body.extend(stored(p))
    body.extend(stored(b"", True))
    return member(bytes(data), body)


def empty_chunks(stored, member, count):
    """Fully valid zero-output stretches with many retained chunks."""
    return member(b"", stored(b"") * count + stored(b"", True))


def extra_checks(check, helpers, wide):
    inner, stored, member, twist = helpers
    for style in ["noise", "prefix", "error", "next", "real-damage", "distance"]:
        x = consecutive(inner, stored, member, 4096, 11, style)
        s = check(
            "consecutive-" + style, x, [1, 2, 4, 10, 20], valid=style != "real-damage"
        )
        if style != "real-damage":
            assert s[-1] >= 20, s
            check("no-horizon-" + style, x, [1, 20], mode=1, valid=True)
            check("none-stored-" + style, x, [1, 20], mode=2, valid=True)
            for j in [1, 8]:
                check("consecutive-damage", twist(x, len(x) - j), [1, 20], valid=False)
    for k in (256, 512, 1024, 4096):
        x = uneven(inner, stored, member, k, 5)
        s = check("uneven", x, [1, 2, 3, 10, 20], k=k, valid=True)
        assert s[-1] >= 8 and s[3] >= 8, s
        check("uneven-invalid", twist(x, len(x) - 4), [1, 20], k=k, valid=False)
    z = empty_chunks(stored, member, 121)
    check("empty-chunks", z, [1, 2, 10, 20], k=5, valid=True)
    check("empty-sequence", member(b"x") + z + member(b"z"), [1, 20], k=5, valid=True)
    if wide:
        x = consecutive(inner, stored, member, 8192, 38, "prefix")
        # A tiny leading member limits the first stretch. The fake starts then straddle a finite stop.
        chain = member(b"a") + x + member(b"z", flags=14)
        s = check("finite-stop", chain, [1, 10, 20], k=8192, valid=True)
        assert s[1] > s[0] and s[-1] >= 50, s
        x = uneven(inner, stored, member, 4096, 25)
        s = check("multi-stretch", member(b"") + x, [1, 20], k=4096, valid=True)
        assert s[1] > s[0] and s[-1] >= 16, s
