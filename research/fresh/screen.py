"""Cold process screens. Run from the release-based repository root."""

import hashlib
import itertools
import json
import os
import random
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA

assert __debug__
lab = Path(os.environ["LAB"])
root = lab.parent / "corpus"
os.sched_setaffinity(0, range(4))


def digest(p):
    """Compute the full SHA-256 digest of a file."""
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def call(cell, arm, check):
    """Run one check or timed sample and verify the returned length."""
    name, n, mode, layout = cell
    actual = "base" if arm == "dup" else arm
    binary = lab / (actual + "-" + layout + ("-cli" if mode == "cli" else "-api"))
    gz = root / (name + ".gz")
    args = (
        ["-p", str(n), gz] if mode == "cli" else [gz, str(n), mode, "check" if check else "sample"]
    )
    out, err = lab / "decode.out", lab / "decode.err"
    cmd = [lab / "launch", out if check else "/dev/null", err, binary, *args]
    status, wall, cpu, rss, faults = map(int, subprocess.check_output(cmd).split())
    assert status == 0, (cmd, status, err.read_text())
    if check:
        subprocess.run(["cmp", out, root / (name + ".raw")], check=True)
        return [digest(binary), CORPORA[name]["decoded_sha256"]]
    if mode == "cli":
        return [wall, cpu * 1000, wall, rss, faults, 0, wall, cpu]
    size, time, drop, cpu_ns, minor, load, loadcpu, before, retained, after, td, tdcpu = map(
        int, err.read_text().split()
    )
    assert size == CORPORA[name]["decoded_bytes"]
    return [
        time,
        cpu_ns,
        drop,
        rss,
        minor,
        td,
        wall,
        cpu,
        load,
        loadcpu,
        before,
        retained,
        after,
        tdcpu,
    ]


def run():
    """Check both inputs and all executables before any timing."""
    tag, seed, pairs, arms, files, counts, modes, layouts = sys.argv[1:]
    rng = random.Random(int(seed))
    cells = list(
        itertools.product(files.split(","), map(int, counts.split(",")), modes.split(","), layouts)
    )
    arms = arms.split(",")
    for name in files.split(","):
        for suffix, key in [("gz", "gzip"), ("raw", "decoded")]:
            assert digest(root / (name + "." + suffix)) == CORPORA[name][key + "_sha256"]
    with open(tag + ".jsonl", "x") as log:

        def row(x):
            print(json.dumps(x, separators=(",", ":")), file=log, flush=True)

        row(sys.argv)
        for cell in cells:
            for arm in arms:
                if arm != "dup":
                    row([cell, "check", arm, call(cell, arm, True)])
        for i in range(int(pairs)):
            rng.shuffle(cells)
            for cell in cells:
                rng.shuffle(arms)
                for arm in arms + arms[::-1]:
                    row([cell, i, arm, call(cell, arm, False)])


if __name__ == "__main__":
    run()
