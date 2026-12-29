"""Audit the retained uninstrumented executables, outside timing. Use the experiment checkout."""

import hashlib
import json
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path("bench/physical_m3a").resolve()))
import m3a


def audit(out):
    meta = json.loads((out / "inputs.json").read_text())
    record = {"commit": meta["cand"], "sha256": meta["builds"]}
    original = m3a.CRATES
    try:
        for label, crates in [
            ("registered", original),
            (
                "including_aliases",
                original
                + tuple(
                    "local_" + arm for arm in meta["arms"] if arm not in {"cand", "same", "ctrl"}
                ),
            ),
        ]:
            m3a.CRATES = crates
            counts = {}
            for layout in ["D", "J"]:
                path = out / layout
                if hashlib.sha256(path.read_bytes()).hexdigest() != meta["builds"][layout]:
                    raise ValueError(path)
                counts[layout] = m3a.branches(path)
            d, j = counts["D"][1], counts["J"][1]
            record[label] = {
                "crates": crates,
                "total_and_crossings": counts,
                "positive_D_and_J_at_most_D_over_20": d > 0 and 20 * j <= d,
            }
    finally:
        m3a.CRATES = original
    return record


if __name__ == "__main__":
    print(json.dumps({n: audit(Path(sys.argv[1]) / n) for n in sys.argv[2:]}, indent=1))
