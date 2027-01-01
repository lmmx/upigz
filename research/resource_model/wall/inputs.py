"""Generate the split and import untimed semantic counts. Python 3.12, GNU gzip."""
import hashlib
import json
import random
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "bench"))
from qual_0_1_5.protocol import CORPORA  # noqa: E402

M = 1 << 20
# Names (shape families), not thread cells, define the split.
TRAIN = ("tiny", "runs", "noise", "alphabet", "logs", "pages", "dna", "records", "joined", "blend")
TEST = ("zeros", "pixels", "hex", "events", "skew", "concat", "binary")
FIELDS = "stretch found out literals matches copied stored dynamic fixed raw_blocks sub goon".split()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def generate(name):
    r = random.Random("wall-015/" + name)
    noise = r.randbytes

    def words(n, alphabet):
        return noise(n).translate(bytes(alphabet[i % len(alphabet)] for i in range(256)))

    def records(n, fmt):
        rows = bytearray()
        while len(rows) < n:
            rows.extend(fmt % (r.randrange(100000), r.randrange(200), r.randrange(10)))
        return bytes(rows[:n])

    if name == "tiny":
        return [noise(65536)]
    if name == "runs":
        return [b"abc" * M]
    if name == "noise":
        return [noise(8 * M)]
    if name == "alphabet":
        return [words(10 * M, bytes(range(64)))]
    if name == "logs":
        return [records(14 * M, b'{"user":%d,"city":%d,"action":%d}\n')]
    if name == "pages":
        return [b"".join(noise(8192) * 2 for _ in range(1024))]
    if name == "dna":
        return [words(6 * M, b"ACGT")]
    if name == "records":
        return [records(24 * M, b"%05d/%03d/%d\n")]
    if name == "joined":
        return [noise(3 * M) for _ in range(3)]
    if name == "blend":
        return [(noise(M) + b"w" * M) * 4]
    if name == "zeros":
        return [bytes(5 * M)]
    if name == "pixels":
        return [b"".join(noise(4096) * 3 + bytes(4096) for _ in range(704))]
    if name == "hex":
        return [noise(7 * M + 71).hex().encode()]
    if name == "events":
        return [records(19 * M, b"<event id='%d'><tag>%d</tag><ok>%d</ok></event>\n")]
    if name == "skew":
        return [noise(4 * M) + b"1234567" * M + words(6 * M, bytes(range(32)))]
    if name == "concat":
        return [b"hi", words(4 * M, b"0123456789"), noise(5 * M), b"end" * M]
    if name == "binary":
        return [noise(2 * M + 193)]
    raise ValueError(name)


def prepare(s, name):
    path = s / (name + ".gz")
    if name in CORPORA:
        gz = path.read_bytes()
        raw = subprocess.check_output(["gzip", "-dc", path])
        spec = CORPORA[name]
        if (digest(gz), digest(raw)) != (spec["gzip_sha256"], spec["decoded_sha256"]):
            raise ValueError(name)
        members = 1
    else:
        parts = generate(name)
        members = len(parts)
        raw = b"".join(parts)
        gz = b"".join(subprocess.check_output(["gzip", "-6n"], input=p) for p in parts)
        path.write_bytes(gz)
    ref = s / (name + ".raw")
    ref.write_bytes(raw)
    chunks = {}
    trace = subprocess.check_output([s / "counts", path, ref], text=True)
    for line in trace.splitlines():
        size, n, *values = map(int, line.split())
        if n != members:
            raise ValueError(name)
        chunks.setdefault(str(size), []).append(values)
    return dict(c=len(gz), u=len(raw), isize=int.from_bytes(gz[-4:], "little"),
                members=members, gzip_sha256=digest(gz), decoded_sha256=digest(raw), chunks=chunks)


def validate(inputs):
    if set(inputs) != set(TRAIN + TEST + tuple(CORPORA)):
        raise ValueError("wrong split")
    for key in ("gzip_sha256", "decoded_sha256"):
        if len(set(x[key] for x in inputs.values())) != len(inputs):
            raise ValueError("duplicate file")
    for name, x in inputs.items():
        sizes = {str(M)}
        if x["members"] == 1 and x["c"] >= 6 * M:
            sizes.add(str(M // 4))
        if set(x["chunks"]) != sizes:
            raise ValueError(name)
        totals = set()
        for rows in x["chunks"].values():
            for row in rows:
                if (len(row) != len(FIELDS) or any(type(k) != int or k < 0 for k in row)
                        or row[2] != row[3] + row[5] + row[6]):
                    raise ValueError("invalid semantic counts")
            total = tuple(map(sum, zip(*rows)))
            if total[2] != x["u"]:
                raise ValueError(name)
            totals.add(total[2:10])
        if len(totals) != 1:
            raise ValueError("partition-dependent semantic totals")


if __name__ == "__main__":
    data = {k: prepare(Path(sys.argv[1]), k) for k in TRAIN + TEST + tuple(CORPORA)}
    validate(data)
    print(json.dumps(data, sort_keys=True))
