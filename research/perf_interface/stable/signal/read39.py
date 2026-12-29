"""Describe #39's frozen signal variability without deriving service prices."""

import argparse
import hashlib
from itertools import combinations
import json
from pathlib import Path
from statistics import median

RAW = "0bc6749fac84dee921c68ed3ba67257a46927bd8266736688b682d22e4cad170"


def sensitivity(v):
    """Keep forward/reverse blocks together in each labelled assignment."""
    m = median(v)

    def split(g):
        return [median(z for i, z in enumerate(v) if (i // 2 in g) == a)
                for a in [True, False]]

    def gap(g):
        a, b = split(g)
        return abs(a - b) / m

    alternate = gap(range(0, 12, 2))
    gaps = [gap(g) for g in combinations(range(12), 6)]
    return dict(
        mad_pct=100 * median(abs(z - m) for z in v) / m,
        chrono_pct=100 * gap(range(6)),
        alternate_pct=100 * alternate,
        worst_min_ratio=max(v) / min(v),
        assignments=len(gaps),
        cross20=sum(g > .20 for g in gaps),
        at_least_as_large=sum(g >= alternate for g in gaps),
    )


def read(path):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != RAW:
        raise ValueError("requires untouched 9d395291 raw.jsonl")
    rows = [json.loads(s) for s in data.splitlines()]
    output = {}
    for policy in ["signal", "broadcast"]:
        for k in (4096, 65536):
            for n in ((1, 4, 10, 20) if policy == "signal" else (4, 10, 20)):
                key = [policy, k, n, "spread"]
                a = [r for r in rows if len(r) == 6 and r[1] == key]
                if [r[0] for r in a] != list(range(24)):
                    raise ValueError("incomplete")
                counters = [r[-1] for r in a]
                out = {
                    name: sensitivity([r[i] for r in counters])
                    for name, i in [("raw", 0), ("monotonic", 1), ("cpu", 2)]
                }
                out["returns"] = [min(r[10] for r in counters), max(r[10] for r in counters)]
                if key == ["signal", 4096, 20, "spread"]:
                    out["split_medians"] = {
                        name: [median(values[0::4] + values[1::4]),
                               median(values[2::4] + values[3::4])]
                        for name, values in [
                            ("MHz", [r[4] for r in a]),
                            ("package_mC", [r[3][0] for r in a]),
                            ("voluntary", [r[6] for r in counters]),
                            ("involuntary", [r[7] for r in counters]),
                        ]
                    }
                output[f"{policy}/{k}/{n}"] = out
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("raw", type=Path)
    print(json.dumps(read(parser.parse_args().raw), sort_keys=True, indent=2))
