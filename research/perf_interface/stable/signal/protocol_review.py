"""Check CP64's registry, digest and signed contrasts with no probe execution."""

from hashlib import sha256
import json
from math import isclose
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
MACHINERY = "ccb11d5b213bb4268e4c02d377e051f8ba111cbddd490069d081dc834a38e6ca"
ORDER = "33abf53cfd9172cb9fffb40df1030f2a96ce802ec6c8fa3482140bc9f6408eec"
FILES = """cache/chase.c cpu/probe.c signal/probe.c mix.c ../independent_i9/probe.c
cpu/trial.py signal/check.py audit39.py interface.py panel.py VALIDATION.md
../independent_i9/recipe.py protocol.py CALIBRATION.md test_protocol.py""".split()


def digest(value):
    return sha256(json.dumps(value, separators=(",", ":"), sort_keys=True).encode()).hexdigest()


def registry():
    """Translate the written proposal without importing the program under review."""
    groups = {}

    def add(family, policy, n, k, count=0, warm=0, seed=0, layout="spread"):
        key = "/".join(map(str, [family, policy, n, k, count, warm, seed, 0, layout]))
        groups[key] = {"queue": "ABO", "cache": "ABO", "cpu": "ABEX"}.get(family, "AB")

    for n in (0, 1, 4):
        for k, waves in [(131072, 64), (2097152, 16)]:
            add("cpu", "yield" if n else "raw", n, k, waves)
    for n in (1, 2, 4, 10, 20):
        for layout in (["spread", "packed"] if n in [2, 10] else ["spread"]):
            for k in (128, 1024, 8192):
                add("cache", "huge" if k == 128 else "base", n, k,
                    1 << (23 if k == 128 else 20), 0, 6201, layout)
    for n in (1, 4, 10, 20):
        for k in (4096, 65536):
            add("queue", "signal", n, k, 6400, 800)
            if n > 1:
                add("queue", "broadcast", n, k, 6400, 800)
            for mode in ("inside", "outside", "allocate"):
                add("mix", mode, n, k, 1200, 200, 6202)
        for mode in ("base", "huge"):
            for stripe in range(2 if n > 1 else 1):
                add("pages", mode, n, stripe)
    return groups


def inspect():
    source = {f: sha256((ROOT / f).read_bytes()).hexdigest() for f in FILES}
    if digest(source) != MACHINERY:
        raise ValueError("CP64 source digest")
    groups = registry()
    rows = []
    for block in range(24):
        def rank(key):
            return digest([6203, block // 2, key])

        direction = bool(block % 2)
        for key in sorted(groups, key=rank, reverse=direction):
            for arm in sorted(groups[key], key=lambda a: rank([key, a]), reverse=direction):
                rows.append([block, key, arm])
    if len(groups) != 79 or len(rows) != 4920 or digest(rows) != ORDER:
        raise ValueError("CP64 schedule digest")
    print("Independent source and schedule match CP64")


def perturb(key, raw, factor):
    family, mode, n, k, count, *_, layout = key.split("/")
    if mode in ("broadcast", "inside", "allocate"):
        d = int(count) * (1 if mode != "allocate" else -1)
        wall, cpu = d, -5*d
    elif family == "cache" and layout == "packed":
        wall = int(count) // 1024
        cpu = -(int(count) // (1 << 20)) * 1000
    elif family == "pages":
        # First phase only. The stripe perturbation is half the contiguous one.
        wall, cpu = (4096, -4000) if int(k) else (8192, -8000)
    else:
        return
    for i, d in enumerate((wall, wall, cpu, cpu)):
        raw[i] += factor*d
    if family == "cache" and raw[10]:
        raw[10], raw[11] = int(n)*raw[0], raw[2]
    if family == "queue" and raw[12]:
        raw[13] = 40000


def expected(label):
    left, right = label.split(" - ")
    if left.startswith(("queue/broadcast/", "mix/inside/")):
        wall, cpu = 1, -5
    elif left.startswith("mix/allocate/"):
        wall, cpu = -2, 10
    elif left.startswith("cache/") and "/packed/" in left and "/spread/" in right:
        wall, cpu = 1 / 1024, -1000 / (1 << 20)
    elif left.startswith("pages/"):
        multiple = 1 if int(left.split("/")[3]) else 2
        if "/first/" in right:
            multiple = -1
        wall, cpu = multiple * 4096 / (80 << 20), -multiple * 4000 / (80 << 20)
    else:
        raise ValueError(label)
    scale = wall if label.endswith("/wall") else cpu
    # Third, midpoint and tenth of -5, ..., +6. Negative scales reverse order.
    return sorted([scale*x for x in (-3, 0.5, 4)])


def main():
    inspect()
    sys.path.insert(0, str(ROOT))
    import test_protocol as fixture

    p = fixture.p
    design = json.loads((ROOT / "design.json").read_text())
    if p.plan() != design or design["order_sha256"] != ORDER or design["machinery"] != MACHINERY:
        raise ValueError("machine-readable plan differs")
    meta, rows = fixture.fixture()
    for row in rows:
        if len(row) == 8:
            b = row[0]
            # Equal and opposite perturbations cancel only after mirroring.
            perturb(row[1], row[6], b//2 - 5 + (1 if b % 2 else -1))
    result = p.validate(meta, rows, fixture.REVISION, MACHINERY)
    p.require(result["quality_pass"] and not result["release"], "fixture and hold")
    p.require(len(result["paired"]) == 96, "contrasts")
    for label, observed in result["paired"].items():
        p.require(all(isclose(x, y, rel_tol=1e-14) for x, y in
                      zip(observed, expected(label), strict=True)), label)
    print("Verified 96 signed synthetic contrasts and mirrored order statistics, HOLD")


if __name__ == "__main__":
    main()
