"""Audit a saved pressure matrix, writer calls and checked error transcripts against #100."""

import argparse
from collections import Counter
import gzip
import json
from pathlib import Path
import subprocess

from guards import cells
from screen import CORPORA, ROOT, need

DATA = Path(__file__).resolve().parent / "data"
BASE = "8e0b991e24758fcd5c908270e6d4a004c84fb09d"


def identity(rev, tree):
    """Verify the source tree named in each output."""
    want = subprocess.check_output(["git", "rev-parse", rev + ":src"], cwd=ROOT, text=True).strip()
    need(want == tree, rev)


def checked(name, others):
    """Check the independent oracle, every error category and all pool decisions."""
    base = json.loads((DATA / "c1-check.jsonl").read_text().splitlines()[0])
    need(
        base["rev"] == BASE and base["invalid_calls"] == 26712 and len(base["admission"]) == 32,
        "reference",
    )
    identity(base["rev"], base["tree"])
    tests = [json.loads(row) for row in (DATA / (name + "-check.jsonl")).read_text().splitlines()]
    names = [name, *others]
    need(len(tests) == len(set(names)) == len(names), "test count")
    expected = {"base": [base["rev"], base["tree"]]}
    for label, x in zip(names, tests, strict=True):
        identity(x["rev"], x["tree"])
        need(
            set(x) == set(base)
            and all(x[k] == v for k, v in base.items() if k not in ("rev", "tree")),
            label,
        )
        print(
            label,
            "•",
            x["summary"],
            "•",
            x["invalid_calls"],
            "identical error calls •",
            len(x["admission"]),
            "retention cases",
        )
        expected[label] = [x["rev"], x["tree"]]
    return expected


def audit(name, expected):
    """Verify exact guard coverage, successful byte counts and matching refusals."""
    with gzip.open(DATA / (name + "-guards.jsonl.gz"), "rt") as stream:
        header = json.loads(next(stream))
        rows = [json.loads(row) for row in stream]
    arms = list(header["arms"])
    need(arms[0] == "base" and name in arms and header["arms"]["base"][0] == BASE, "baseline")
    need(header["arms"] == expected, "checked source")
    for pair in header["arms"].values():
        identity(*pair)
    need(header["layouts"] == "dj" and header["guards"] == ["writers", "memory"], "scope")
    lengths = {f: spec["decoded_bytes"] for f, spec in CORPORA.items()}
    lengths["multi"] = sum(lengths.values())
    counts = Counter()
    i = 0
    for layout in header["layouts"]:
        for arm in arms:
            op, a, l, h, probes = rows[i]
            i += 1
            need((op, a, l) == ("writers", arm, layout) and len(bytes.fromhex(h)) == 32, "writers")
            want = []
            for file in ("wd-256", "silesia"):
                n = lengths[file]
                for t in (1, 4, 10, 16, 20):
                    for j, pos in enumerate((0, 32767, 32768, 262145, n // 2, n - 1)):
                        kind = "BrokenPipe" if j % 2 == 0 else "WriteZero"
                        want.append(f"{file},{t},{pos},{kind},true,true,{n}")
            need(probes == want, "writer probe set")
            counts["failures_recovered"] += len(probes)
        op, l, hashes = rows[i]
        i += 1
        need(
            (op, l) == ("memory", layout)
            and list(hashes) == arms
            and all(len(bytes.fromhex(v)) == 32 for v in hashes.values()),
            "memory",
        )
        for key in cells():
            ref = rows[i]
            for arm in arms:
                row = rows[i]
                i += 1
                need(row[:6] == [arm, layout, *key], row)
                need(row[6:] == ref[6:], ("different result", ref, row))
                status, size, error = row[6:]
                if status == 0:
                    need(not error and size == (0 if key[1] == "shared" else lengths[key[0]]), row)
                    counts["success"] += 1
                else:
                    need(status == 1 and "out of memory" in error and size == 0, row)
                    counts["clean_oom"] += 1
    need(i == len(rows), "unexpected records")
    print(name, "•", dict(counts), "across", arms, "• all statuses and sizes agree")


def growth(name, expected):
    """Check preservation of exact returned lengths and capacities on all growth cases."""
    lines = (DATA / (name + "-growth.jsonl")).read_text().splitlines()
    heads = json.loads(lines[0])
    need(heads["base"][0] == BASE and heads == expected, "growth heads")
    arms = list(heads)
    for pair in heads.values():
        identity(*pair)
    cases = []
    for f, spec in CORPORA.items():
        n = spec["decoded_bytes"]
        cases.append((f, 4, 840, n, 1))
        cases.append((f + "-prefix", 4, 840, n + 65536, 3))
    total = sum(v["decoded_bytes"] for v in CORPORA.values())
    for workers in (1, 4, 10, 16, 20):
        cases.append(("triple", workers, 3000, 257 << 20, 1))
        cases.append(("multi", workers, 3000, total, 1))
    i = 1
    for layout in "dj":
        for f, workers, mib, n, count in cases:
            for j in range(count):
                caps = set()
                for arm in arms if j % 2 == 0 else arms[::-1]:
                    row = json.loads(lines[i])
                    i += 1
                    need(row[:-1] == [layout, f, workers, mib, j, arm, 0, n], row)
                    prefix, cap = row[-1].split()
                    need(prefix == "capacity" and int(cap) >= n, row)
                    caps.add(cap)
                need(len(caps) == 1, (f, workers, caps))
    need(i == len(lines), "unexpected growth row")
    print(name, "•", i - 1, "growth calls • matching capacities and lengths")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("arm")
    p.add_argument("others", nargs="*")
    args = p.parse_args()
    expected = checked(args.arm, args.others)
    audit(args.arm, expected)
    if (DATA / (args.arm + "-growth.jsonl")).exists():
        growth(args.arm, expected)
