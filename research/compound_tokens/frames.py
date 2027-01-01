"""Inspect decoder stack frames of actual Linux x86-64 binaries using their unwind info."""

import argparse
import json
from pathlib import Path
import re

from direct_shape import cmd
from screen import digest, need

MARK = "::tokens::TokenDecoder>::"


def inspect(binary):
    """Recover maximum rsp-based CFA offsets. Require a consistent rule for every selected frame."""
    symbols = {}
    for row in cmd("nm", "-CS", "--size-sort", binary).splitlines():
        if MARK not in row:
            continue
        start, size, kind, full = row.split(maxsplit=3)
        suffix = full.split(MARK)[1]
        if suffix not in ("run", "body", "batch", "batch::<false>", "batch::<true>"):
            continue
        need(kind.lower() == "t", full)
        address = int(start, 16)
        symbols[address, address + int(size, 16)] = suffix
    frames = {}
    key = None
    for row in cmd("readelf", "-wF", binary).splitlines():
        if " FDE " in row:
            pair = re.search(r" pc=([a-f\d]+)\.\.([a-f\d]+)", row)
            key = symbols.get(tuple(int(x, 16) for x in pair.groups())) if pair else None
        elif not row.strip():
            key = None
        elif key and re.match(r"^[0-9a-f]{16} ", row):
            rule = row.split()[1]
            need(rule.startswith("rsp+"), (key, rule))
            frames[key] = max(frames.get(key, 0), int(rule[4:]))
    need(set(frames) == set(symbols.values()) and "run" in frames and "body" in frames, binary)
    # These functions nest. The two specializations are alternatives.
    batch = max([0] + [v for k, v in frames.items() if k.startswith("batch")])
    total = frames["run"] + frames["body"] + batch
    return dict(sha256=digest(binary), offsets=frames, subtotal=total)


def collect(work, arms, layout):
    """Keep exact source identities and binary digests with each group of offsets."""
    results = {}
    for arm in arms:
        row = {"ids": (work / "bin" / (arm + ".id")).read_text().split()}
        for l in layout:
            for prefix in ["api-"] if l == "g" else ["api-", ""]:
                name = prefix + arm + "-" + l
                row[name] = inspect(work / "bin" / name)
        results[arm] = row
    print(json.dumps(results, indent=2, sort_keys=True))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("arms", nargs="+")
    p.add_argument("--layouts", choices=["dj", "g"], default="dj")
    a = p.parse_args()
    collect(a.work, a.arms, a.layouts)
