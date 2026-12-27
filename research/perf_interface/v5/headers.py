"""Count first-byte matches in the retained member-header search. No stopwatch or subprocess."""
from __future__ import annotations

import argparse
from pathlib import Path

from .inputs import EVIDENCE, check, guard, manifest, write
from .observe import need

WIDTHS = (256, 2048, 8192, 32768, 65536)


def body_offset(gz):
    need(gz[:3] == b"\x1f\x8b\x08", "invalid gzip")
    f = gz[3]
    i = 10
    if f & 4:
        i += 2 + int.from_bytes(gz[i:i+2], "little")
    for bit in (8, 16):
        if f & bit:
            i = gz.index(b"\0", i)+1
    return i + 2*bool(f & 2)


def count(gz, start, end):
    hi = min(end, len(gz)-18)
    return max(0, hi-start), gz.count(b"\x1f", start, hi)


def calibration(gz):
    """Reproduce search.rs interval selection for header stages only."""
    start = body_offset(gz)
    result = {}
    for width in WIDTHS:
        group = (len(gz)-8-start)//width
        if group < 3:
            continue
        n = min(group, max(8, (1 << 22)//width))
        jobs = [start + (i*group//n)*width for i in range(n)]
        scanned, triggers = map(sum, zip(*(count(gz, s, s+width) for s in jobs)))
        result[str(width)] = dict(n=n, scanned=scanned, triggers=triggers)
    return result


def segments(gz, cb):
    # Both retained finders scan the first chunk before the remaining body.
    # W6 claims the remainder in 256 KiB stripes. W5 does all of them serially.
    start = body_offset(gz)
    rest = start+cb
    span = 1 << 18
    return [count(gz, start+8, rest+8)] + [
        count(gz, i, i+span) for i in range(rest, len(gz), span)]


def collect(data, evidence):
    from .geometry import load
    inputs = manifest()
    train = guard(inputs)
    required = {}
    for name, route, cb in load(evidence/"geometry.jsonl"):
        if route in ("w5", "w6", "split"):
            required.setdefault(name, set()).add(cb)
    trained, observed = {}, {}
    for name in sorted(set(train) | set(required)):
        meta = inputs[name]
        p = data / meta["filename"]
        check(p, meta)
        raw = p.read_bytes()
        if name in train:
            trained[name] = calibration(raw)
        else:
            observed[name] = {str(cb): segments(raw, cb) if cb else [count(raw, body_offset(raw)+8, len(raw))]
                              for cb in sorted(required[name])}
    write(evidence/"calibration/headers.json", trained)
    write(evidence/"headers.json", observed)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("data", type=Path)
    p.add_argument("--evidence", type=Path, default=EVIDENCE)
    args = p.parse_args()
    collect(args.data, args.evidence)
