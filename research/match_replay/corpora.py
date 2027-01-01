"""corpora.py WORK GZIP: wd-256 as 64 KiB members, and runs40, where most literal runs are 40 bytes."""
import gzip, hashlib, random, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
work, gz = sys.argv[1:]
one = lambda b: subprocess.run([gz, "-6", "-n", "-c"], input=b, capture_output=True, check=True).stdout
with gzip.open(f"{work}/corpus/wd-256.gz") as f: whole = f.read()
with ThreadPoolExecutor(4) as ex: parts = list(ex.map(one, (whole[i:i + 65536] for i in range(0, len(whole), 65536))))
open(f"{work}/corpus/wd-256-64k.gz", "wb").write(b"".join(parts))
rng = random.Random(40); words = [rng.randbytes(9) for _ in range(200)]
raw = b"".join(rng.randbytes(40) + rng.choice(words) for _ in range(2_000_000))
open(f"{work}/corpus/runs40.gz", "wb").write(one(raw))
for n, b in (("wd-256-64k", whole), ("runs40", raw)): open(f"{work}/corpus/{n}.sha256", "w").write(hashlib.sha256(b).hexdigest())
