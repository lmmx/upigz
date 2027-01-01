"""Split in-call VM CPU. No attribution of process teardown to the call."""

from collections import defaultdict
from itertools import product, zip_longest
import json
import random
from pathlib import Path
from statistics import mean, stdev
import subprocess as sp
import sys

sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA

path = Path("research/fresh/data/split.jsonl")


def order():
    """Schedule checks and eight mirrored comparisons of the three paths."""
    rng = random.Random(910)
    cells = list(product(CORPORA, [4, 20], "DJ"))
    arms = ["fresh", "stream", "hint"]
    for cell in cells:
        for arm in arms:
            yield cell, -1, arm
    for i in range(8):
        rng.shuffle(cells)
        for cell in cells:
            rng.shuffle(arms)
            for arm in arms + arms[::-1]:
                yield cell, i, arm


def run():
    """Measure a new process after validating each arm for the same cell."""
    from screen import lab, root, digest

    for file, spec in CORPORA.items():
        assert digest(root / (file + ".gz")) == spec["gzip_sha256"]
        assert digest(root / (file + ".raw")) == spec["decoded_sha256"]
    with path.open("x") as out:
        for cell, i, arm in order():
            name, t, layout = cell
            binary = lab / f"{'hint' if arm == 'hint' else 'base'}-{layout}-split"
            mode = "stream" if arm == "stream" else "fresh"
            raw = lab / "split.raw"
            err = lab / "split.err"
            cmd = [
                lab / "launch",
                raw if i == -1 else "/dev/null",
                err,
                binary,
                root / (name + ".gz"),
                str(t),
                mode,
                "check" if i == -1 else "sample",
            ]
            code, *process = map(int, sp.check_output(cmd, timeout=90).split())
            assert code == 0
            *main, line = err.read_text().splitlines()
            marker, *fields = line.split()
            assert marker == "split"
            if i == -1:
                sp.run(["cmp", raw, root / (name + ".raw")], check=True)
                row = [digest(binary), CORPORA[name]["decoded_sha256"]]
            else:
                (single,) = main
                v = list(map(int, single.split()))
                assert len(v) == 12 and v[0] == CORPORA[name]["decoded_bytes"]
                assert int(fields[-1]) == v[4]
                row = [*map(int, fields), *v, *process]
            print(json.dumps([cell, i, arm, row], separators=(",", ":")), file=out, flush=True)


def score():
    """Report mean absolute costs and paired differences, all in milliseconds."""
    builds = {}
    samples = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    disagreement = []
    for (cell, i, arm), row in zip_longest(order(), map(json.loads, path.read_text().splitlines())):
        assert row[:3] == [list(cell), i, arm]
        v = row[3]
        if i < 0:
            identity = (cell[2], arm == "hint")
            assert len(bytes.fromhex(v[0])) == 32 and builds.setdefault(identity, v[0]) == v[0]
            assert v[1] == CORPORA[cell[0]]["decoded_sha256"]
            continue
        assert len(v) == 21 and min(v) >= 0
        user, sys_us, nv, ni, faults, size, wall, drop, cpu, again = v[:10]
        assert (
            0 < wall <= drop <= v[17]
            and size == CORPORA[cell[0]]["decoded_bytes"]
            and again == faults
        )
        disagreement.append(abs(cpu / 1000 - user - sys_us))
        samples[cell][i][arm].append(
            (
                wall / 1e6,
                user / 1e3,
                sys_us / 1e3,
                wall / 1e6 - (user + sys_us) / 4000,
                (drop - wall) / 1e6,
                nv,
                ni,
                faults,
            )
        )
    print("max CLOCK_PROCESS_CPUTIME_ID vs getrusage difference us", round(max(disagreement), 3))
    print(
        "corpus workers layout path wall_ms user_cpu_ms sys_cpu_ms residual_ms through_drop_extra_ms voluntary involuntary faults"
    )

    def fmt(v):
        return [f"{x:.3f}" for x in v]

    for cell, groups in sorted(samples.items()):
        for arm in ("fresh", "stream", "hint"):
            rows = [v for g in groups.values() for v in g[arm]]
            assert len(rows) == 16
            print(*cell, arm, *fmt(map(mean, zip(*rows))))
    print("corpus workers layout fresh-minus wall_ms lo hi user/4_ms sys/4_ms lo hi residual_ms")
    for cell, groups in sorted(samples.items()):
        for ref in ("stream", "hint"):

            def diff(idx):
                return [
                    mean(v[idx] for v in g["fresh"]) - mean(v[idx] for v in g[ref])
                    for g in groups.values()
                ]

            def band(z):
                half = 2.364624 * stdev(z) / len(z) ** 0.5
                return mean(z), mean(z) - half, mean(z) + half

            dw, du, ds, dr = map(diff, range(4))
            assert all(abs(w - (u + s) / 4 - r) < 1e-8 for w, u, s, r in zip(dw, du, ds, dr))
            print(*cell, ref, *fmt((*band(dw), mean(du) / 4, *band([s / 4 for s in ds]), mean(dr))))


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run()
    else:
        score()
