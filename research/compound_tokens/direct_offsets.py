"""Compare raw hot body bytes, symbol positions and low address bits on the archived binaries."""

import argparse
from hashlib import sha256
import json
from pathlib import Path

from boundary_audit import archive, DATA
from direct_shape import cmd
from screen import digest, need


def bodies(path):
    """Read the actual linked .text bytes, including relative displacements."""
    section = [
        line.split(".text ", 1)[1]
        for line in cmd("readelf", "-SW", path).splitlines()
        if " .text " in line
    ]
    need(len(section) == 1, "text section")
    vma, offset, size = (int(v, 16) for v in section[0].split()[1:4])
    want = ["body_warm", "body_fast"]
    found = {}
    raw = path.read_bytes()
    for line in cmd("nm", "-CS", "--size-sort", path).splitlines():
        for name in want:
            if line.endswith(" upigz::decode::direct::" + name):
                start, n = (int(x, 16) for x in line.split()[:2])
                loc = start - vma
                need(name not in found and n > 0 and 0 <= loc <= size - n, name)
                data = raw[offset + loc : offset + loc + n]
                need(len(data) == n, name)
                found[name] = [f"0x{start:x}", start % 64, n, sha256(data).hexdigest()]
    need(set(want) == set(found), "warm or fast direct symbol missing")
    code = raw[offset : offset + size]
    need(len(code) == size, "incomplete section")
    found[".text"] = [f"0x{vma:x}", vma % 64, size, sha256(code).hexdigest()]
    return found


def report(work):
    """Tie each raw function back to its recorded full-process binary."""
    _, bins = archive()
    linked = json.loads((DATA / "direct-g.json").read_text())
    for arm, row in linked.items():
        h = row["sha256"]
        need(bins.setdefault("api-" + arm + "-g", h) == h, "generic executable drift")
    print("binary executable_sha256")
    print("function virtual_address address_mod_64 bytes raw_sha256")
    for suffix in ("d", "j", "g"):
        for prefix in ["api-"] if suffix == "g" else ["api-", ""]:
            for arm in (
                ["base", "r1", "c8", "c3", "c7"]
                if suffix == "g"
                else ["base", "r1", "s1", "c8", "c3", "c7"]
                + ([] if prefix else ["f1", "f2", "r9", "c9"])
            ):
                name = f"{prefix}{arm}-{suffix}"
                path = work / "bin" / name
                h = digest(path)
                need(h == bins[name], "executable mismatch " + name)
                print(name, h)
                for fun, attrs in sorted(bodies(path).items()):
                    print(fun, *attrs)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    report(p.parse_args().work.resolve())
