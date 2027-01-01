"""check.py SEED SECONDS: the command of two builds, on files long enough to be read in pieces.

/root/w/t/{base,cand}/release/upigz must agree on exit status, output and error text. Seed 0 is the
files that the bounded file input got wrong; the others are random, and a third of them damaged."""

import gzip, hashlib, os, random, subprocess, sys, tempfile, time, zlib

import deflate, zopfli.gzip

seed, end = int(sys.argv[1]), time.time() + float(sys.argv[2])
R = random.Random(seed)
S = open("/root/w/sil/silesia.tar", "rb").read()
W = open("/root/w/corpus/wd-256.json", "rb").read(200 << 20)
tmp = tempfile.mkdtemp()
p = f"{tmp}/x.gz"
n = bad = pieces = 0


def run(v, a, stdin=False):
    exe = f"/root/w/t/{v}/release/upigz"
    f = open(p, "rb") if stdin else subprocess.DEVNULL
    r = subprocess.run([exe, *a, "-" if stdin else p], stdin=f, capture_output=True, timeout=100)
    return r.returncode, hashlib.sha256(r.stdout).digest(), len(r.stdout), r.stderr


def check(name, g, want=None):
    global n, bad, pieces
    open(p, "wb").write(g)
    n += 1
    pieces += len(g) >= 4 << 20
    for t in R.sample([2, 3, 4, 7, 10, 20], 3):
        a = ["-p", str(t)]
        if R.random() < 0.3:
            a += ["--chunk-kib", str(R.choice([16, 64, 256, 1024]))]
        b, c = run("base", a), run("cand", a)
        if b[0]:  # how much was written before an error was met is a race, in both
            b, c = (b[0], b[3]), (c[0], c[3])
        if b != c or (want is not None and c[1] != want):
            bad += 1
            open(f"/root/w/fail-{seed}-{n}.gz", "wb").write(g)
            print("DIFFERS", name, a, len(g), b, c, flush=True)


def z(b, level, m=8, s=0):
    c = zlib.compressobj(level, 8, 31, m, s)
    return c.compress(b) + c.flush()


if seed == 0:
    sha = lambda b: hashlib.sha256(b).digest()
    text = bytes(R.choices(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijkl", k=8_000_000))
    small, noise = gzip.compress(b"hi\n", mtime=0), R.randbytes(40_000_000)
    mix = b"".join(R.randbytes(700_000) + S[i * 700_000 : (i + 1) * 700_000] for i in range(28))
    for level in (1, 6, 9, 12):
        check(f"long blocks, libdeflate {level}", small + deflate.gzip_compress(text, level), sha(b"hi\n" + text))
    zop = text[:6_500_000]
    check("long blocks, zopfli", small + zopfli.gzip.compress(zop, numiterations=1), sha(b"hi\n" + zop))
    check("stored, libdeflate mix", deflate.gzip_compress(mix, 6), sha(mix))
    check("stored, gzip mix", z(mix, 6), sha(mix))
    check("stored, libdeflate", deflate.gzip_compress(noise, 6), sha(noise))
    check("stored, zlib 0", z(noise, 0), sha(noise))
    check("stored, zlib 6 m9", z(noise, 6, 9), sha(noise))
    check("two members", deflate.gzip_compress(mix, 6) + deflate.gzip_compress(text, 6), sha(mix + text))
    check("zeros after", z(mix, 6) + bytes(100))
    check("all zeros", bytes(10 << 20))
else:
    while time.time() < end:
        size = int(10 ** R.uniform(6.7, 7.6))
        k = R.choice([1, 1, 2, 5, 300])
        raw = []
        for _ in range(k):
            src, m = R.choice([S, W]), size // k
            at = R.randrange(len(src) - m)
            raw.append(src[at : at + m] if R.random() < 0.8 else R.randbytes(m))
        enc = lambda b: R.choice([lambda: deflate.gzip_compress(b, R.choice([1, 6, 9])), lambda: z(b, R.choice([0, 1, 6]), R.choice([1, 8, 9]), R.choice([0, 0, 2, 4]))])()
        g = bytearray(b"".join(map(enc, raw)))
        want = hashlib.sha256(b"".join(raw)).digest()
        if R.random() < 0.35:
            want, kind = None, R.randrange(3)
            if kind == 0:
                del g[R.randrange(len(g)) :]
            elif kind == 1:
                g[R.randrange(len(g))] ^= 1 << R.randrange(8)
            else:
                g += R.randbytes(R.randint(1, 40))
        check("random", bytes(g), want)
os.remove(p)
os.rmdir(tmp)
print(f"seed {seed}: {n} files, {pieces} of them read in pieces, {bad} differ")
