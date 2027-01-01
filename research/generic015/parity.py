"""Compare complete stdout on success and exact error/exit on malformed inputs."""

import gzip
import random
import subprocess
import sys
import zlib

rng = random.Random(15)
payload = rng.randbytes(1350000) + (b"abcd" * 80000)
normal = gzip.compress(payload, mtime=0)
small = gzip.compress(b"abc" * 1000, mtime=0)
fixed = zlib.compressobj(6, zlib.DEFLATED, 31, strategy=zlib.Z_FIXED)
cases = {
    "dynamic": (normal, payload),
    "stored": (gzip.compress(payload, compresslevel=0, mtime=0), payload),
    "fixed": (fixed.compress(payload) + fixed.flush(), payload),
    "several": (small + normal + small, b"abc" * 1000 + payload + b"abc" * 1000),
    "empty": (gzip.compress(b"", mtime=0), b""),
    "absent": (b"", None),
    "magic": (b"!" + normal[1:], None),
    "short": (normal[:8], None),
    "truncation": (normal[:-100], None),
    "flags": (normal[:3] + b"\xe0" + normal[4:], None),
    "reserved": (normal[:10] + b"\x07" + normal[11:], None),
    "trailer": (normal[:-1], None),
    "junk": (small + b"\x00", None),
    "crc": (normal[:-8] + bytes([normal[-8] ^ 1]) + normal[-7:], None),
    "isize": (normal[:-4] + bytes([normal[-4] ^ 1]) + normal[-3:], None),
    "bad_next": (small + normal[:-1], None),
}
arms = sys.argv[1:]
assert arms[0] == "g"
for opts in [[], ["-p1"], ["-p4"], ["-p4", "--chunk-kib", "64"]]:
    for name, (data, want) in cases.items():
        for arm in arms:
            res = subprocess.run(["./" + arm, *opts], input=data, capture_output=True, timeout=20)
            signature = (res.returncode, res.stderr)
            if want is not None:
                assert signature == (0, b"") and res.stdout == want, (arm, name, opts, signature)
            else:
                assert res.returncode > 0 and res.stderr, (arm, name, opts, signature)
            if arm == "g":
                reference = signature
            assert signature == reference, (arm, name, opts, reference, signature)
        print(
            ",".join(
                [
                    " ".join(opts) or "default",
                    name,
                    str(reference[0]),
                    reference[1].decode().strip(),
                ]
            )
        )
print(f"PASS {len(cases) * 4} cases per artifact, {arms}")
