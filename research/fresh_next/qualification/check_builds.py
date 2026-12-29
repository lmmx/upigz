"""Recheck the retained path tests without building or running a decoder."""

import json
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import HERE, require
from readback import parse

DATA = HERE.parent / "data"


def pins(path):
    """Read each file digest exactly once."""
    result = {}
    for row in path.read_text().splitlines():
        h, name = row.split()
        require(name not in result and re.fullmatch("[0-9a-f]{64}", h), "binary row")
        result[name] = h
    return result


def check():
    """Record the outcome of remapping and of keeping the source location fixed."""
    reference = DATA / "chosen"
    builds = {Path(k).name: v for k, v in pins(reference / "binaries.sha256").items()}
    source = (reference / "build.log").read_text().splitlines()[-2:]
    layout = parse((DATA / "dry-v5/layout.json").read_bytes())
    results = {}
    for group, names in (("remap", ("one", "independent")), ("cold", ("a", "b"))):
        sets = []
        crossings = []
        roots = []
        for name in names:
            path = DATA / group / name
            log = (path / "build.log").read_text().splitlines()
            require(log[1:3] == source, "build source")
            info = parse((path / "layout.json").read_bytes())
            h = pins(path / "digests.sha256")
            if group == "remap":
                require(
                    set(h)
                    == {
                        binary + ext
                        for binary in ("D-cuts", "D-fresh_next", "D-qual", "J-qual")
                        for ext in ("", ".text")
                    },
                    "remapped files",
                )
                for key in "DJ":
                    require(info["builds"][key] == h[key + "-qual"], "remap layout")
                root = (path / "flags-D").read_text().splitlines()[2]
                require(
                    root.startswith("--remap-path-prefix=") and root.endswith("=/src/upigz"),
                    "prefix",
                )
                roots.append(root)
            else:
                require(h == builds and info == layout, "cold build drift")
                roots.append((log[3], log[4]))
            sets.append(h)
            crossings.append(info["crossings"])
        if group == "remap":
            require(roots[0] != roots[1], "distinct remapped roots")
        else:
            require(roots[0][0] == roots[1][0] and roots[0][1] != roots[1][1], "cold targets")
        results[group] = dict(
            crossings=crossings, matches={k: v == sets[1][k] for k, v in sets[0].items()}
        )
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    check()
