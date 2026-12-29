"""Read executable digests and branch layouts. This only disassembles local files."""

import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from grid import old, coop, require


def inspect(folder):
    """Measure the same four decoder crates as dry.py, including boundary endings."""
    prior = old.CRATES
    old.CRATES = (*prior, "fresh_next")
    try:
        bins = {x: folder / x for x in "DJ"}
        builds = {k: coop.sha256_file(f) for k, f in bins.items()}
        crossings = {k: old.branches(f) for k, f in bins.items()}
        require(builds["D"] != builds["J"], "identical builds")
        require(builds == {k: coop.sha256_file(f) for k, f in bins.items()}, "layout drift")
        return dict(builds=builds, crossings=crossings)
    finally:
        old.CRATES = prior


if __name__ == "__main__":
    print(json.dumps(inspect(Path(sys.argv[1])), indent=2))
