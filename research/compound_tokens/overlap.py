"""Force sharing of room and input by two fresh callers under address space pressure."""

import argparse
from collections import Counter
import itertools
import json
from pathlib import Path
import subprocess

from guards import ENV, compile_probe, limit
from screen import CORPORA, need, digest
from verify_guards import identity, BASE


def cases():
    """Repeat under ordinary, constrained and intentionally insufficient address space."""
    for f, t in itertools.product(CORPORA, (1, 4, 10, 16, 20)):
        for mib in (4096, 1152, 200) if t == 20 else (4096, 1152):
            yield f, t, mib


def measure(work, arms):
    """Check inputs, link against the exact same libraries, and keep all statuses."""
    corpus = work / "corpus"
    for f, v in CORPORA.items():
        need(
            digest(corpus / (f + ".gz")) == v["gzip_sha256"]
            and digest(corpus / (f + ".raw")) == v["decoded_sha256"],
            f,
        )
    print(
        json.dumps({a: (work / "bin" / (a + ".id")).read_text().split() for a in arms}), flush=True
    )
    for layout in "dj":
        probes = {a: compile_probe(work, a, layout, "overlap") for a in arms}
        print(json.dumps([layout, {a: digest(p) for a, p in probes.items()}]), flush=True)
        for i, (f, t, mib) in enumerate(cases()):
            for a in arms if i % 2 == 0 else arms[::-1]:
                run = subprocess.run(
                    [probes[a], corpus / (f + ".gz"), str(t), corpus / (f + ".raw")],
                    env=ENV,
                    capture_output=True,
                    text=True,
                    preexec_fn=limit(mib),
                    timeout=120,
                )
                row = [layout, f, t, mib, a, run.returncode, run.stdout.strip(), run.stderr.strip()]
                print(json.dumps(row), flush=True)
                need(
                    run.returncode == 0
                    and not run.stderr
                    and run.stdout.strip() in ("ok ok", "ok oom", "oom oom"),
                    row,
                )


def audit(path):
    """Require two exact outputs or two clean refusals in every process for every arm."""
    with path.open() as file:
        pins = json.loads(next(file))
        need(pins["base"][0] == BASE, "wrong control")
        for pair in pins.values():
            identity(*pair)
        counts = Counter()
        arms = list(pins)
        for layout in "dj":
            l, hashes = json.loads(next(file))
            need(
                l == layout
                and list(hashes) == arms
                and all(len(bytes.fromhex(h)) == 32 for h in hashes.values()),
                "probe hashes",
            )
            for i, (f, t, mib) in enumerate(cases()):
                status = "oom" if mib == 200 else "ok"
                for a in arms if i % 2 == 0 else arms[::-1]:
                    row = json.loads(next(file))
                    need(row == [layout, f, t, mib, a, 0, status + " " + status, ""], row)
                    counts[status] += 2
        need(not file.read(), "extra rows")
        print(arms, dict(counts))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("path", type=Path)
    p.add_argument("arms", nargs="*")
    a = p.parse_args()
    if a.arms:
        measure(a.path.resolve(), a.arms)
    else:
        audit(a.path)
