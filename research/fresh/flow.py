"""Compare live pools and service traces on the original two contracts."""

import ast
from collections import defaultdict, Counter
import gzip
import itertools
import json
import os
from pathlib import Path
from statistics import median
import random
import subprocess as sp
import sys

sys.path.insert(0, "bench/qual_0_1_5")
from protocol import CORPORA

path = Path("research/fresh/data/flow.jsonl.gz")


def order():
    """Keep four ordinary diagnostic observations per cell and both mirrors."""
    cells = list(itertools.product(CORPORA, [4, 10, 16, 20]))
    modes = ["fresh", "stream"]
    rng = random.Random(911)
    for cell in cells:
        for mode in modes:
            yield cell, -1, mode
    for i in range(2):
        rng.shuffle(cells)
        for cell in cells:
            rng.shuffle(modes)
            for mode in modes + modes[::-1]:
                yield cell, i, mode


def run():
    """Use one new invocation per trace, check bytes before measurements."""
    from screen import lab, root, digest

    assert "TOUCH" not in os.environ
    binary = lab / "flow-D-api"
    exe = digest(binary)
    for name, pin in CORPORA.items():
        assert digest(root / (name + ".raw")) == pin["decoded_sha256"]
        assert digest(root / (name + ".gz")) == pin["gzip_sha256"]
    with gzip.open(path, "xt") as out:
        for cell, i, mode in order():
            name, t = cell
            check = i < 0
            cmd = [binary, root / (name + ".gz"), str(t), mode, "check" if check else "sample"]
            raw = lab / "flow.raw"
            with open(raw if check else "/dev/null", "wb") as f:
                lines = sp.run(
                    cmd, stdout=f, stderr=sp.PIPE, text=True, check=True, timeout=90
                ).stderr.splitlines()
            if check:
                sp.run(["cmp", raw, root / (name + ".raw")], check=True)
                record = [exe, CORPORA[name]["decoded_sha256"]]
            else:
                record = list(map(int, lines.pop().split()))
            assert all(line.startswith("EV ") for line in lines)
            events = [ast.literal_eval(line[3:]) for line in lines]
            print(
                json.dumps([cell, i, mode, record, events], separators=(",", ":")),
                file=out,
                flush=True,
            )


def derive(cell, mode, events):
    """Assert the complete byte and time partitions and measure within one trace."""
    name, t = cell
    stream = mode == "stream"
    values = defaultdict(float)
    kinds = Counter()
    slots = defaultdict(list)
    replayed = {}
    written = {}
    for k, a, b, job, x, y in events:
        assert 0 <= a <= b
        kinds[k] += 1
        values[k] += (b - a) / 1e6
        if k == "pool":
            start, end = a, b
        if k in ("tokens", "outputs"):
            slots[k].append((b, x))
        if k == "storage":
            values["scratch_MiB"] = (x + y) / 2**20
        if k == "buffers":
            values["out_MiB"] = (x + y) / 2**20
        if k == "prep":
            values["new"] += int(y > 0)
            values["new_MiB"] += y / 2**20
        if k == "striped":
            values["striped_write"] += x / 1e6
        if k in ("head", "replay"):
            assert job not in replayed and y <= b - a
            replayed[job] = x
            values["crc"] += y / 1e6
            if k == "head":
                values["head_MiB"] += x / 2**20
        if k in ("write", "head"):
            assert job == len(written)
            written[job] = x
        if k == "combine" and not stream:
            values["pending_crc"] = max(values["pending_crc"], x)
    assert kinds["pool"] == kinds["total"] == kinds["find"] == kinds["storage"] == 1
    assert kinds["alloc"] == int(not stream)
    assert kinds["first"] == kinds["commit"] == kinds["combine"] == len(replayed)
    assert sorted(replayed) == list(range(len(replayed)))
    assert sum(replayed.values()) == CORPORA[name]["decoded_bytes"]
    if stream:
        assert written == replayed
        assert kinds["striped"] == kinds["head"] and kinds["prep"] == kinds["replay"]
    else:
        assert not written and not kinds["outputs"]
    for name, bound, field in [
        ("tokens", t + (min(4, max(1, 2 * t // 5)) if stream else 2), "tok"),
        ("outputs", min(6, (t + 1) // 2), "out"),
    ]:
        last = start
        number = peak = area = full = 0
        for ts, new in slots[name]:
            assert last <= ts <= end and abs(new - number) == 1 and new <= bound
            area += (ts - last) * number
            full += (ts - last) * (number == bound)
            peak = max(peak, new)
            last, number = ts, new
        assert number == 0
        values[field + "_avg"] = area / (end - start)
        values[field + "_max"] = peak
        values[field + "_full"] = full / (end - start)
    assert len(slots["tokens"]) == 2 * len(replayed)
    assert len(slots["outputs"]) == 2 * kinds["write"]
    workers = sum(values[k] for k in ("first", "commit", "prep", "replay", "wait"))
    caller = sum(values[k] for k in ("head", "write", "cwait"))
    if stream:
        caller += values["combine"]
    else:
        workers += values["combine"]
    assert workers <= t * values["pool"] and caller <= values["pool"]
    values["other"] = values["pool"] - workers / t
    values["wait"] /= t
    values["bytes"] = values["replay"] + values["head"] - values["crc"] - values["striped_write"]
    values["writes"] = values["striped_write"] + values["write"]
    values["count"] = len(replayed)
    values["tail"] = (
        end
        - max(b for k, a, b, *_ in events if k in ("first", "replay", "combine", "write", "head"))
    ) / 1e6
    return values


def score():
    """Summarize diagnostic medians only, never a candidate comparison."""
    checked = set()
    groups = defaultdict(list)
    with gzip.open(path) as f:
        for (cell, i, mode), row in itertools.zip_longest(order(), map(json.loads, f)):
            assert row[:3] == [list(cell), i, mode]
            record, events = row[3:]
            v = derive(cell, mode, events)
            if i < 0:
                assert record[1] == CORPORA[cell[0]]["decoded_sha256"]
                checked.add(record[0])
                continue
            assert len(record) == 12 and record[0] == CORPORA[cell[0]]["decoded_bytes"]
            assert 0 < v["total"] <= record[1] / 1e6
            groups[cell + (mode,)].append(v)
    assert len(checked) == 1
    for columns in [
        "count total find alloc pool first commit prep bytes crc writes combine wait other tail head cwait",
        "scratch_MiB out_MiB new new_MiB head_MiB tok_avg tok_max tok_full out_avg out_max out_full pending_crc",
    ]:
        print("corpus workers mode", columns)
        for cell, rows in sorted(groups.items()):
            assert len(rows) == 4
            print(*cell, *(f"{median(v[k] for v in rows):.3f}" for k in columns.split()))


if __name__ == "__main__":
    if sys.argv[1] == "run":
        run()
    else:
        score()
