"""Replicate a narrow RLIMIT_AS race between two fresh callers, including duplicate controls."""

import argparse
from collections import Counter
import itertools
import json
from pathlib import Path
import subprocess

from guards import ENV, limit
from screen import CORPORA, order, digest, need
from verify_guards import BASE, identity


def keys():
    """Follow every high-worker case at 1,152 MiB regardless of first result."""
    return itertools.product("dj", CORPORA, (10, 16, 20))


def measure(work, arms, seed, pairs):
    """Use only the exact probe binaries and checked sources of the original matrix."""
    pins = {a: (work / "bin" / (a + ".id")).read_text().split() for a in arms}
    probes = {f"{a}-{l}": work / "bin" / f"overlap-{a}-{l}" for l in "dj" for a in arms}
    hashes = {k: digest(p) for k, p in probes.items()}
    print(json.dumps(dict(pins=pins, seed=seed, pairs=pairs, hashes=hashes)), flush=True)
    for l, f, t in keys():
        corpus = work / "corpus"
        for file, field in [(".gz", "gzip_sha256"), (".raw", "decoded_sha256")]:
            need(digest(corpus / (f + file)) == CORPORA[f][field], f)
        for i in range(pairs):
            for a in order(seed, (l, f, t), arms + ["dup"], i):
                name = "base" if a == "dup" else a
                prog = probes[f"{name}-{l}"]
                run = subprocess.run(
                    [prog, corpus / (f + ".gz"), str(t), corpus / (f + ".raw")],
                    env=ENV,
                    preexec_fn=limit(1152),
                    timeout=120,
                    text=True,
                    capture_output=True,
                )
                row = [l, f, t, i, a, run.returncode, run.stdout.strip(), run.stderr.strip()]
                print(json.dumps(row), flush=True)
                need(
                    run.returncode == 0
                    and not run.stderr
                    and run.stdout.strip() in ("ok ok", "ok oom", "oom oom"),
                    row,
                )
    need(all(digest(p) == hashes[k] for k, p in probes.items()), "probe drift")


def summarize(path, source):
    """Display each caller refusal count. Keep any original strict failure visible."""
    rows = [json.loads(row) for row in source.read_text().splitlines()]
    expected = {f"{a}-{k[0]}": h for k in rows[1:] if len(k) == 2 for a, h in k[1].items()}
    with path.open() as f:
        head = json.loads(next(f))
        need(head["pins"] == rows[0] and rows[0]["base"][0] == BASE, "arms")
        need(head["hashes"] == expected, "different binary")
        for pair in head["pins"].values():
            identity(*pair)
        names = [*rows[0], "dup"]
        total = Counter()
        print(
            "seed",
            head["seed"],
            "pairs",
            head["pairs"],
            "• clean refusals out of",
            4 * head["pairs"],
            "calls per column and row",
        )
        print("layout file workers", *names)
        for key in keys():
            n = Counter()
            for i in range(head["pairs"]):
                for a in order(head["seed"], key, names, i):
                    row = json.loads(next(f))
                    need(
                        row[:6] == [*key, i, a, 0]
                        and not row[7]
                        and row[6] in ("ok ok", "ok oom", "oom oom"),
                        row,
                    )
                    n[a] += row[6].count("oom")
            print(*key, *(n[a] for a in names))
            total.update(n)
        need(not f.read(), "extra row")
        print("totals out of", 48 * head["pairs"], *(total[a] for a in names))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("arms", nargs="*")
    p.add_argument("--seed", type=int, default=41607)
    p.add_argument("--pairs", type=int, default=3)
    p.add_argument("--source", type=Path)
    a = p.parse_args()
    if a.arms:
        measure(a.path.resolve(), a.arms, a.seed, a.pairs)
    else:
        summarize(a.path, a.source)
