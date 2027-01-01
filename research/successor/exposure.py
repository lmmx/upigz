"""Partition the head-of-line retirement gaps without double-counting other workers."""

from pathlib import Path
import gzip, json, sys, subprocess, statistics as st
from collections import defaultdict


def collect(work, dest):
    """Check each driver/corpus cell first and record all mirrored diagnostics."""
    cells = [(c, t) for c in ["wd-256", "silesia"] for t in [4, 10, 16, 20]]
    args = lambda c, t, a: [
        work / ("time" + a) / "target/release/upigz",
        work / "corpus" / (c + ".gz"),
        str(t),
    ]
    with gzip.open(dest, "xt") as f:
        for c, t in cells:
            expected = None
            for a in ("base", "combo"):
                with (work / "check").open("wb") as out:
                    test = subprocess.run(
                        args(c, t, a), stdout=out, stderr=subprocess.PIPE, check=True
                    )
                    chunks = len(test.stderr.splitlines())
                    if expected is None:
                        expected = chunks
                    assert expected == chunks > t
                subprocess.run(["cmp", work / "check", work / "corpus" / (c + ".raw")], check=True)
            for a in ["base", "combo", "combo", "base"] * 2:
                run = subprocess.run(
                    args(c, t, a),
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                    text=True,
                    check=True,
                )
                rows = list(map(json.loads, run.stderr.splitlines()))
                assert len(rows) == expected
                print(json.dumps([c, t, a, rows], separators=(",", ":")), file=f)


def report(path):
    """Attribute each elapsed nanosecond to the next unretired chunk's state."""
    result = defaultdict(list)
    for line in gzip.open(path, "rt"):
        c, t, a, rows = json.loads(line)
        prev = 0
        exposed = [0] * 8
        p1 = handoff = rp = head = 0
        for i, (start, done, commit, passed, issue, end, write, retire, caller) in enumerate(rows):
            if caller:
                assert write == 0 and prev <= caller <= issue
                write = end
                head += 1
            times = [start, done, commit, passed, issue, end, write, retire]
            assert times == sorted(times) and prev <= write and start > 0
            p1 += done - start
            handoff += passed - commit
            rp += end - issue
            for j, x in enumerate(times):
                exposed[j] += max(0, x - prev)
                prev = max(prev, x)
        assert sum(exposed) == prev
        result[c, t, a].append([prev, *exposed, p1, handoff, rp, head * 1e6])
    print(
        "file threads arm total before_start first_pass before_commit commit before_replay replay before_write retire sum_first sum_commit sum_replay head_count"
    )
    for key, rows in result.items():
        assert len(rows) == 4
        print(*key, *[round(st.mean(x) / 1e6, 3) for x in zip(*rows)])


if __name__ == "__main__":
    path = Path(sys.argv[1])
    if len(sys.argv) > 2:
        collect(Path(sys.argv[2]), path)
    report(path)
