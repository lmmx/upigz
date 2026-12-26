#!/usr/bin/env python3
"""Analyze paired shuffled A/B CSV from w2_bench (round 0 dropped, 11 post-warmup rounds).

Computes log-scale geometric mean throughput (GB/s), call-only vs drop-included fresh GB/s,
paired ratios vs m0_master, m0_branchless_gp, and m1_lin with 95% Student's t-CI (df = n-1).
"""

from __future__ import annotations

import csv
import json
import math
from collections import defaultdict
from pathlib import Path

# Two-sided 95% Student's t critical value for df = 1..30 (df=10 -> 2.22813885)
T_CRIT_95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.2281388519649385, 11: 2.201, 12: 2.179,
    13: 2.160, 14: 2.145, 15: 2.131, 20: 2.086,
}


def gm(vals: list[float]) -> float:
    return math.exp(sum(math.log(v) for v in vals) / len(vals))


def ratio_gm_ci(num: list[float], den: list[float]) -> tuple[float, float, float]:
    assert len(num) == len(den) and len(num) >= 2
    logs = [math.log(a / b) for a, b in zip(num, den)]
    n = len(logs)
    mu = sum(logs) / n
    var = sum((x - mu) ** 2 for x in logs) / (n - 1)
    se = math.sqrt(var / n)
    t = T_CRIT_95.get(n - 1, 1.96)
    return math.exp(mu), math.exp(mu - t * se), math.exp(mu + t * se)


def main() -> None:
    here = Path(__file__).resolve().parent
    csv_path = here / "data" / "bench_ab.csv"
    rows = defaultdict(lambda: defaultdict(dict))  # (mode, corpus, threads) -> arm -> round -> row
    out_bytes = {}
    with csv_path.open() as f:
        for r in csv.DictReader(f):
            rnd = int(r["round"])
            if rnd == 0:
                continue  # drop warmup round 0
            key = (r["mode"], r["corpus"], int(r["threads"]))
            rows[key][r["arm"]][rnd] = (
                float(r["dec_ms"]), float(r["drop_ms"]), float(r["tot_ms"])
            )
            out_bytes[r["corpus"]] = int(r["out_bytes"])

    arms = ["m3a_lin", "m1_lin", "m0_branchless_gp", "m0_fastskip", "m0_master"]
    summary = {}

    for mode in ("stream", "fresh"):
        print(f"\n=== {mode.upper()} | Round 0 dropped (11 rounds, log-scale GM, cloud VM indicative only) ===")
        for corpus in ("wd-256", "wd-64", "binary", "source"):
            nb = out_bytes[corpus]
            print(f"\n-- {corpus} ({nb/1e6:.2f} MB) --")
            hdr = f"{'t':>2s} {'arm':18s} {'dec_ms':>8s} {'drop_ms':>8s} {'GB/s':>7s} {'tot_GB/s':>8s} {'vs m0_bl [95% CI]':>24s} {'vs m1_lin [95% CI]':>24s}"
            print(hdr)
            for t in (1, 2, 4):
                key = (mode, corpus, t)
                if key not in rows:
                    continue
                data = rows[key]
                rnds = sorted(data["m3a_lin"].keys())
                bl_dec = [data["m0_branchless_gp"][r][0] for r in rnds]
                m1_dec = [data["m1_lin"][r][0] for r in rnds]
                for arm in arms:
                    decs = [data[arm][r][0] for r in rnds]
                    drops = [data[arm][r][1] for r in rnds]
                    tots = [data[arm][r][2] for r in rnds]
                    d_gm = gm(decs)
                    dr_mean = sum(drops) / len(drops)
                    t_gm = gm(tots)
                    gbs = (nb / 1e9) / (d_gm / 1e3)
                    tgbs = (nb / 1e9) / (t_gm / 1e3)
                    r_bl = ratio_gm_ci(decs, bl_dec)
                    r_m1 = ratio_gm_ci(decs, m1_dec)
                    r_m0 = ratio_gm_ci(decs, [data["m0_master"][r][0] for r in rnds])
                    s_bl = "1.0000" if arm == "m0_branchless_gp" else f"{r_bl[0]:.4f} [{r_bl[1]:.4f},{r_bl[2]:.4f}]"
                    s_m1 = "1.0000" if arm == "m1_lin" else f"{r_m1[0]:.4f} [{r_m1[1]:.4f},{r_m1[2]:.4f}]"
                    print(f"{t:2d} {arm:18s} {d_gm:8.3f} {dr_mean:8.3f} {gbs:7.3f} {tgbs:8.3f} {s_bl:>24s} {s_m1:>24s}")
                    summary[f"{mode}/{corpus}/t{t}/{arm}"] = {
                        "dec_ms_gm": round(d_gm, 4),
                        "drop_ms_mean": round(dr_mean, 4),
                        "tot_ms_gm": round(t_gm, 4),
                        "gbs_call": round(gbs, 4),
                        "gbs_tot": round(tgbs, 4),
                        "ratio_vs_m0_bl": [round(x, 4) for x in r_bl],
                        "ratio_vs_m1_lin": [round(x, 4) for x in r_m1],
                        "ratio_vs_m0_master": [round(x, 4) for x in r_m0],
                    }

    out_json = here / "data" / "bench_summary.json"
    out_json.write_text(json.dumps(summary, indent=2) + "\n")
    print(f"\nWrote {out_json}")


if __name__ == "__main__":
    main()
