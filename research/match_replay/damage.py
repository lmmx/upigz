"""damage.py WORK: 0.1.8's command and R1's on damaged files, 2 and 4 workers: same output, message and status."""
import collections, hashlib, random, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
import gzip, os
work = sys.argv[1]; rng = random.Random(8)
with gzip.open(f"{work}/corpus/silesia.gz") as f: text = f.read(3_000_000)
with gzip.open(f"{work}/corpus/wd-256.gz") as f: text += f.read(3_000_000)
seeds = [gzip.compress(text[a:a + n], l, mtime=0) for a, n in ((0, 1_500_000), (2_000_000, 2_500_000), (4_000_000, 1_900_000)) for l in (1, 6, 9)]
def case(i):
    r = random.Random(i); b = bytearray(r.choice(seeds)); k = r.randrange(4)
    if k == 0: del b[r.randrange(len(b)):]
    elif k == 1: b[r.randrange(10, len(b))] ^= 1 << r.randrange(8)
    elif k == 2: b[r.randrange(10, len(b)):][:0]; p = r.randrange(10, len(b) - 64); b[p:p + 64] = r.randbytes(64)
    else: p = r.randrange(10, len(b) - 9); del b[p:p + r.randrange(1, 9)]
    with tempfile.NamedTemporaryFile(suffix=".gz") as t:
        t.write(b); t.flush(); out = []
        for p in ("2", "4"):
            for a in ("base", "r1"):
                x = subprocess.run([f"{work}/build/{a}-d/target/release/upigz", "-p", p, "--chunk-kib", "64", t.name] if CHUNK else [f"{work}/build/{a}-d/target/release/upigz", "-p", p, t.name], capture_output=True)
                out.append((x.returncode, x.stderr, hashlib.sha256(x.stdout).digest(), len(x.stdout)))
        return out[0] == out[1] and out[2] == out[3], out[0][0], out[0][1][-60:].replace(t.name.encode(), b"F")
CHUNK = "--chunk-kib" in subprocess.run([f"{work}/build/base-d/target/release/upigz", "--help"], capture_output=True, text=True).stdout
with ThreadPoolExecutor(4) as ex: res = list(ex.map(case, range(2000)))
print("chunk option", CHUNK, "cases", len(res), "different", [i for i, r in enumerate(res) if not r[0]][:20]); print(collections.Counter((r[1], r[2]) for r in res).most_common(8))
