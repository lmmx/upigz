"""An independent zlib differential with actual finder inputs and denied worker creation."""

import argparse
import random
import resource
import select
import struct
import subprocess
import sys
import zlib
from collections import Counter
from pathlib import Path

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
from continuation import extra_checks
from focused import checks as focused_checks

P = struct.pack
crc = zlib.crc32


def strict(data):
    parts = []
    try:
        while data:
            d = zlib.decompressobj(31)
            x = d.decompress(data)
            if not d.eof or d.unconsumed_tail or len(d.unused_data) >= len(data):
                return None, 0
            data = d.unused_data
            parts.append(x)
        return (b"".join(parts), len(parts)) if parts else (None, 0)
    except zlib.error:
        return None, 0


def raw(data, level=6):
    z = zlib.compressobj(level, wbits=-15)
    return z.compress(data) + z.flush()


def member(data, body=None, flags=0):
    h = b"\x1f\x8b\x08" + bytes([flags]) + bytes(4) + b"\x00\x03"
    if flags & 4:
        h += b"\x06\x00test!!"
    if flags & 8:
        h += b"a name\0"
    if flags & 16:
        h += b"contains \x1f\x8b\x08 and junk\0"
    if flags & 2:
        h += P("<H", crc(h) & 0xFFFF)
    return h + (raw(data) if body is None else body) + P("<II", crc(data), len(data))


def stored(data, last=False):
    n = len(data)
    assert n < 65536
    return P("<BHH", int(last), n, n ^ 0xFFFF) + data


def inner(shift):
    d = b"some fairly predictable text, ABCDEFGH and 123412341234.\n" * 100
    z = zlib.compressobj(wbits=-15)
    x = z.compress(d) + z.flush(zlib.Z_BLOCK) + z.flush()
    assert x[0] & 7 == 4 and zlib.decompress(x, -15) == d
    return (int.from_bytes(x, "little") << shift).to_bytes(
        len(x) + bool(shift), "little"
    ), d


def false_starts(k=4096, shift=0, kind="prefix", count=5, flags=0):
    # Place a valid nonfinal dynamic block at the finder probe in every odd segment.
    # There is always an outer stored block start at the next even segment.
    assert k <= 32768
    body = bytearray()
    decoded = bytearray()
    for i in range(count):
        x, inner_raw = inner(shift)
        if kind == "malformed":
            x = x[:-3] + b"\xff" * 5
        suffix = {
            "noise": b"\x99" * 15,
            "prefix": b"\x1f\x8b\x08\xe0" + bytes(11),
            "chain": member(b"nested", flags=30),
            "malformed": b"\x99" * 15,
        }[kind]
        x += P("<II", crc(inner_raw), len(inner_raw)) + suffix
        payload = bytes([0xAA]) * (k - 5) + x + bytes([0xAB]) * (k - len(x))
        body.extend(stored(payload))
        decoded.extend(payload)
    tail = b"end of real stream"
    body.extend(stored(tail, True))
    decoded.extend(tail)
    return member(decoded, bytes(body), flags)


def invalid_replay():
    # Emit 3-byte match at distance one as the very first command. A permissive output
    # of zeros would match the trailer. Many subsequent chunks must be cancelled.
    bits = []

    def write(v, n):
        bits.extend((v >> i) & 1 for i in range(n))

    def msb(v, n):
        bits.extend((v >> i) & 1 for i in reversed(range(n)))

    write(2, 3)
    msb(1, 7)
    msb(0, 5)
    msb(0, 7)
    write(0, 3)
    while len(bits) % 8:
        bits.append(0)
    h = sum(b << i for i, b in enumerate(bits)).to_bytes(len(bits) // 8, "little") + P(
        "<HH", 0, 65535
    )
    payload = b"A" * 1024
    body = h + stored(payload) * 23 + stored(payload, True)
    return member(bytes(3) + payload * 24, body)


