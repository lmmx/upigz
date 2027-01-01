"""Replicate the 840 MiB fresh growth result with a duplicate and exact checked outputs."""

import argparse
from collections import Counter
import gzip
import json
from pathlib import Path
import subprocess
import tempfile

from guards import ENV, compare, limit, compile_probe
from growth import concat
from screen import CORPORA, order, digest, need
from verify_guards import BASE, identity

CORPUS = "wd-256"
T = 4
CAP = 840
SUCCESS = [0, 268450831, "capacity 536771236"]
REFUSED = [1, 0, "io OutOfMemory out of memory"]


def run(work, arms, seed, pairs, build, arena):
    """Run an independent, mirrored test on just the exposed configuration."""
    need(arms[0] == "base" and len(set(arms)) == len(arms), "arms")
    bins = work / "bin"
    pins = {a: (bins / (a + ".id")).read_text().split() for a in arms}
    need(pins["base"][0] == BASE, "release")
    gz = work / "corpus" / (CORPUS + ".gz")
    raw = work / "corpus" / (CORPUS + ".raw")
    need(
        digest(gz) == CORPORA[CORPUS]["gzip_sha256"]
        and digest(raw) == CORPORA[CORPUS]["decoded_sha256"],
        "source",
    )
    probes = {}
    for layout in "dj":
        for a in arms:
            p = bins / f"capacity-{a}-{layout}"
            if build or not p.exists():
                compile_probe(work, a, layout, "capacity")
            probes[p.name] = p
    hashes = {k: digest(v) for k, v in probes.items()}
    env = ENV.copy()
    if arena:
        env["MALLOC_ARENA_MAX"] = str(arena)
    with tempfile.TemporaryDirectory(dir=work) as d:
        temp = Path(d)
        prefix = temp / "x-64"
        prefix.write_bytes(b"x" * (64 << 10))
        first = temp / "x-64.gz"
        first.write_bytes(gzip.compress(prefix.read_bytes(), mtime=0))
        inp = concat(temp / "wd-256-added.gz", [first, gz])
        dest = temp / "out"
        print(
            json.dumps(
                dict(
                    pins=pins,
                    env=env,
                    seed=seed,
                    pairs=pairs,
                    hashes=hashes,
                    input=digest(inp),
                    bytes=inp.stat().st_size,
                )
            ),
            flush=True,
        )
        for layout in "dj":
            key = (layout, CORPUS + "-prefix", T, CAP)
            for i in range(pairs):
                for arm in order(seed, key, arms + ["dup"], i):
                    name = "base" if arm == "dup" else arm
                    program = probes[f"capacity-{name}-{layout}"]
                    with dest.open("wb") as out:
                        r = subprocess.run(
                            [program, inp, "capacity", str(T), str(SUCCESS[1])],
                            stdout=out,
                            stderr=subprocess.PIPE,
                            preexec_fn=limit(CAP),
                            env=env,
                            timeout=180,
                        )
                    outcome = [r.returncode, dest.stat().st_size, r.stderr.decode().strip()]
                    if outcome == SUCCESS:
                        compare([prefix, raw], dest, False)
                    print(json.dumps([*key, i, arm, *outcome]), flush=True)
                    need(outcome in (SUCCESS, REFUSED), outcome)
    need(all(digest(p) == hashes[k] for k, p in probes.items()), "binary drift")


def audit(path, original):
    """Verify order, outcomes and original executable digests and summarize both layouts."""
    with path.open() as f:
        header = json.loads(next(f))
        pins = header["pins"]
        names = [*pins, "dup"]
        hashes = header["hashes"]
        need(
            pins["base"][0] == BASE and all(len(bytes.fromhex(x)) == 32 for x in hashes.values()),
            "manifest",
        )
        need(set(hashes) == {f"capacity-{a}-{l}" for a in pins for l in "dj"}, "binaries")
        for p in pins.values():
            identity(*p)
        if original:
            for line in original.read_text().splitlines():
                h, name = line.split()
                need(h == hashes[name], "different probe " + name)
        print("seed", header["seed"], "pairs", header["pairs"], "environment", header["env"])
        print("clean refusals per", 2 * header["pairs"], "calls", *names)
        totals = Counter()
        for l in "dj":
            count = Counter()
            key = (l, CORPUS + "-prefix", T, CAP)
            for i in range(header["pairs"]):
                for a in order(header["seed"], key, names, i):
                    row = json.loads(next(f))
                    need(row[:6] == [*key, i, a] and row[6:] in (SUCCESS, REFUSED), row)
                    count[a] += row[6:] == REFUSED
            print(l, *(count[a] for a in names))
            totals.update(count)
        need(not f.read(), "unexpected row")
        print("both per", 4 * header["pairs"], *(totals[a] for a in names))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("arms", nargs="*")
    p.add_argument("--seed", type=int, default=51608)
    p.add_argument("--pairs", type=int, default=24)
    p.add_argument("--arena", type=int, default=0)
    p.add_argument("--build", action="store_true")
    p.add_argument("--original", type=Path)
    x = p.parse_args()
    if x.arms:
        run(x.path.resolve(), x.arms, x.seed, x.pairs, x.build, x.arena)
    else:
        audit(x.path, x.original)
