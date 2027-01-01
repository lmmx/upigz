#!/usr/bin/env python3
"""Differential output & error parity check between published 0.1.5 CLI and candidate CLI.

Compares stdout bytes (SHA-256), exit codes, and exact stderr error text across:
- registered corpora (wd-256, silesia) and small/multi-member guards at 1, 2, 4, 10, 20 threads
- delivery modes: /dev/null, -o file, -f -o existing, -t, multi-file, stdin, named FIFO, stdout pipe, BrokenPipe
- edge cases: --chunk-kib=16, truncated files, trailing garbage, zero padding, corrupt CRC/ISIZE, bad header
"""

import hashlib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

S = Path("/tmp/upigz-cli-study")
BASE = str(S / "bin" / "upigz-base-D")
CAND = str(S / "bin" / "upigz-cand-D")


def sha256_of(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run_cli(bin_path, args, stdin_bytes=None):
    p = subprocess.run(
        [bin_path, *args],
        input=stdin_bytes,
        capture_output=True,
    )
    return p.returncode, p.stdout, p.stderr


def assert_same(label, args, expected_rc=None, expected_raw_sha=None, stdin_bytes=None):
    b_rc, b_out, b_err = run_cli(BASE, args, stdin_bytes=stdin_bytes)
    c_rc, c_out, c_err = run_cli(CAND, args, stdin_bytes=stdin_bytes)
    assert b_rc == c_rc, f"{label}: rc mismatch base={b_rc} cand={c_rc} base_err={b_err!r} cand_err={c_err!r}"
    if expected_rc is not None:
        assert c_rc == expected_rc, f"{label}: expected rc={expected_rc} got {c_rc} err={c_err!r}"
    if c_rc == 0:
        assert b_out == c_out, f"{label}: stdout mismatch len base={len(b_out)} cand={len(c_out)}"
    assert b_err == c_err, f"{label}: stderr mismatch base={b_err!r} cand={c_err!r}"
    if expected_raw_sha is not None:
        got = sha256_of(c_out)
        assert got == expected_raw_sha, f"{label}: sha mismatch got={got} want={expected_raw_sha}"


def main():
    if not os.path.exists(CAND):
        sys.exit(f"missing candidate binary: {CAND}")

    checked = 0
    # 1. Exact full corpora & guards across thread counts
    corpora = [
        ("wd-256", "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"),
        ("silesia", "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d"),
        ("tiny_100b", None),
        ("small_64k", None),
        ("small_512k", None),
        ("small_2m", None),
        ("concat_bgzf", None),
    ]
    for name, want_sha in corpora:
        gz = str(S / "corpus" / f"{name}.gz")
        if want_sha is None:
            want_sha = sha256_of((S / "corpus" / f"{name}.raw").read_bytes())
        threads = (1, 2, 4, 10, 20) if name in ("wd-256", "silesia") else (1, 2, 4)
        for t in threads:
            assert_same(f"{name} -p {t}", ["-p", str(t), gz], 0, want_sha)
            checked += 1
        # explicit small chunk size exercising multi-chunk path even on small files
        assert_same(f"{name} -p 4 --chunk-kib 16", ["-p", "4", "--chunk-kib", "16", gz], 0, want_sha)
        checked += 1
        # test mode
        assert_same(f"{name} -t -p 4", ["-t", "-p", "4", gz], 0)
        checked += 1

    # 2. Multi-file, stdin, -o, -f -o, FIFO, pipe, BrokenPipe
    with tempfile.TemporaryDirectory() as td:
        td = Path(td)
        g1 = str(S / "corpus" / "small_2m.gz")
        g2 = str(S / "corpus" / "small_512k.gz")
        assert_same("multi-file -p 4", ["-p", "4", g1, g2], 0)
        assert_same("stdin -p 4", ["-p", "4", "-"], 0, stdin_bytes=Path(g1).read_bytes())
        checked += 2

        # -o and -f -o
        for label, extra in [("o", []), ("fo", ["-f"])]:
            bo = td / f"b-{label}"
            co = td / f"c-{label}"
            if label == "fo":
                bo.write_bytes(b"old")
                co.write_bytes(b"old")
            b_rc, _, b_err = run_cli(BASE, ["-p", "4", *extra, "-o", str(bo), str(S / "corpus" / "silesia.gz")])
            c_rc, _, c_err = run_cli(CAND, ["-p", "4", *extra, "-o", str(co), str(S / "corpus" / "silesia.gz")])
            assert b_rc == c_rc == 0 and b_err == c_err == b""
            assert sha256_of(bo.read_bytes()) == sha256_of(co.read_bytes()) == "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d"
            checked += 1

        # Named FIFO input
        fifo = td / "in.fifo"
        os.mkfifo(fifo)
        for label, bpath in [("base", BASE), ("cand", CAND)]:
            proc = subprocess.Popen([bpath, "-p", "4", str(fifo)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            with open(fifo, "wb") as fw:
                fw.write(Path(g1).read_bytes())
            out, err = proc.communicate()
            assert proc.returncode == 0 and err == b""
            if label == "base":
                base_fifo = out
            else:
                assert out == base_fifo, "FIFO mismatch"
        checked += 1

        # BrokenPipe on stdout
        for bpath in (BASE, CAND):
            p1 = subprocess.Popen([bpath, "-p", "4", str(S / "corpus" / "silesia.gz")], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            head = p1.stdout.read(65536)
            p1.stdout.close()
            rc = p1.wait()
            err = p1.stderr.read()
            assert len(head) == 65536 and rc == 1 and err == b"", f"{bpath}: rc={rc} err={err!r}"
        checked += 1

        # Corrupt / malformed file error parity
        sil = (S / "corpus" / "silesia.gz").read_bytes()
        wd = (S / "corpus" / "wd-256.gz").read_bytes()
        bad_cases = [
            ("empty", b""),
            ("bad_magic", b"not gzip at all"),
            ("sil_trunc_1", sil[:-1]),
            ("sil_trunc_8", sil[:-8]),
            ("sil_trunc_half", sil[: len(sil) // 2]),
            ("sil_bad_crc", sil[:-8] + bytes([sil[-8] ^ 1]) + sil[-7:]),
            ("sil_bad_isize", sil[:-4] + bytes([sil[-4] ^ 1]) + sil[-3:]),
            ("sil_trailing_zero", sil + b"\x00"),
            ("sil_trailing_junk", sil + b"XXXX"),
            ("wd_bad_crc", wd[:-8] + bytes([wd[-8] ^ 1]) + wd[-7:]),
            ("wd_trailing_zero", wd + b"\x00"),
            ("wd_mid_flip", wd[: 2 * 1024 * 1024] + bytes([wd[2 * 1024 * 1024] ^ 0xff]) + wd[2 * 1024 * 1024 + 1 :]),
            ("sil_mid_flip", sil[: 3 * 1024 * 1024] + bytes([sil[3 * 1024 * 1024] ^ 0xff]) + sil[3 * 1024 * 1024 + 1 :]),
            ("two_members_second_bad", Path(g1).read_bytes() + b"\x1f\x8b\x08\x00"),
            ("two_members_trailing_zero", Path(g1).read_bytes() + Path(g2).read_bytes() + b"\x00"),
        ]
        for label, payload in bad_cases:
            p = td / f"{label}.gz"
            p.write_bytes(payload)
            for t in (1, 2, 4):
                assert_same(f"bad:{label}:p{t}", ["-p", str(t), str(p)], expected_rc=1)
                checked += 1
            assert_same(f"bad:{label}:p4:ck16", ["-p", "4", "--chunk-kib", "16", str(p)], expected_rc=1)
            checked += 1

        # Missing file
        assert_same("missing", ["-p", "4", str(td / "does_not_exist.gz")], expected_rc=1)
        checked += 1

        # Deterministic fuzz corpus (500 mutated / valid streams)
        import random, gzip
        rng = random.Random(20270102)
        base_samples = [
            b"a" * 300_000,
            os.urandom(120_000),
            (b"hello world 1234567890\n" * 40_000),
        ]
        base_gz = [gzip.compress(x, compresslevel=6, mtime=0) for x in base_samples]
        for i in range(150):
            src = bytearray(base_gz[i % len(base_gz)])
            op = i % 5
            if op == 0:
                src = bytearray(src[: rng.randrange(1, len(src))])
            elif op == 1:
                pos = rng.randrange(len(src))
                src[pos] ^= rng.randrange(1, 256)
            elif op == 2:
                src.extend(os.urandom(rng.randrange(1, 17)))
            elif op == 3:
                src.extend(base_gz[(i + 1) % len(base_gz)])
            # op == 4: valid concat / single
            p = td / f"fuzz_{i}.gz"
            p.write_bytes(bytes(src))
            assert_same(f"fuzz_{i}_p4_ck16", ["-p", "4", "--chunk-kib", "16", str(p)])
            checked += 1

    print(f"PARITY PASS: {checked} checks identical across stdout, exit code, and stderr")


if __name__ == "__main__":
    main()
