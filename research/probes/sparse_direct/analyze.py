#!/usr/bin/env python3
"""Analyze paired, shuffled same-binary A/B benchmark data (round 0 dropped)."""

import csv
import math
import sys
from collections import defaultdict

# Two-sided 95% Student's t critical value for df = 10 (11 measured rounds).
T95 = {
    5: 2.570582,
    6: 2.446912,
    7: 2.364624,
    8: 2.306004,
    9: 2.262157,
    10: 2.228139,
    11: 2.200985,
    14: 2.144787,
    19: 2.093024,
}


def gmean_ci(xs):
    n = len(xs)
    logs = [math.log(x) for x in xs]
    mu = sum(logs) / n
    if n < 2:
        return math.exp(mu), math.exp(mu), math.exp(mu)
    var = sum((v - mu) ** 2 for v in logs) / (n - 1)
    se = math.sqrt(var / n)
    t = T95.get(n - 1, 1.959964)
    return math.exp(mu), math.exp(mu - t * se), math.exp(mu + t * se)


def gmean(xs):
    return math.exp(sum(math.log(x) for x in xs) / len(xs))


def parse_bench(path):
    m2 = []
    m4_single = []
    m4_scan = []
    section = "M2"
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            if line == "#M4_SINGLE":
                section = "M4_SINGLE"
                continue
            if line == "#M4_SCAN":
                section = "M4_SCAN"
                continue
            if line.startswith("round,"):
                continue
            parts = line.split(",")
            if section == "M2":
                r, corpus, ck, arm, c_ns, w_ns, p_ns, tot_ns, ob = parts
                r = int(r)
                if r == 0:
                    continue
                m2.append(
                    {
                        "round": r,
                        "corpus": corpus,
                        "ck": int(ck),
                        "arm": arm,
                        "c": int(c_ns),
                        "w": int(w_ns),
                        "p": int(p_ns),
                        "tot": int(tot_ns),
                        "bytes": int(ob),
                    }
                )
            elif section == "M4_SINGLE":
                r, op, ns, composes = parts
                r = int(r)
                if r == 0:
                    continue
                m4_single.append(
                    {
                        "round": r,
                        "op": op,
                        "ns": int(ns),
                        "composes": int(composes),
                    }
                )
            elif section == "M4_SCAN":
                r, n, algo, ns, composes, bars = parts
                r = int(r)
                if r == 0:
                    continue
                m4_scan.append(
                    {
                        "round": r,
                        "n": int(n),
                        "algo": algo,
                        "ns": int(ns),
                        "composes": int(composes),
                        "bars": int(bars),
                    }
                )
    return m2, m4_single, m4_scan


