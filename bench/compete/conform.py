"""Does each arm decode exactly, and what does it do with a damaged file? Nothing here is timed.

conform.py BIN CORPUS OUT.jsonl exact|damage [ARM]   CORPUS holds the pinned .gz files.
With ARM, only that arm, one decode at a time.
conform.py table DAMAGE.jsonl prints what each arm did with each damaged file.
"""

import gzip
import hashlib
import json
import os
import resource
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from contracts import CONTRACTS, FILES, SIDE, arms, command, need  # noqa: E402

GRID = (1, 2, 4, 10, 20)
# A damaged file must not take the machine down with it: a child over 3 GiB resident is killed, and
# its status is 'memory'. The damage suite's outputs are 32 MiB. (gzippy 1.1.2 passed 6 GiB on a
# truncated 5 MB file. A limit on address space won't do: rapidgzip and lean-zip reserve more than
# they touch, and fail under one on good files.)
CAP = 3 << 30
ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}


def digest(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(bins, path, arm, scratch, cap=None):
    """(exit status, output file, last line of stderr). Status may be 'timeout' or 'memory'."""
    fd, name = tempfile.mkstemp(dir=scratch)
    os.close(fd)
    dest = Path(name)
    errs = Path(f"{dest}.err")
    stop, killed = time.monotonic() + 120, None
    with dest.open("wb") as f, errs.open("wb") as g:
        p = subprocess.Popen(
            command(bins, path, arm, True), stdin=subprocess.DEVNULL, stdout=f, stderr=g, env=ENV
        )
        while p.poll() is None and not killed:
            time.sleep(0.005)
            if time.monotonic() > stop:
                killed = "timeout"
            elif cap:
                try:
                    pages = int(Path(f"/proc/{p.pid}/statm").read_text().split()[1])
                except (OSError, IndexError):  # it has just ended
                    continue
                if pages * resource.getpagesize() > cap:
                    killed = "memory"
        if killed:
            p.kill()
        p.wait()
    err = errs.read_text(errors="replace").strip().splitlines()
    errs.unlink()
    return killed or p.returncode, dest, err[-1][:160] if err else ""


def exact(bins, corpus, scratch, log, only=None):
    for name, pin in FILES.items():
        gz = corpus / f"{name}.gz"
        need(digest(gz) == pin["gzip_sha256"], f"wrong {name}")
        todo = [
            a
            for c in (*CONTRACTS, *SIDE)
            for a in arms(c, name, GRID)
            if a[1] != "duplicate" and only in (None, a[1])
        ]

        def one(arm):
            status, dest, err = run(bins, gz, arm, scratch)
            good = (
                status == 0
                and dest.stat().st_size == pin["decoded_bytes"]
                and digest(dest) == pin["decoded_sha256"]
            )
            dest.unlink()
            return {"file": name, "arm": arm, "status": status, "exact": good, "stderr": err}

        # (two at a time on the largest file, whose outputs would fill the memory)
        with ThreadPoolExecutor(1 if only else 2 if pin["decoded_bytes"] > 1 << 30 else 4) as pool:
            for r in pool.map(one, todo):
                print(json.dumps(r), file=log, flush=True)


def member(raw, flags=0, extra=b"", level=6):
    z = zlib.compressobj(level, zlib.DEFLATED, -15)
    head = b"\x1f\x8b\x08" + bytes([flags]) + b"\0\0\0\0\0\x03" + extra
    return (
        head
        + z.compress(raw)
        + z.flush()
        + struct.pack("<II", zlib.crc32(raw), len(raw) & 0xFFFFFFFF)
    )


def cases(raw):
    """name -> (bytes, expected output, or None where a decoder must refuse)"""
    gz = member(raw)
    n = len(gz)

    def poke(i, mask):
        b = bytearray(gz)
        b[i] ^= mask
        return bytes(b)

    fields = struct.pack("<H", 6) + b"XY\x02\0ab" + b"name\0" + b"comment\0"
    head = b"\x1f\x8b\x08\x1e\0\0\0\0\0\x03" + fields
    full = head + struct.pack("<H", zlib.crc32(head) & 0xFFFF) + gz[10:]
    bad_hcrc = head + struct.pack("<H", ~zlib.crc32(head) & 0xFFFF) + gz[10:]
    small = raw[: 1 << 20]
    return {
        "good": (gz, raw),
        "good, every header field": (full, raw),
        "good, stored blocks": (member(raw, level=0), raw),
        "good, empty content": (member(b""), b""),
        "good, one byte": (member(b"x"), b"x"),
        "good, two members": (gz + member(small), raw + small),
        "cut at 10%": (gz[: n // 10], None),
        "cut at 50%": (gz[: n // 2], None),
        "cut at 90%": (gz[: n * 9 // 10], None),
        "cut 1 KiB before the end": (gz[:-1024], None),
        "trailer missing": (gz[:-8], None),
        "length missing": (gz[:-4], None),
        "last byte missing": (gz[:-1], None),
        "header only": (gz[:10], None),
        "wrong CRC-32": (poke(n - 6, 1), None),
        "wrong length": (poke(n - 2, 1), None),
        "bit flip at 50%": (poke(n // 2, 0x10), None),
        "bit flip at 5%": (poke(n // 20, 0x10), None),
        "reserved block type": (gz[:10] + bytes([gz[10] | 6]) + gz[11:], None),
        "bad magic": (poke(0, 1), None),
        "empty file": (b"", None),
        # GNU gzip warns about the first (status 2) and ignores the second: recorded, not judged
        "garbage after the member": (gz + b"garbage!" * 4, raw),
        "zeros after the member": (gz + bytes(512), raw),
        "wrong header CRC": (bad_hcrc, raw),
    }


def damage(bins, corpus, scratch, log, only=None):
    with gzip.open(corpus / "wd-256.gz") as f:
        raw = f.read(32 << 20)
    todo = []
    for i, (name, (data, want)) in enumerate(cases(raw).items()):
        path = scratch / f"case-{i}.gz"
        path.write_bytes(data)
        for c in (*CONTRACTS, *SIDE):
            todo += [
                (name, path, want, a)
                for a in arms(c, "wd-256", (1, 4))
                if a[1] != "duplicate" and only in (None, a[1])
            ]

    def one(job):
        name, path, want, arm = job
        status, dest, err = run(bins, path, arm, scratch, CAP)
        got = dest.read_bytes()
        dest.unlink()
        truth = raw if want is None else want
        return {
            "case": name,
            "arm": arm,
            "status": status,
            "bytes": len(got),
            "must_fail": want is None,
            "exact": want is not None and got == want,
            "prefix": truth.startswith(got),
            "stderr": err,
        }

    with ThreadPoolExecutor(1 if only else 4) as pool:
        for r in pool.map(one, todo):
            print(json.dumps(r), file=log, flush=True)


def outcome(r):
    """One word for one decode. A damaged file accepted with status 0 is the only silent failure."""
    if isinstance(r["status"], str):
        return r["status"]  # 'memory' or 'timeout'
    if r["status"] == 0:
        return "ACCEPTED" if r["must_fail"] else "exact" if r["exact"] else "WRONG"
    return "refused"


def table(path):
    """Arms that behave alike at every worker count share a line."""
    seen = {}
    for r in map(json.loads, path.read_text().splitlines()):
        contract, name, _ = r["arm"]
        seen.setdefault(r["case"], {}).setdefault(outcome(r), {}).setdefault(contract, set()).add(
            name
        )
    for case, by in seen.items():
        for what, arms_ in by.items():
            print(
                f"{case:28} {what:9}",
                "; ".join(f"{c}: {' '.join(sorted(a))}" for c, a in arms_.items()),
            )


if __name__ == "__main__":
    if sys.argv[1] == "table":
        sys.exit(table(Path(sys.argv[2])))
    bins, corpus, out = (Path(p).resolve() for p in sys.argv[1:4])
    with tempfile.TemporaryDirectory(dir=out.parent) as d, out.open("x") as log:
        {"exact": exact, "damage": damage}[sys.argv[4]](bins, corpus, Path(d), log, *sys.argv[5:])
