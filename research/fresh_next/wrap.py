"""Generate a single >4 GiB member without holding its plaintext in RAM."""

import hashlib, sys, zlib
from pathlib import Path

z = zlib.compressobj(1, wbits=31)
p = Path(sys.argv[1])
block = b"z" * (1 << 20)
with p.open("xb") as f:
    for _ in range(4096):
        f.write(z.compress(block))
    f.write(z.compress(b"!" * 123))
    f.write(z.flush())
print(zlib.ZLIB_RUNTIME_VERSION, p.stat().st_size, hashlib.sha256(p.read_bytes()).hexdigest())
