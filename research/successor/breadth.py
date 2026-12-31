"""VM only. Reuse the released qualification launcher, exact checks and CPU clocks."""

import hashlib
import json
import math
import os
from pathlib import Path
import random
import statistics as st
import sys

tools, scratch, work = map(Path, sys.argv[1:4])
pairs, seed = map(int, sys.argv[4:6])
sys.path.insert(0, str(tools / "bench/qual_0_1_5"))
import run

sys.path.insert(0, str(tools / "research/resource_model/scripts"))
from bench_stream import t_crit


def digest(path):
    """Identify a file before use."""
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def hashes():
    """Record all six decoder binaries."""
    return {f.name: digest(f) for f in sorted(work.glob("upigz-*")) if f.is_file()}


def score(rows):
    """Average within mirrored pairs, then use a t interval on log ratios."""
    scores = {}
    for i, k in enumerate(("wall", "drop", "cpu", "rss")):

        def ratio(pair):
            return st.mean(math.log(x[i]) * (1 if a == "cand" else -1) for a, x in pair) * 2

        logs = [ratio(row) for row in rows]
        mean = st.mean(logs)
        delta = st.stdev(logs) * t_crit(pairs - 1) / math.sqrt(pairs)
        scores[k] = [round(math.exp(x), 5) for x in (mean, mean - delta, mean + delta)]
    for arm in ("base", "cand"):
        scores[arm] = [
            round(st.geometric_mean(x[i] for row in rows for a, x in row if a == arm) / scale, 4)
            for i, scale in zip((0, 2, 3), (1e6, 1e6, 1024))
        ]
    return scores


def main():
    """Verify all outputs, then randomize arm order and mirror every pair."""
    rng = random.Random(seed)
    counts = (1, 4, 10, 16, 20)
    files = ("wd-256", "silesia")
    contracts = ("stream", "fresh", "cli", "cli-jcc")
    gz = {f: scratch / "corpus" / (f + ".gz") for f in files}
    for f in files:
        assert digest(gz[f]) == run.CORPORA[f]["gzip_sha256"]
    run.STEPS = [(f, c, counts, None, None, None) for f in files for c in contracts]
    before = hashes()
    assert len(before) == 6
    assert run.exact_checks(work, gz, work) == 80
    cells = [(f, c, t) for f in files for c in contracts for t in counts]
    rng.shuffle(cells)
    with (work / "samples.jsonl").open("x") as log:

        def emit(obj):
            print(json.dumps(obj, separators=(",", ":")), file=log, flush=True)

        emit(dict(pairs=pairs, seed=seed, cpus=sorted(os.sched_getaffinity(0)), hashes=before))
        for f, c, t in cells:
            rows = []
            for _ in range(pairs):
                order = ["base", "cand"]
                rng.shuffle(order)
                row = [
                    (
                        a,
                        run.sample(
                            work, gz[f], run.CORPORA[f]["decoded_bytes"], c, a, t, work / "err"
                        ),
                    )
                    for a in order + order[::-1]
                ]
                emit([[f, c, t], row])
                rows.append(row)
            scores = score(rows)
            emit(dict(cell=[f, c, t], scores=scores))
            print(f, c, t, scores["wall"], scores["cpu"][0], scores["rss"][0], flush=True)
    assert hashes() == before


def verify():
    """Validate the exact checks, randomization, raw samples and summaries offline."""
    expected = {
        (f, c, t)
        for f in ("wd-256", "silesia")
        for c in ("stream", "fresh", "cli", "cli-jcc")
        for t in (1, 4, 10, 16, 20)
    }
    checks = {(f, c, a, t) for f, c, t in expected for a in ("base", "cand")}
    for line in (work / "checks.jsonl").read_text().splitlines():
        f, c, a, t, passed, size, h = json.loads(line)
        assert (
            passed
            and size == run.CORPORA[f]["decoded_bytes"]
            and h == run.CORPORA[f]["decoded_sha256"]
        )
        checks.remove((f, c, a, t))
    assert not checks
    rng = random.Random(seed)
    it = iter(map(json.loads, (work / "samples.jsonl").read_text().splitlines()))
    meta = next(it)
    assert meta["seed"] == seed and meta["pairs"] == pairs and len(meta["hashes"]) == 6
    assert meta["cpus"] == [0, 1, 2, 3]
    cells = [
        (f, c, t)
        for f in ("wd-256", "silesia")
        for c in ("stream", "fresh", "cli", "cli-jcc")
        for t in (1, 4, 10, 16, 20)
    ]
    rng.shuffle(cells)
    for key in cells:
        rows = []
        for _ in range(pairs):
            order = ["base", "cand"]
            rng.shuffle(order)
            cell, row = next(it)
            assert tuple(cell) == key and [a for a, x in row] == order + order[::-1]
            assert all(len(x) == 12 and min(x[:4]) > 0 for a, x in row)
            rows.append(row)
        summary = next(it)
        assert tuple(summary["cell"]) == key and score(rows) == summary["scores"]
        expected.remove(key)
        r = summary["scores"]
        print(*key, *r["wall"], *r["cpu"], r["rss"][0], *r["base"], *r["cand"])
    assert next(it, None) is None and not expected


if __name__ == "__main__":
    assert __debug__
    if sys.argv[6:] == ["verify"]:
        verify()
    else:
        main()
