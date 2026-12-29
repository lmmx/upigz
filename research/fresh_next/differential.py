"""Generate reproducible gzip members, check every byte, retain per-case receipts."""

from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path
import platform
import random
import struct
import subprocess
import sys
import tempfile
import zlib

BINARY = Path("target/release/fresh_next")
SEED = 202612290721
BOUNDARIES = (
    0,
    1,
    2,
    3,
    15,
    16,
    17,
    255,
    256,
    257,
    258,
    259,
    16383,
    16384,
    16385,
    32767,
    32768,
    32769,
    65534,
    65535,
    65536,
    65537,
    131071,
    131072,
    131073,
    270101,
)
STRATEGIES = (
    zlib.Z_DEFAULT_STRATEGY,
    zlib.Z_FILTERED,
    zlib.Z_HUFFMAN_ONLY,
    zlib.Z_RLE,
    zlib.Z_FIXED,
)
FLUSH = (zlib.Z_BLOCK, zlib.Z_SYNC_FLUSH, zlib.Z_FULL_FLUSH)
FAKE = gzip.compress(b"false member", mtime=0)


def sha(value):
    """Hash an input, output or compiled child."""
    return hashlib.sha256(value).hexdigest()


def check(ok, msg):
    """Stop on a failed oracle or provenance check."""
    if not ok:
        raise ValueError(msg)


