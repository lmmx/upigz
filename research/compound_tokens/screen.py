"""Exact checks and mirrored public calls using the #100 release binaries and caller."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench/qual_0_1_6"))
from qual import CORPORA, PIN, SMALL, command, launch, need

SOURCES = dict(CORPORA)
for name, whole in SMALL.items():
    SOURCES[name] = dict(CORPORA[whole], gzip_sha256=PIN["small"][name], gzip_bytes=None)

GRIDS = {
    "all": [
        (f, c, t) for t in (4, 16, 20, 10, 1) for c in ("stream", "fresh", "cli") for f in CORPORA
    ],
    "one": [(f, c, 1) for f in CORPORA for c in ("stream", "fresh", "cli")],
    "members": [(f, c, 1) for f in SMALL for c in ("stream", "fresh", "cli")],
    "goals": [("wd-256", "stream", 16), ("wd-256", "fresh", 20)],
    "probe": [
        (f, c, t) for f in CORPORA for c, t in (("stream", 4), ("stream", 16), ("fresh", 20))
    ],
}
GRIDS["candidate"] = GRIDS["probe"] + [(f, "fresh", 4) for f in CORPORA]
GRIDS["targets"] = [(f, c, t) for f in CORPORA for c, t in (("stream", 16), ("fresh", 20))]
GRIDS["threshold"] = GRIDS["probe"] + [("wd-256", "fresh", 10)]
GRIDS["wake"] = [
    (f, c, t)
    for f in CORPORA
    for c, t in (("fresh", 10), ("fresh", 16), ("fresh", 20), ("stream", 16))
]
GRIDS["ordinary"] = [(f, c, t) for f, c, t in GRIDS["all"] if c != "cli"]
LAYOUTS = {key: "g" if key == "ordinary" else "dj" for key in GRIDS}
COLS = "wall_ns cpu_ns rss_kib faults process_ns process_cpu_ns process_faults drop_ns retained_kib".split()


def digest(path):
    """Hash a full input or executable."""
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def order(seed, key, arms, r):
    """Shuffle all arms once and mirror the order within this pair."""
    items = arms.copy()
    random.Random(f"{seed}/{key}/{r}").shuffle(items)
    return items + items[::-1]


def run():
    """Run every requested check with the pinned inputs and callers."""
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("arms", nargs="+")
    p.add_argument("--grid", choices=GRIDS, default="all")
    p.add_argument("--cells", nargs="+", help="override grid with file:contract:workers triples")
    p.add_argument("--pairs", type=int, default=4)
    p.add_argument("--seed", type=int, required=True)
    p.add_argument("--layouts", default="dj")
    a = p.parse_args()
    need("base" in a.arms and len(set(a.arms)) == len(a.arms) >= 2, "arms")
    work = a.work.resolve()
    bins = work / "bin"
    names = [n for n in a.arms if n != "dup"]
    ids = {n: (bins / (n + ".id")).read_text().split() for n in names}
    need(ids["base"][0] == "8e0b991e24758fcd5c908270e6d4a004c84fb09d", "wrong baseline")
    if a.grid == "ordinary":
        need(a.layouts == "g" and a.cells is None, "generic API layout")
    cells = GRIDS[a.grid]
    if a.cells:
        cells = [(f, c, int(t)) for f, c, t in (k.split(":") for k in a.cells)]
    keys = [(f, c, t, l) for f, c, t in cells for l in a.layouts]
    need(len(set(keys)) == len(keys), "duplicate cell")

    paths = {"launch": bins / "launch"}
    for f, c, t, l in keys:
        for n in names:
            b = f"{'' if c == 'cli' else 'api-'}{n}-{l}"
            paths[b] = bins / b
        for suff, field in ((".gz", "gzip"), (".raw", "decoded")):
            file = work / "corpus" / (f + suff)
            if file.name not in paths:
                paths[file.name] = file
                need(
                    SOURCES[f][field + "_bytes"] in (None, file.stat().st_size)
                    and digest(file) == SOURCES[f][field + "_sha256"],
                    str(file),
                )
    hashes = {b: digest(path) for b, path in paths.items()}

    with tempfile.TemporaryDirectory(dir=work) as scratch, a.output.open("x") as out:
        err = Path(scratch) / "err"
        dest = Path(scratch) / "out"

        def emit(row):
            print(json.dumps(row, separators=(",", ":")), file=out, flush=True)

        def invoke(k, arm, check):
            f, c, t, l = k
            cmd = command(
                bins,
                None,
                work / "corpus" / (f + ".gz"),
                c,
                l,
                arm,
                t,
                "check" if check else "sample",
            )
            (status, wall, us, rss, flt), said = launch(
                bins, dest if check else os.devnull, err, cmd
            )
            need(status == 0, f"failed {k} {arm} {status} {said[:500]}")
            if check:
                need(not said, "output error")
                subprocess.run(["cmp", dest, work / "corpus" / (f + ".raw")], check=True)
                return
            if c == "cli":
                need(not said, "unexpected stderr")
                return [wall, us * 1000, rss, flt, wall, us * 1000, flt, wall, 0]
            size, call, drop, cpu, faults, _, _, _, retained, _, _, _ = map(int, said.split())
            need(
                size == SOURCES[f]["decoded_bytes"] and 0 < call <= drop <= wall and cpu > 0,
                "API clock or output",
            )
            return [call, cpu, rss, faults, wall, us * 1000, flt, drop, retained]

        emit(
            dict(
                keys=keys,
                ids=ids,
                arms=a.arms,
                seed=a.seed,
                pairs=a.pairs,
                cols=COLS,
                hashes=hashes,
                start=time.time(),
                cpu=sorted(os.sched_getaffinity(0)),
                model=next(
                    x
                    for x in Path("/proc/cpuinfo").read_text().splitlines()
                    if x.startswith("model name")
                ),
                kernel=platform.release(),
                quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
            )
        )
        for k in keys:
            for n in names:
                invoke(k, n, True)
                emit(["exact", k, n])
        print(len(keys) * len(names), "exact checks", flush=True)
        for k in keys:
            for r in range(a.pairs):
                for n in order(a.seed, k, a.arms, r):
                    emit(["sample", k, r, n, invoke(k, n, False)])
            print(k, flush=True)
        need(hashes == {b: digest(path) for b, path in paths.items()}, "input or binary changed")
        emit(dict(end=time.time()))


if __name__ == "__main__":
    run()
