"""Published timing boundary, separate code placement, no in-call counters."""

import itertools
import json
import random
import subprocess
import sys

sys.path.insert(0, "bench/qual_0_1_5")
from pathlib import Path

from protocol import CORPORA
from collections import defaultdict
from statistics import geometric_mean as gm
from score import interval

path = Path(__file__).parent / "data/history.jsonl"
cells = list(itertools.product(CORPORA, [1, 16, 20], ["fresh", "stream"], "DJ"))
cells.extend(itertools.product(CORPORA, [1], ["cli"], "DJ"))


def schedule():
    """Yield the per-cell checks and every mirrored observation."""
    rng = random.Random(908)
    order = cells.copy()
    arms = ["base", "hint"]
    for cell in order:
        for arm in arms:
            yield cell, -1, arm
    for i in range(16):
        rng.shuffle(order)
        for cell in order:
            rng.shuffle(arms)
            for arm in arms + arms[::-1]:
                yield cell, i, arm


def run():
    """Launch each sample in its own process."""
    from screen import digest, lab, root

    for name in CORPORA:
        for ext, key in [("gz", "gzip"), ("raw", "decoded")]:
            assert digest(root / (name + "." + ext)) == CORPORA[name][key + "_sha256"]
    with path.open("x") as log:
        for cell, i, arm in schedule():
            name, t, mode, layout = cell
            cli = mode == "cli"
            binary = lab / f"{arm}-{layout}-{'cli' if cli else 'history'}"
            gz = root / (name + ".gz")
            out, err = lab / "history.raw", lab / "history.err"
            check = i == -1
            args = ["-p", str(t), gz] if cli else [gz, str(t), mode, "check" if check else "sample"]
            code, wall, cpu, rss, faults = map(
                int,
                subprocess.check_output(
                    [lab / "launch", out if check else "/dev/null", err, binary, *args], timeout=120
                ).split(),
            )
            assert code == 0, err.read_text()
            if check:
                subprocess.run(["cmp", out, root / (name + ".raw")], check=True)
                v = [digest(binary), CORPORA[name]["decoded_sha256"]]
            else:
                if cli:
                    assert not err.read_text()
                    call = wall
                else:
                    size, call = map(int, err.read_text().split())
                    assert size == CORPORA[name]["decoded_bytes"]
                v = [call, wall, cpu, rss, faults]
            print(json.dumps([cell, i, arm, v], separators=(",", ":")), file=log, flush=True)


def score():
    """Audit order and calculate published-boundary time ratios."""
    data = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    binaries = {}
    for (cell, i, arm), row in itertools.zip_longest(
        schedule(), map(json.loads, path.read_text().splitlines())
    ):
        assert row[:3] == [list(cell), i, arm]
        v = row[3]
        if i < 0:
            assert v[1] == CORPORA[cell[0]]["decoded_sha256"]
            name = (arm, cell[3], cell[2] == "cli")
            assert len(bytes.fromhex(v[0])) == 32 and binaries.setdefault(name, v[0]) == v[0]
            continue
        assert 0 < v[0] <= v[1] and all(x > 0 for x in v)
        data[cell][i][arm].append(v)
    print(
        "file workers mode layout base_ms hint_ms ratio lo hi process_wall process_cpu peak_ratio"
    )
    for cell, groups in sorted(data.items()):

        def ratio(idx):
            return interval(
                [
                    gm(v[idx] for v in g["hint"]) / gm(v[idx] for v in g["base"])
                    for g in groups.values()
                ]
            )

        times = [gm(v[0] for g in groups.values() for v in g[a]) / 1e6 for a in ("base", "hint")]
        print(
            *cell, *(f"{x:.4f}" for x in [*times, *ratio(0), ratio(1)[0], ratio(2)[0], ratio(3)[0]])
        )


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run()
    else:
        score()
