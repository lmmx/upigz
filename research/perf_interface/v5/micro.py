"""Scoped-thread startup, wake CPU demand and aux allocation/release probes. Run idle."""
import argparse
import random
import subprocess
import tempfile
from pathlib import Path

from .inputs import ROOT


def run(out: Path, reps=11):
    jobs = [("word", 16, 128*1024), ("word", 16, 1_600_000), ("word", 8, 6_300_000),
            ("token", 40, 24000), ("token", 40, 150000), ("token", 40, 600000),
            ("token", 4, 1_700_000)]
    r = random.Random(1003)
    with tempfile.TemporaryDirectory() as tmp, out.open("xb") as dest:
        executable = Path(tmp) / "micro"
        subprocess.run(["rustc", "-O", "--edition=2021", "-C", "target-cpu=x86-64-v3",
                        ROOT / "v5/micro.rs", "-o", executable], check=True)
        subprocess.run([executable, str(reps)], stdout=dest, check=True)
        for rep in range(reps):
            r.shuffle(jobs)
            for k, count, units in jobs:
                # One fresh process per shape. Do not inherit a raised glibc mmap threshold.
                subprocess.run([executable, "heap", k, str(count), str(units), str(rep)],
                               stdout=dest, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    run(args.out)
