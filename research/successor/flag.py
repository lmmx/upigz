"""One primary VM recheck, on the same driver files. Preserve the original grid."""

from pathlib import Path
from random import Random
import json
import sys
import os
import subprocess

tools, scratch, source, dest = map(Path, sys.argv[1:5])
sys.path.insert(0, str(tools / "bench/qual_0_1_5"))
import run

sys.path.insert(0, str(tools / "research/decode_budget"))
from screen import interval


def cells():
    """Select all ordinary primary flags in the completed breadth screen."""
    records = list(map(json.loads, (source / "samples.jsonl").read_text().splitlines()))
    verdicts = [r for r in records if isinstance(r, dict) and "cell" in r]
    assert len(verdicts) == 40
    return records[0]["hashes"], sorted(
        [
            r["cell"]
            for r in verdicts
            if r["cell"][0] == "wd-256"
            and r["cell"][1] != "cli-jcc"
            and (r["scores"]["wall"][0] > 1.03 or r["scores"]["wall"][1] > 1)
        ]
    )


def collect():
    """Repeat exact checks before measuring the flagged cells."""
    hashes, flags = cells()
    gz = scratch / "corpus/wd-256.gz"
    spec = run.CORPORA["wd-256"]
    assert run.digest(gz) == spec["gzip_sha256"]
    assert all(run.digest(scratch / "guard" / name) == h for name, h in hashes.items())
    work = scratch / "guard"
    out = scratch / "flag-output"
    err = scratch / "flag-error"
    rng = Random(906)
    with dest.open("x") as log:
        for f, c, t in flags:
            for a in ("base", "cand"):
                cmd = run.command(work, gz, c, a, t, True)
                with out.open("wb") as fp:
                    subprocess.run(cmd, stdout=fp, env=run.CHILD_ENV, check=True)
                assert run.digest(out) == spec["decoded_sha256"]
            out.unlink()
            rows = []
            for _ in range(24):
                order = ["base", "cand", "dup"]
                rng.shuffle(order)
                rows.append(
                    [
                        (a, run.sample(work, gz, spec["decoded_bytes"], c, a, t, err))
                        for a in order + order[::-1]
                    ]
                )
            print(
                json.dumps(
                    dict(cell=[f, c, t], seed=906, hashes=hashes, exact=True, rows=rows),
                    separators=(",", ":"),
                ),
                file=log,
                flush=True,
            )
    assert all(run.digest(work / name) == h for name, h in hashes.items())


def report():
    """Calculate intervals on paired log ratios for the candidate and the control."""
    import math

    hashes, flags = cells()
    rng = Random(906)
    records = list(map(json.loads, dest.read_text().splitlines()))
    assert [r["cell"] for r in records] == flags
    for record in records:
        assert (
            len(record["rows"]) == 24
            and record["exact"]
            and record["hashes"] == hashes
            and record["seed"] == 906
        )
        ratios = {a: [[], [], []] for a in ["cand", "dup"]}
        for pair in record["rows"]:
            order = ["base", "cand", "dup"]
            rng.shuffle(order)
            assert [x[0] for x in pair] == order + order[::-1]

            def total(arm, col):
                return sum(math.log(x[col]) for a, x in pair if a == arm) / 2

            for arm in ratios:
                for col, logs in zip((0, 2, 3), ratios[arm]):
                    logs.append(total(arm, col) - total("base", col))
        for arm, scores in ratios.items():
            print(*record["cell"], arm, *(interval(x) for x in scores))


if __name__ == "__main__":
    assert __debug__
    if sys.argv[5:] == ["collect"]:
        assert sorted(os.sched_getaffinity(0)) == [0, 1, 2, 3]
        collect()
    report()