def make_member(rng, n, kind, flags, index):
    """Build one gzip member with explicit optional fields and DEFLATE flushes."""
    if kind == 0:
        plain = rng.randbytes(n)
    elif kind == 1:
        plain = rng.randbytes(n).translate(bytes(b % 11 + 48 for b in range(256)))
    elif kind == 2:
        plain = b"X" * n
    else:
        size = rng.choice((1, 2, 3, 4, 15, 16, 17, 257, 258, 259, 32767, 32768))
        pat = rng.randbytes(size)
        if kind == 3:
            pat = pat + FAKE * 3
        plain = (pat * ((n + len(pat) - 1) // len(pat)))[:n]
    z = zlib.compressobj(
        0 if kind == 3 else rng.choice((1, 3, 6, 9)),
        zlib.DEFLATED,
        -15,
        rng.choice((5, 8, 9)),
        rng.choice(STRATEGIES),
    )
    blocks = []
    pos = 0
    while pos < len(plain):
        step = rng.choice((31, 257, 16384, 32767, 65535, 65536, 100003))
        blocks.append(z.compress(plain[pos : pos + step]))
        pos += step
        if pos < n:
            blocks.append(z.flush(rng.choice(FLUSH)))
    blocks.append(z.flush())
    stream = b"".join(blocks)
    header = struct.pack("<BBBBIBB", 31, 139, 8, flags, rng.randrange(2**32), 0, 255)
    if flags & 4:
        # Valid unknown subfield and occasionally the maximum XLEN.
        extra = rng.randbytes(65531 if index % 29 == 0 else rng.randrange(96))
        header += struct.pack("<H2sH", len(extra) + 4, b"NX", len(extra)) + extra
    if flags & 8:
        header += b"data-" + str(index).encode() + b".json\x00"
    if flags & 16:
        header += b"long" * (12000 if index % 37 == 0 else 3) + b"\x00"
    if flags & 2:
        header += struct.pack("<H", zlib.crc32(header) & 65535)
    trailer = struct.pack("<II", zlib.crc32(plain), len(plain))
    return header + stream + trailer, plain


def packet(i):
    """Reconstruct the concatenation and expected plaintext for one deterministic index."""
    rng = random.Random(SEED + i)
    count = (1, 1, 1, 2, 3, 8, 11, 4)[i % 8]
    members = []
    for j in range(count):
        k = i + 7 * j
        length = rng.choice(BOUNDARIES)
        if i % 8 in (0, 1, 2) and i % 5:
            length = rng.randrange(120001, 950000)
        if i % 8 == 3 and j == 0:
            length = rng.choice((0, 1, 2, 16, 125))
        flags = k % 32
        members.append(make_member(rng, length, k % 5, flags, k))
    return b"".join(m[0] for m in members), b"".join(m[1] for m in members), count


def run(directory, count=512, source="data/final/meta.json"):
    """Capture independent valid and damaged calls with the supplied build pin."""
    directory.mkdir()
    binary = sha(BINARY.read_bytes())
    check(binary == json.loads(Path(source).read_bytes())["binary"], "candidate hash")
    meta = dict(
        binary=binary,
        python=platform.python_version(),
        zlib=zlib.ZLIB_RUNTIME_VERSION,
        seed=SEED,
        cases=count,
    )
    (directory / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")
    paths, failures = Counter(), []
    with tempfile.TemporaryDirectory() as d, (directory / "checks.jsonl").open("x") as f:
        input_file = Path(d) / "case.gz"
        ref = Path(d) / "expected"
        for i in range(count):
            gz, raw, members = packet(i)
            check(gzip.decompress(gz) == raw, f"reference mismatch {i}")
            ref.write_bytes(raw)
            variants = [("valid", gz)]
            if i % 4 == 0:
                corruption = i // 4 % 3
                if corruption == 2:
                    variants.append(("truncated", gz[:-1]))
                else:
                    idx = -8 + 4 * corruption
                    variants.append(
                        (
                            ("crc", "isize")[corruption],
                            gz[:idx] + bytes([gz[idx] ^ 1]) + gz[idx + 1 :],
                        )
                    )
            for case, data in variants:
                input_file.write_bytes(data)
                if case != "valid":
                    try:
                        gzip.decompress(data)
                    except (gzip.BadGzipFile, EOFError, zlib.error):
                        pass
                    else:
                        raise ValueError("oracle accepted damaged input")
                cb = (16, 64, 160, 192, 256, 1024)[(i // 8 + i) % 6]
                threads = [10, 20]
                if case == "valid" and i % 4 == 1:
                    threads.append((1, 2, 4)[i % 3])
                row = dict(
                    index=i,
                    case=case,
                    compressed=sha(data),
                    plaintext=sha(raw),
                    n=len(raw),
                    members=members,
                    calls=[],
                )
                for t in threads:
                    q = subprocess.run(
                        [BINARY, input_file, f"next:{t}:{cb}", ref, str(len(raw))],
                        capture_output=True,
                        text=True,
                        timeout=20,
                    )
                    if case == "valid" and q.returncode == 0:
                        r = json.loads(q.stdout)
                        ok = r["parity"] and r["members"] == members and r["n"] == len(raw)
                        answer = {
                            k: r[k]
                            for k in (
                                "arm",
                                "path",
                                "members",
                                "chunks",
                                "front",
                                "fp",
                                "spills",
                                "parity",
                            )
                        }
                        paths[r["path"]] += 1
                    else:
                        # The CLI unwraps Result. Only an explicit decoder Err counts as a rejection.
                        errors = [
                            line
                            for line in q.stderr.splitlines()
                            if "called `Result::unwrap()` on an `Err` value" in line
                        ]
                        ok = (
                            case != "valid"
                            and q.returncode == 101
                            and len(errors) == 1
                            and "thread 'main'" in q.stderr
                            and q.stderr.count("panicked") == 1
                        )
                        answer = dict(
                            arm=f"next:{t}:{cb}",
                            reason=errors[0].split("value: ")[-1] if ok else q.stderr,
                        )
                        paths[case] += 1
                    row["calls"].append(dict(ok=ok, **answer))
                    if not ok:
                        failures.append([i, t, case])
                print(json.dumps(row, separators=(",", ":")), file=f, flush=True)
            if i % 64 == 63:
                print(i + 1, paths, "failures", len(failures), flush=True)
    report = dict(calls=sum(paths.values()), by_path=paths, failures=failures)
    (directory / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
    check(
        not failures and binary == sha(BINARY.read_bytes()), "differential failure or binary drift"
    )


if __name__ == "__main__":
    run(Path(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else 512, *sys.argv[3:])