def main():
    path = sys.argv[1]
    m2, m4_single, m4_scan = parse_bench(path)

    # Group M2 by (corpus, ck, round) -> arm -> row
    groups = defaultdict(lambda: defaultdict(dict))
    out_bytes = {}
    for row in m2:
        key = (row["corpus"], row["ck"])
        groups[key][row["round"]][row["arm"]] = row
        out_bytes[key] = row["bytes"]

    print("=== M2 SUMMARY (11 rounds, round 0 dropped, geometric mean + 95% t-CI) ===")
    arms = ["u8_direct", "m0_u16_full", "u16_ring", "m2a", "m2b", "m2c"]
    for key in sorted(groups.keys()):
        corpus, ck = key
        by_r = groups[key]
        rounds = sorted(by_r.keys())
        b = out_bytes[key]
        print(f"\n--- {corpus} chunk={ck}KiB (bytes={b}, rounds={len(rounds)}) ---")
        print(
            f"{'arm':<13} {'const_ms':>9} {'win_ms':>8} {'patch_ms':>9} {'total_ms':>9} {'GB/s':>7} "
            f"{'vs_M0_tot':>23} {'vs_u8_const':>23} {'vs_M0_patch':>23}"
        )
        for arm in arms:
            cs = [by_r[r][arm]["c"] / 1e6 for r in rounds]
            ws = [by_r[r][arm]["w"] / 1e6 for r in rounds]
            ps = [by_r[r][arm]["p"] / 1e6 for r in rounds]
            ts = [by_r[r][arm]["tot"] / 1e6 for r in rounds]
            c_gm = gmean(cs)
            w_gm = gmean(ws) if all(x > 0 for x in ws) else 0.0
            p_gm = gmean(ps) if all(x > 0 for x in ps) else 0.0
            t_gm = gmean(ts)
            gbs = (b / 1e9) / (t_gm / 1e3)
            r_m0 = [by_r[r][arm]["tot"] / by_r[r]["m0_u16_full"]["tot"] for r in rounds]
            gm_m0, lo_m0, hi_m0 = gmean_ci(r_m0)
            r_u8 = [by_r[r][arm]["c"] / by_r[r]["u8_direct"]["c"] for r in rounds]
            gm_u8, lo_u8, hi_u8 = gmean_ci(r_u8)
            if all(by_r[r][arm]["p"] > 0 for r in rounds):
                r_p = [by_r[r][arm]["p"] / by_r[r]["m0_u16_full"]["p"] for r in rounds]
                gm_p, lo_p, hi_p = gmean_ci(r_p)
                ps_str = f"{gm_p:.3f} [{lo_p:.3f},{hi_p:.3f}]"
            else:
                ps_str = "n/a"
            print(
                f"{arm:<13} {c_gm:9.3f} {w_gm:8.3f} {p_gm:9.3f} {t_gm:9.3f} {gbs:7.3f} "
                f"{gm_m0:.3f} [{lo_m0:.3f},{hi_m0:.3f}] {gm_u8:.3f} [{lo_u8:.3f},{hi_u8:.3f}] {ps_str:>23}"
            )
        # Paired M2b vs M2a and M2c vs M2a
        for cmp_arm in ["m2b", "m2c"]:
            rc = [by_r[r][cmp_arm]["c"] / by_r[r]["m2a"]["c"] for r in rounds]
            rt = [by_r[r][cmp_arm]["tot"] / by_r[r]["m2a"]["tot"] for r in rounds]
            gc, lc, hc = gmean_ci(rc)
            gt, lt, ht = gmean_ci(rt)
            print(
                f"  paired {cmp_arm}/m2a: construct={gc:.3f} [{lc:.3f},{hc:.3f}], total={gt:.3f} [{lt:.3f},{ht:.3f}]"
            )

    print("\n=== M4 SINGLE COMPOSE (511 composes/round, real wd-64 WindowMaps) ===")
    s_by_r = defaultdict(dict)
    s_comp = 511
    for row in m4_single:
        s_by_r[row["round"]][row["op"]] = row["ns"]
        s_comp = row["composes"]
    s_rounds = sorted(s_by_r.keys())
    print(f"{'op':<20} {'us/compose':>11} {'vs_dense':>23}")
    for op in ["dense", "sparse_preindexed", "sparse_extract", "sparse_bitmap"]:
        per = [s_by_r[r][op] / 1e3 / s_comp for r in s_rounds]
        rat = [s_by_r[r][op] / s_by_r[r]["dense"] for r in s_rounds]
        gm, lo, hi = gmean_ci(rat)
        print(f"{op:<20} {gmean(per):11.2f} {gm:.3f} [{lo:.3f},{hi:.3f}]")

    print("\n=== M4 PREFIX SCAN (11 rounds, round 0 dropped, real wd-64 WindowMaps) ===")
    sc_by_n = defaultdict(lambda: defaultdict(dict))
    sc_meta = {}
    for row in m4_scan:
        sc_by_n[row["n"]][row["round"]][row["algo"]] = row["ns"]
        sc_meta[(row["n"], row["algo"])] = (row["composes"], row["bars"])
    for n in sorted(sc_by_n.keys()):
        by_r = sc_by_n[n]
        rs = sorted(by_r.keys())
        print(f"\n--- n={n} ---")
        print(f"{'algo':<26} {'ms':>8} {'us/n':>8} {'composes':>9} {'barriers':>9} {'vs_serial_dense':>23} {'speedup':>8}")
        for algo in [
            "serial_dense",
            "serial_sparse_preindexed",
            "serial_sparse_extract",
            "blelloch_4t",
            "chunked_4t",
        ]:
            ms = [by_r[r][algo] / 1e6 for r in rs]
            rat = [by_r[r][algo] / by_r[r]["serial_dense"] for r in rs]
            gm, lo, hi = gmean_ci(rat)
            comp, bars = sc_meta[(n, algo)]
            print(
                f"{algo:<26} {gmean(ms):8.3f} {gmean(ms)*1e3/n:8.2f} {comp:9d} {bars:9d} "
                f"{gm:.3f} [{lo:.3f},{hi:.3f}] {1.0/gm:8.2f}x"
            )


if __name__ == "__main__":
    main()
