# The files behind "Limits on adoption" in ../2026-12-27-i9-physical-result.md.
# Usage: python3 -I limits.py wd-64.json.gz OUT_DIR
# Writes inc-{good,lit,dist}.gz (a dynamic block with complete codes, and with one literal/length or
# distance code missing), bgzf-N.gz (N BGZF members of one block) and two-N.gz (the same text, two
# blocks in each member). Decode them with bench/physical/child, 4 threads, 1024 KiB chunks.
# The incomplete-code generator is the W6 reviewer's.
import gzip
import os
import random
import struct
import sys
import zlib


class W:
    def __init__(s):
        s.o = bytearray()
        s.b = 0
        s.n = 0

    def bits(s, v, n):
        s.b |= (v & ((1 << n) - 1)) << s.n
        s.n += n
        while s.n >= 8:
            s.o.append(s.b & 255)
            s.b >>= 8
            s.n -= 8

    def code(s, c, n):
        s.bits(int(format(c, f"0{n}b")[::-1], 2), n)

    def align(s):
        if s.n:
            s.bits(0, 8 - s.n)


def canon(l):
    code = 0
    out = {}
    for n in range(1, 16):
        code <<= 1
        for i, x in enumerate(l):
            if x == n:
                out[i] = (code, n)
                code += 1
    return out


O = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]


def block(w, ll, dl, syms, last):
    w.bits(last, 1)
    w.bits(2, 2)
    w.bits(len(ll) - 257, 5)
    w.bits(len(dl) - 1, 5)
    w.bits(15, 4)
    pl = [4] * 16 + [0, 0, 0]  # complete: 16 codes of 4 bits
    for s in O:
        w.bits(pl[s], 3)
    pc = canon(pl)
    for x in ll + dl:
        w.code(*pc[x])
    lc, dc = canon(ll), canon(dl)
    for s in syms:
        if isinstance(s, tuple):
            w.code(*lc[257])
            w.code(*dc[s[0]])  # length 3, distance s[0]+1
        else:
            w.code(*lc[s])


def make(kind, noise):
    rnd = random.Random(5)
    raw = rnd.randbytes(noise)
    w = W()
    for i in range(0, len(raw), 65535):
        p = raw[i : i + 65535]
        w.bits(0, 3)
        w.align()
        w.bits(len(p), 16)
        w.bits(len(p) ^ 65535, 16)
        w.o += p
    ll = [0] * 258
    dl = [1, 1]
    for c in b"abcdef":
        ll[c] = 3
    ll[256] = 3
    ll[257] = 3  # complete: 8 codes of 3 bits
    if kind == "lit":
        ll[ord("f")] = 0  # 7 codes of 3 bits: one missing
    if kind == "dist":
        dl = [2, 2, 2]  # 3 codes of 2 bits: one missing
    syms = list(b"abcde") * 50 + [(1,)] + list(b"edcba")
    text = bytearray(b"abcde" * 50)
    for _ in range(3):
        text.append(text[-2])
    text += b"edcba"
    block(w, ll, dl, syms + [256], 1)
    w.align()
    raw += bytes(text)
    return (
        b"\x1f\x8b\x08\0\0\0\0\0\0\3" + bytes(w.o) + struct.pack("<II", zlib.crc32(raw), len(raw))
    )


def member(d, two):
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    b = c.compress(d[:32640]) + c.flush(zlib.Z_FULL_FLUSH) if two else b""
    b += c.compress(d[32640:] if two else d) + c.flush()
    head = b"\x1f\x8b\x08\x04\0\0\0\0\0\xff\x06\0BC\x02\0" + struct.pack("<H", len(b) + 25)
    return head + b + struct.pack("<II", zlib.crc32(d), len(d))


text = gzip.open(sys.argv[1]).read()
files = {f"inc-{k}.gz": make(k, 300000) for k in ("good", "lit", "dist")}
for n in (64, 128, 256, 1027):
    parts = [text[i : i + 65280] for i in range(0, n * 65280, 65280)]
    files[f"bgzf-{n}.gz"] = b"".join(member(p, False) for p in parts) + member(b"", False)
    files[f"two-{n}.gz"] = b"".join(member(p, True) for p in parts)
for name, data in files.items():
    with open(os.path.join(sys.argv[2], name), "wb") as f:
        f.write(data)
