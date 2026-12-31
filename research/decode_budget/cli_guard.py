"""Read the 1T command diagnostic, comparing identical corpus calls on the two archived programs."""

import hashlib
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path


def assembly(binary, method):
    """Compare direct kernel shape after removing absolute addresses and RIP displacements."""
    symbols = subprocess.check_output(["nm", "-CS", binary], text=True)
    (line,) = [s for s in symbols.splitlines() if s.endswith("DirectScratch>::" + method)]
    start, size = (int(s, 16) for s in line.split()[:2])
    listing = subprocess.check_output(
        [
            "objdump",
            "-d",
            "-M",
            "intel",
            "--no-show-raw-insn",
            f"--start-address={start}",
            f"--stop-address={start + size}",
            binary,
        ],
        text=True,
    )
    norm = []
    for line in listing.splitlines():
        m = re.match(r"^\s*[a-f0-9]+:\s+(.*)$", line)
        if m is None:
            continue
        op = m[1].split("#")[0].strip()
        op = re.sub(r" [a-f0-9]+ <", " <", op)
        op = re.sub(r"\[rip[+-]0x[a-f0-9]+\]", "[rip]", op)
        norm.append(op)
    assert norm and len(norm) > 100
    return dict(
        start=hex(start),
        offset_mod_64=start % 64,
        size=size,
        instructions=len(norm),
        normalized_sha256=hashlib.sha256("\n".join(norm).encode()).hexdigest(),
    )


def read(path):
    """Aggregate counts by function over all source files, including inlined library code."""
    binary = path / "upigz"
    counts = defaultdict(Counter)
    descriptions = []
    for line in (path / "counts").read_text().splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("fn="):
            name = line[3:]
        elif line.startswith("desc:"):
            descriptions.append(line[5:].strip())
        elif line.startswith("summary:"):
            total = dict(zip(events, map(int, line.split()[1:]), strict=True))
        elif line[:1].isdigit():
            counts[name].update(dict(zip(events, map(int, line.split()[1:]), strict=True)))
    assert sum(counts.values(), Counter()) == Counter(total)
    cold = [
        fn
        for fn in counts
        if any(x in fn for x in ("TokenDecoder", "::replay::", "State>::commit"))
    ]
    assert not cold
    kernels = {}
    for method in ("body", "tables_opt"):
        hot = "<upigz::decode::direct::DirectScratch>::" + method
        assert counts[hot]["Ir"] > 0
        kernels[method] = dict(assembly=assembly(binary, method), events=counts[hot])
    return dict(
        sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        model=descriptions,
        summary=total,
        changed_functions_seen=cold,
        kernels=kernels,
    )


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions to check the diagnostic")
    root = Path(sys.argv[1])
    data = {k: read(root / k) for k in ("base", "cand")}
    assert (
        data["base"]["sha256"] == "7b444a1a2a2b51bac1ff9f8493df73e0cde6262d68741ac23a8bb041335b8acc"
    )
    assert (
        data["cand"]["sha256"] == "32553f1efb957608c2b5d5435136e8355761c495da0dcb0511d4cc800f3e2896"
    )
    for method in ("body", "tables_opt"):
        a, b = (arm["kernels"][method] for arm in data.values())
        for e in ("Ir", "Dr", "Dw", "Bc", "Bi"):
            assert a["events"][e] == b["events"][e]
        for e in ("size", "offset_mod_64", "instructions", "normalized_sha256"):
            assert a["assembly"][e] == b["assembly"][e], (method, e, a["assembly"], b["assembly"])
    print(json.dumps(data, indent=2))
