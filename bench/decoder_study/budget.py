"""Work estimate and an illustrative variance check using only prior valid i9 observations."""

import io
import json
import math
import random
import statistics
import tarfile

from adapters import controls, exact_cells
from inputs import PINS
from plan import PRIMARY, schedule
from recover import EVIDENCE, git
from report import ratio


def planning():
    path = "i9-m3a/20261228T083714Z.tar.gz"
    data = git("show", f"{EVIDENCE}:{path}")
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        rows = map(json.loads, tar.extractfile("20261228T083714Z/run/samples.jsonl"))
        passes = [
            r["warm_ms"][1]
            for r in rows
            if r["panel"].startswith("chunk10-stream-8+8-wd-256-")
            and r["arm"].split("-")[0] in ("same", "cand")
        ]
    print(
        f"#34 second passes, n={len(passes)}, CV={statistics.stdev(passes) / statistics.mean(passes):.2%}"
    )
    for n in (6, 24):
        rng = random.Random(34)
        inside = 0
        for trial in range(3000):
            _, lo, hi = ratio(rng.choices(passes, k=2 * n), rng.choices(passes, k=2 * n))
            inside += lo >= 0.95 and hi <= 1.05
        print(f"{n} cycles, illustrative A/A coverage {inside / 3000:.1%}")
    for profile in ("local", "i9"):
        timed = list(schedule(profile))
        positive = list(exact_cells(profile))
        negative = list(controls(profile)) * 3
        data = timed + positive
        raw = lambda c: PINS[c["corpus"]]["raw_bytes"]
        hash_bytes = sum(map(raw, data + negative))
        decoded = sum(
            raw(c) * {"fresh": 1, "cli": 1, "stream": 2, "reuse": 3}[c["mode"]]
            for c in data + negative
        )
        primary = sum((c["corpus"], c["cpus"], c["mode"]) == PRIMARY for c in timed)
        print(
            f"{profile} measured {len(timed)} ({primary} primary), positive {len(positive)}, negative {len(negative)}"
        )
        print(f"up to {decoded / 1e9:.2f} GB decoded and {hash_bytes / 1e9:.2f} GB output hashed")
        print(
            f"at 400 MB/s SHA, 1 GB/s average decode and 3 GB/s emission plus 5 ms/child: {math.ceil((hash_bytes / 4e8 + decoded / 1e9 + hash_bytes / 3e9 + 0.005 * len(data + negative)) / 60)} min"
        )


if __name__ == "__main__":
    planning()
