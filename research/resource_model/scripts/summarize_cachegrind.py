#!/usr/bin/env python3
"""Compare Cachegrind hardware-independent counters (Ir, Dr, Dw, D1m, DLm, Bcm)
for published upigz 0.1.0 vs candidate C1+C2+C3, and check correspondence with the
executable resource model's byte-traffic primitives.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
EV = ROOT / "research/resource_model/evidence"


def main():
    c0 = json.loads((EV / "cachegrind_0_1_0.json").read_text())
    c1 = json.loads((EV / "cachegrind_c1_c2_c3.json").read_text())
    m0 = {(r["workload"], r["threads"]): r for r in json.loads((EV / "model_0_1_0.json").read_text())}
    map0 = {(r["workload"], r["threads"], r["contract"]): r for r in c0}
    map1 = {(r["workload"], r["threads"], r["contract"]): r for r in c1}

    print(
        f"{'Workload':18s} {'Cell':9s} | {'dIr%':>7s} {'dDr%':>7s} {'dDw%':>7s} {'dD1m%':>7s} {'dDLm%':>7s} {'dBcm%':>7s} | {'0.1.0 Ir/B':>10s} {'Cand Ir/B':>10s}"
    )
    for key in sorted(map0.keys()):
        if key not in map1:
            continue
        r0, r1 = map0[key], map1[key]
        wl, t, ct = key
        u = m0[(wl, t)]["decoded_bytes"]
        pct = lambda a, b: 100.0 * (b - a) / max(1, a)
        d1m0, d1m1 = r0["D1mr"] + r0["D1mw"], r1["D1mr"] + r1["D1mw"]
        dlm0, dlm1 = r0["DLmr"] + r0["DLmw"], r1["DLmr"] + r1["DLmw"]
        print(
            f"{wl:18s} t={t} {ct:6s} | {pct(r0['Ir'], r1['Ir']):+6.1f}% {pct(r0['Dr'], r1['Dr']):+6.1f}% "
            f"{pct(r0['Dw'], r1['Dw']):+6.1f}% {pct(d1m0, d1m1):+6.1f}% {pct(dlm0, dlm1):+6.1f}% "
            f"{pct(r0['Bcm'], r1['Bcm']):+6.1f}% | {r0['Ir']/u:10.2f} {r1['Ir']/u:10.2f}"
        )


if __name__ == "__main__":
    main()
