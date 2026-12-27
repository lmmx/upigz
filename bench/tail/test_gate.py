"""The tail gate on made-up samples: python3 -I bench/tail/test_gate.py"""

import importlib.util
import os
import random

spec = importlib.util.spec_from_file_location(
    "gate", os.path.join(os.path.dirname(os.path.abspath(__file__)), "gate.py")
)
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


def arm(seed, usual=10.0, slow=2.0, rss=1000):
    """Calls of `usual` ms with 1% noise, one in ten of them up to `slow` ms later"""
    r = random.Random(seed)
    call = lambda: usual * r.gauss(1, 0.01) + (r.random() * slow if r.random() < 0.1 else 0)  # noqa: E731
    return [
        {
            "arm": f"x-{x}",
            "batch": 0,
            "round": k,
            "rss_kb": rss,
            "drop_ms": 0,
            "api_ms": [call() for _ in range(8)],
        }
        for x in "DJ"
        for k in range(144)
    ]


def read(cand, ctrl):
    return gate.verdict(*gate.compare(gate.cycles(cand), gate.cycles(ctrl)))


control = arm(1)
for want, cand in {
    "PASS": arm(3, slow=0.5),
    "WORSE": arm(4, slow=4.0),
}.items():
    assert read(cand, control) == want, (want, read(cand, control))
quicker = gate.compare(gate.cycles(arm(5, usual=7.0)), gate.cycles(control))
assert gate.wider(*quicker) and gate.verdict(*quicker) == "WORSE", "quicker throughout but wider: refused as asked"
gate.WIDER_COUNTS = True
assert gate.verdict(*quicker) == "PASS"
gate.WIDER_COUNTS = False
assert read(arm(6, usual=10.3, slow=0.2), control) == "WORSE", "a slower median must fail whatever the tail does"
assert read(arm(7, slow=0.5, rss=1030), control) == "WORSE", "so must more memory"
# Two runs of one program. About 3% read WORSE by chance here and under 1% PASS, so allow a few in 20.
same = [read(arm(100 + i), arm(200 + i)) for i in range(20)]
assert same.count("NOT SHOWN") >= 17 and same.count("PASS") <= 1, same


def cell(median=1.0, ratio=1.0, p99=1.0, wide=0.003):
    pooled = {
        n: (r, r - wide, r + wide)
        for n, r in (("median", median), ("p95/p50", ratio), ("p99", p99), ("p95", median * ratio))
    }
    return pooled, {x: {n: v[0] for n, v in pooled.items()} for x in "DJ"}, 1.0


good, flat = cell(ratio=0.93, p99=0.9), cell()
grid = {str(k): flat for k in range(1, 17)} | {"13 api": flat, "13 drop_inc": flat}
assert set(gate.decide(grid).values()) == {"NOT SHOWN"}
won = grid | {"2": good, "3": good, "15": good}
assert gate.decide(won)["wake, 1 MiB"] == gate.decide(won)["both"] == "PASS"
assert gate.decide(won)["cap"] == "NOT SHOWN"
assert gate.decide(won | {"15": cell(ratio=1.004)})["both"] == "NOT SHOWN", "a holdout that leans the other way"
assert gate.decide(won | {"9": cell(median=1.008)})["wake, 1 MiB"] == "NOT SHOWN", "a guard not shown to be within 1%"
assert gate.decide(won | {"9": cell(median=1.03)})["wake, 1 MiB"] == "WORSE"
assert gate.decide(won | {"8": None})["wake, 1 MiB"] == "INVALID"
print("gate: ok")