def references(seed=13, blocks=80):
    r = random.Random(seed)
    history = r.randbytes(30000)
    z = zlib.compressobj(6, wbits=-15)
    body = bytearray()
    data = bytearray()
    for i in range(blocks):
        x = history[i : i + 8192] + r.randbytes(i % 8)
        data.extend(x)
        body.extend(z.compress(x) + z.flush(zlib.Z_SYNC_FLUSH))
    body.extend(z.flush())
    return member(data, bytes(body))


def twist(x, i, mask=1):
    return x[:i] + bytes([x[i] ^ mask]) + x[i + 1 :]


def denied():
    resource.setrlimit(resource.RLIMIT_NPROC, (0, 0))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("exe")
    parser.add_argument("--denied", action="store_true")
    parser.add_argument("--cases", type=int, default=40)
    parser.add_argument("--seed", type=int, default=111)
    parser.add_argument("--wide", action="store_true")
    parser.add_argument("--extra-only", action="store_true")
    a = parser.parse_args()
    print(
        "seed",
        a.seed,
        "cases",
        a.cases,
        "wide",
        a.wide,
        "denied",
        a.denied,
        "zlib",
        zlib.ZLIB_RUNTIME_VERSION,
        flush=True,
    )
    proc = subprocess.Popen(
        [a.exe],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        preexec_fn=denied if a.denied else None,
    )

    def read():
        if not select.select([proc.stdout], [], [], 10)[0]:
            proc.kill()
            raise RuntimeError("no progress in 10 seconds")
        return proc.stdout.readline().decode().rstrip()

    print(spawn := read(), flush=True)
    assert spawn == f"spawn={not a.denied}".lower()
    events = Counter()
    statuses = Counter()
    tset = [1, 2, 4, 10, 20]

    def check(name, gz, threads=tset, k=4096, mode=0, pad=0, valid=None):
        raw, n = strict(gz)
        if valid is not None:
            assert (raw is not None) == valid, (name, valid)
        if pad == 3:
            raw = None
        first = None
        for t in threads:
            try:
                proc.stdin.write(
                    P(
                        "<7I",
                        len(gz),
                        0xFFFFFFFF if raw is None else len(raw),
                        t,
                        k,
                        mode,
                        pad,
                        n,
                    )
                )
                proc.stdin.write(gz)
                if raw is not None:
                    proc.stdin.write(raw)
                proc.stdin.flush()
                got = read()
                ok = got.startswith("ok ")
                assert ok if raw is not None else got.startswith("error "), got
                events[name, ok] += 1
                if not ok:
                    statuses[got] += 1
                if first is not None:
                    assert first == got, (first, got)
                first = got
            except BaseException:
                print("FAIL", name, len(gz), n, mode, pad, k, t, flush=True)
                (here / "failed.gz").write_bytes(gz)
                proc.kill()
                raise
        return tuple(map(int, first.split()[1:])) if first.startswith("ok ") else None

    if not a.extra_only:
        for kind in ["noise", "prefix", "chain", "malformed"]:
            for shift in range(8):
                gz = false_starts(shift=shift, kind=kind, flags=30 if shift % 2 else 0)
                stats = check("false-" + kind, gz, valid=True)
                assert stats[4] >= 5, stats
                if shift == 0:
                    print(kind, stats, flush=True)
                check("false-nohorizon", gz, [1, 20], mode=1, valid=True)
                check(
                    "false-concat",
                    gz + member(b"after", flags=30),
                    [1, 10, 20],
                    valid=True,
                )
                check("false-crc", twist(gz, len(gz) - 8), [1, 20], valid=False)
                check("false-size", twist(gz, len(gz) - 1), [1, 20], valid=False)
        for k in (1024, 16384, 32768):
            gz = false_starts(k=k, kind="prefix", count=7)
            print("scale", k, check("false-scale", gz, k=k, valid=True), flush=True)
        replay = invalid_replay()
        check("replay-distance", replay, k=1024, valid=False)
        check(
            "replay-late", member(b"not history" * 1000) + replay, k=1024, valid=False
        )
        base = false_starts()
        long = references()
        for i, k in enumerate((4096, 4095, 1024)):
            check("backref", long, k=k, valid=True)
            check(
                "backref-concat", base + long + member(b"", flags=30), k=k, valid=True
            )
        for flag in range(32):
            x = member(b"x" * 128, flags=flag)
            check("flags", base + x, [1, 20], valid=True)
            if flag & 2:
                check(
                    "bad-fhcrc",
                    base + twist(x, len(x) - 8 - len(raw(b"x" * 128)) - 2),
                    [1, 10],
                    valid=False,
                )
        for n in [1, 2, 3, 4, 7, 8, 9, 10, 11]:
            check(
                "trailing",
                base + member(b"foo", flags=30)[:n],
                [1, 20],
                pad=n % 3,
                valid=False,
            )
        for cut in range(1, 19):
            check("cut", base[:-cut], [1, 10, 20], pad=cut % 3, valid=False)
        for pad in (1, 2, 3):
            check("padding", base, pad=pad, valid=True)
        x = member(b"") + member(b"ab") * 9 + base + member(b"xy") * 7
        check("tiny-chain", x, [0, 1, 4, 10, 20], k=4096, valid=True)
        check("tiny-zero", member(b"A") * 3, [0, 1, 20], k=0, valid=True)
        check("empty-input", b"", [0, 1, 20], k=0, valid=False)
        tiny_seed = x
        if a.wide:
            for k in (262144, 1048576):
                x = bytearray()
                body = bytearray()
                for i in range(19):
                    if i in (2, 6, 9):
                        fake = (
                            inner(0)[0]
                            + bytes(8)
                            + (b"\x1f\x8b\x08\xe0" if i == 6 else bytes(4))
                        )
                        # First chunk starts on a real boundary. Preceding shortened block
                        # gives the fake block a k-aligned probe five bytes inside the next.
                        assert len(body) == i * k - 5, len(body)
                        x.extend(fake)
                        body.extend(stored(fake))
                    to = (i + 1) * k - (5 if i + 1 in (2, 6, 9) else 0)
                    while len(body) < to:
                        take = min(to - len(body), 59000)
                        if 0 < to - len(body) - take < 5:
                            take -= 10
                        data = b"\xab" * (take - 5)
                        body.extend(stored(data))
                        x.extend(data)
                body.extend(stored(b"", True))
                large = member(x, bytes(body))
                print(
                    "wide",
                    k,
                    check("wide", large, [1, 10, 20], k=k, valid=True),
                    flush=True,
                )
    extra_checks(check, (inner, stored, member, twist), a.wide)
    if not a.extra_only:
        focused_checks(check, inner, stored, member, false_starts, long)
        rng = random.Random(a.seed)
        seeds = [
            base,
            long,
            base + long,
            member(bytes(4000)) + base,
            false_starts(shift=4, kind="malformed"),
            tiny_seed,
        ]
        for _ in range(a.cases):
            gz = rng.choice(seeds)
            for _ in range(1 + rng.randrange(3)):
                if rng.choice(range(9)) == 0:
                    gz = gz[: rng.randrange(len(gz) + 1)]
                elif gz:
                    gz = twist(gz, rng.randrange(len(gz)), 1 << rng.randrange(8))
            check(
                "mutate",
                gz,
                [1, rng.choice([2, 3, 4, 10, 20])],
                k=rng.choice([1024, 4096, 16384, 65536]),
            )
    proc.stdin.write(P("<I", 0xFFFFFFFF))
    proc.stdin.close()
    got = read()
    assert got == f"done {sum(events.values())}", got
    assert proc.wait(timeout=5) == 0
    print("counts", events)
    print("rejects", statuses)
    print(
        "final", got, "valid", sum(n for (k, v), n in events.items() if v), flush=True
    )


if __name__ == "__main__":
    main()
