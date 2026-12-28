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
assert quicker[0]["p95/p50"][1] > 1 and gate.verdict(*quicker) == "PASS", "p95 falls, and the median more"
assert read(arm(6, usual=10.3, slow=0.2), control) == "WORSE", "a slower median must fail whatever the tail does"
assert read(arm(7, slow=0.5, rss=1030), control) == "WORSE", "so must more memory"
# Two runs of one program. About 3% read WORSE by chance here and under 1% PASS, so allow a few in 20.
same = [read(arm(100 + i), arm(200 + i)) for i in range(20)]
assert same.count("NOT SHOWN") >= 17 and same.count("PASS") <= 1, same


def cell(median=1.0, p95=1.0, wide=0.003, memory=1.0):
    pooled = {n: (r, r - wide, r + wide) for n, r in (("median", median), ("p95", p95))}
    return pooled, {x: {n: v[0] for n, v in pooled.items()} for x in "DJ"}, memory


good, flat = cell(p95=0.93), cell()
assert gate.verdict(*good) == "PASS" and gate.verdict(*flat) == "NOT SHOWN"
assert gate.verdict(*cell(median=1.004, p95=0.93)) == "WORSE", "any median regression beyond noise"
assert gate.verdict(*cell(p95=0.93, wide=0.02)) == "NOT SHOWN", "a median too noisy to tell"
assert gate.verdict(*cell(p95=0.995)) == "NOT SHOWN", "too small a fall"
assert gate.verdict(good[0], good[1] | {"J": {"p95": 1.01}}, 1.0) == "NOT SHOWN", "one layout only"
grid = {str(k): flat for k in range(1, 17)} | {"13 api": flat, "13 drop_inc": flat}
assert set(gate.decide(grid).values()) == {"NOT SHOWN"}
won = grid | {"2": good, "3": good, "15": good}
assert gate.decide(won)["wake, 1 MiB"] == gate.decide(won)["both"] == "PASS"
assert gate.decide(won)["cap"] == "NOT SHOWN"
assert gate.decide(won | {"15": cell(p95=1.004)})["both"] == "NOT SHOWN", "a holdout that leans the other way"
assert gate.decide(won | {"9": cell(wide=0.02)})["wake, 1 MiB"] == "NOT SHOWN", "a guard measured too loosely"
assert gate.decide(won | {"9": cell(median=1.004)})["wake, 1 MiB"] == "WORSE"
assert gate.decide(won | {"8": None})["wake, 1 MiB"] == "INVALID"
print("gate: ok")
