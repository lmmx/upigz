"""Fresh errors and peak RSS when a valid body is followed by a forged size.

Run after pressure.py. No machine-wide settings or decoder-internal hooks.
"""

import gzip
import os
import random
import resource
import struct
import subprocess as sp
from pathlib import Path

lab = Path(os.environ["LAB"])
raw = (lab / "own.raw").read_bytes() + random.Random(17).randbytes(2 << 20)
src = gzip.compress(raw, compresslevel=6, mtime=0)
assert len(src) * 1032 > 2**32
print("arm workers size_hint limit_mib status peak_kib faults outcome", flush=True)


# Limiting the child makes the 4 GiB allocation impossible but leaves enough
# space for successful startup and actual output. A zero limit means normal.
def limits():
    """Limit the child address space only when requested."""
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    if bound:
        resource.setrlimit(resource.RLIMIT_AS, (bound << 20,) * 2)


for n in [4, 20]:
    for size in [0, 1, len(raw), len(raw) + 1, 512 << 20, 2**32 - 1]:
        path = lab / "forged.gz"
        path.write_bytes(src[:-4] + struct.pack("<I", size))
        for bound in [0, 3200]:
            for arm in ["base", "hint", "share"]:
                out, err = lab / "forged.out", lab / "forged.err"
                result = sp.check_output(
                    [lab / "launch", out, err, lab / (arm + "-pressure"), path, str(n), "fresh"],
                    preexec_fn=limits,
                    text=True,
                )
                code, _, _, rss, faults = map(int, result.split())
                reason = err.read_text().strip().replace(" ", "_")
                print(arm, n, size, bound, code, rss, faults, reason or "exact", flush=True)
                if size == len(raw):
                    assert code == 0 and out.read_bytes() == raw
                else:
                    assert (
                        code == 3
                        and out.stat().st_size == 0
                        and reason == "invalid_gzip_data:_ISIZE_mismatch"
                    )
