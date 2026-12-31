"""Matched VM screen, using the History API driver verbatim and qualification launcher."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
from random import Random
import statistics as st
import subprocess
import tempfile
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench/qual_0_1_4_v2"))
from protocol import CORPORA

sys.path.insert(0, str(ROOT / "research/resource_model/scripts"))
from bench_stream import t_crit


def sha(path):
    """Hash a binary or corpus before use."""
    with path.open("rb") as h:
        return hashlib.file_digest(h, "sha256").hexdigest()


def measure(work, image, corpus, contract, n, tmp, check):
    """Run one unmodified public call and verify either bytes or the timing record."""
    dest = tmp / "out" if check else "/dev/null"
    err = tmp / "err"
    data = work / "corpus"
    cmd = [
        work / "bin/launch",
        dest,
        err,
        work / "bin" / image,
        data / (corpus + ".gz"),
        str(n),
        contract,
        "check" if check else "time",
    ]
    code, wall, cpu, rss, faults = map(
        int, subprocess.check_output(cmd, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"}).split()
    )
    if code:
        raise RuntimeError((cmd, code, err.read_text()))
    if check:
        subprocess.run(["cmp", dest, data / (corpus + ".raw")], check=True)
        return True
    count, call = map(int, err.read_text().split())
    if count != CORPORA[corpus]["decoded_bytes"] or not 0 < call <= wall:
        raise RuntimeError((cmd, count, call, wall))
    return [call, wall, cpu, rss, faults]


def interval(logs):
    """Exponentiate a Student interval on mirrored log ratios."""
    m = st.mean(logs)
    h = t_crit(len(logs) - 1) * st.stdev(logs) / math.sqrt(len(logs))
    return [round(math.exp(v), 5) for v in (m, m - h, m + h)]


def score(rows):
    """Score each arm against the corresponding observation of the baseline."""
    out = {}
    for name in rows:
        if name == "base":
            continue
        result = {}
        for col, field in enumerate(["call", "lifetime", "lifetime_cpu", "peak", "minflt"]):
            logs = [
                math.log(a[col] / b[col]) for a, b in zip(rows[name], rows["base"], strict=True)
            ]
            result[field] = interval(
                [(a + b) / 2 for a, b in zip(logs[::2], logs[1::2], strict=True)]
            )
        result["rss_mib"] = round(st.median(x[3] for x in rows[name]) / 1024, 2)
        out[name] = result
    return out


def main():
    """Verify the corpus and executable identities and run a mirrored screen."""
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("variants", nargs="+")
    p.add_argument("--layouts", nargs="+", default=["D", "J"])
    p.add_argument("--cells", nargs="+", default=["wd-256:stream:20"])
    p.add_argument("--pairs", type=int, default=6)
    p.add_argument("--seed", type=int, default=631)
    p.add_argument("--aa", action="store_true")
    args = p.parse_args()
    w = args.work
    rng = Random(args.seed)
    cells = [
        (f, c, int(n), l) for l in args.layouts for f, c, n in (s.split(":") for s in args.cells)
    ]
    names = ["base"] + args.variants + (["dup"] if args.aa else [])

    def image(a, l):
        return f"{'base' if a == 'dup' else a}-{l}"

    bins = {image(a, l) for a in names for l in args.layouts}
    hashes = {b: sha(w / "bin" / b) for b in sorted(bins)}
    for f in {x[0] for x in cells}:
        for suffix, field in ((".gz", "gzip_sha256"), (".raw", "decoded_sha256")):
            if sha(w / "corpus" / (f + suffix)) != CORPORA[f][field]:
                raise ValueError("changed input")
    with tempfile.TemporaryDirectory(dir=w) as temp, args.out.open("x") as file:
        tmp = Path(temp)

        def emit(x):
            print(json.dumps(x, separators=(",", ":")), file=file, flush=True)

        emit(
            dict(
                hashes=hashes,
                cpus=sorted(os.sched_getaffinity(0)),
                seed=args.seed,
                pairs=args.pairs,
                columns=["call_ns", "life_ns", "life_cpu_us", "rss_kib", "faults"],
            )
        )
        for f, c, n, l in cells:
            for a in names:
                if a != "dup":
                    measure(w, image(a, l), f, c, n, tmp, True)
                    emit(dict(check=[f, c, n, l, a], equal=True))
        print(f"All {len(cells) * (len(args.variants) + 1)} outputs exact", flush=True)
        for f, c, n, l in cells:
            rows = {a: [] for a in names}
            key = [f, c, n, l]
            for i in range(args.pairs):
                order = names.copy()
                rng.shuffle(order)
                for j, arm in enumerate(order + order[::-1]):
                    row = measure(w, image(arm, l), f, c, n, tmp, False)
                    rows[arm].append(row)
                    emit([key, i, j, arm, row])
            scores = score(rows)
            emit(dict(cell=key, scores=scores))
            print(
                key,
                "base ms",
                round(st.geometric_mean(x[0] for x in rows["base"]) / 1e6, 2),
                "rss",
                round(st.median(x[3] for x in rows["base"]) / 1024, 2),
                flush=True,
            )
            for name, x in scores.items():
                print(
                    name,
                    x["call"],
                    "life",
                    x["lifetime"][0],
                    "cpu",
                    x["lifetime_cpu"][0],
                    "rss",
                    x["rss_mib"],
                    flush=True,
                )
        if hashes != {b: sha(w / "bin" / b) for b in sorted(bins)}:
            raise RuntimeError("changed binary")


if __name__ == "__main__":
    main()
