"""Check the D API's actual routes with and without a combined match in C13."""

import argparse
from pathlib import Path

from path_price import EDGES
from paths import count
from screen import digest

PLAIN = [0x1D2, 0x2B3, 0x3D5, 0x4CA, 0xCED]
FAST = [0x317, 0x451, 0xE2A]
SLOW = [0x195, 0x20B, 0x505, 0x5FC, 0xE2A]
PATHS = {
    "reference": ("c8", "batch", 0xF0, EDGES["c8"]),
    "skipped": (
        "c13",
        "batch::<false>",
        0x140,
        [
            [0x176, *PLAIN],
            [0x168, *PLAIN],
            [0x168, 0x1B4, 0x228, *PLAIN],
            [0x168, 0x1B4, 0x206, 0xB6D, 0xCED],
        ],
    ),
    "selected_miss": (
        "c13",
        "batch::<true>",
        0x100,
        [
            [0x133, *SLOW],
            [0x122, *SLOW],
            [0x122, 0x16D, 0x2E4, *SLOW],
            [0x122, 0x16D, 0x2C4, 0xC3E, 0x451, 0xE2A],
        ],
    ),
    "selected_hit": (
        "c13",
        "batch::<true>",
        0x100,
        [[0x135, *FAST], [0x122, 0x188, *FAST], [0x122, 0x16D, *FAST]],
    ),
}


def report(work, detail):
    """Common 3..64 matches with or without a table hit. Fallback has no mid-refill."""
    for name, (arm, fn, start, paths) in PATHS.items():
        b = work / "bin" / ("api-" + arm + "-d")
        print(name, (work / "bin" / (arm + ".id")).read_text().strip(), b.name, digest(b))
        for i, taken in enumerate(paths):
            print("lead", i, end=" ")
            count(b, fn, start, taken, detail)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("work", type=Path)
    p.add_argument("--detail", action="store_true")
    args = p.parse_args()
    report(args.work.resolve(), args.detail)
