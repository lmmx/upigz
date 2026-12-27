#!/usr/bin/env python3
"""Reproducible extractor reconciling W3 physical i9 receipt 269128ff and
overnight diagnostic receipt 832366c2 against pay_once_fresh CP5b data."""

import collections
import csv
import glob
import json
import math
import os
import statistics as st

RECEIPT_269 = "/home/antigravity/wt/receipt-269128ff/20261227T055836Z/run"
RECEIPT_832 = "/home/antigravity/wt/receipt-832366c2/20261227T013206Z/run"
OUT_PATH = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "qualification",
    "w3_physical_269128ff_summary.json",
)


def pct(vals, p):
    sv = sorted(vals)
    idx = min(len(sv) - 1, max(0, int(p * len(sv))))
    return sv[idx]


def summarize_269128ff():
    report = json.load(open(os.path.join(RECEIPT_269, "report.json")))
    plan = json.load(open(os.path.join(RECEIPT_269, "plan.json")))
    raw_bytes = {k: v["raw_bytes"] for k, v in plan["corpora"].items()}
    chunk_kib = {k: v["chunk_kib"] for k, v in plan["corpora"].items()}

    groups = collections.defaultdict(list)
    with open(os.path.join(RECEIPT_269, "samples.jsonl")) as f:
        for line in f:
            s = json.loads(line)
            arm_base = s["arm"].split("-")[0]
            layout = s["arm"].split("-")[1]
            groups[(s["panel"], arm_base, layout)].append(s)

    # Aggregate pooled (D+J) per panel and arm_base, plus per-layout sd for budgeting
    panel_arms = collections.defaultdict(list)
    layout_sd = {}
    for (panel, arm_base, layout), rows in groups.items():
        if arm_base == "same":
            continue
        panel_arms[(panel, arm_base)].extend(rows)
        logs_api = [math.log(r["api_ms"][0]) for r in rows]
        logs_dinc = [math.log(r["api_ms"][0] + r["drop_ms"]) for r in rows]
        layout_sd[(panel, arm_base, layout)] = {
            "n": len(rows),
            "sd_log_api": round(st.stdev(logs_api), 6),
            "sd_log_dinc": round(st.stdev(logs_dinc), 6),
        }

    # Build paired cycle-level stats for cand vs ctrl and cand vs same (D and J)
    cells_out = {}
    for (panel, arm_base), rows in sorted(panel_arms.items()):
        parts = panel.split("-")
        mode = parts[0]
        how = parts[1]
        if mode == "oneshot":
            corpus = "-".join(parts[2:-1])
            threads = int(parts[-1])
        else:
            corpus = "-".join(parts[2:-1])
            threads = int(parts[-1])

        api_vals = [sum(r["api_ms"]) / len(r["api_ms"]) for r in rows]
        drop_vals = [r["drop_ms"] for r in rows]
        dinc_vals = [a + d for a, d in zip(api_vals, drop_vals)]
        mf_vals = [sum(r["minflt"]) / len(r["minflt"]) for r in rows]
        rss_vals = [r["rss_kb"] for r in rows]
        cpu_vals = [sum(r["cpu_ms"]) / len(r["cpu_ms"]) for r in rows]
        niv_vals = [sum(r["nivcsw"]) / len(r["nivcsw"]) for r in rows]

        rb = raw_bytes[corpus]
        api_p50 = pct(api_vals, 0.50)
        api_p95 = pct(api_vals, 0.95)
        api_p5 = pct(api_vals, 0.05)
        api_mean = st.mean(api_vals)
        drop_mean = st.mean(drop_vals)
        dinc_mean = st.mean(dinc_vals)
        dinc_p50 = pct(dinc_vals, 0.50)
        slow_15 = sum(1 for a in api_vals if a > 1.15 * api_p50) / len(api_vals)

        key = f"{panel}|{arm_base}"
        cells_out[key] = {
            "panel": panel,
            "mode": mode,
            "how": how,
            "corpus": corpus,
            "threads": threads,
            "chunk_kib": chunk_kib[corpus],
            "raw_bytes": rb,
            "arm": arm_base,
            "n_total": len(rows),
            "api_ms_mean": round(api_mean, 4),
            "api_ms_p5": round(api_p5, 4),
            "api_ms_p50": round(api_p50, 4),
            "api_ms_p95": round(api_p95, 4),
            "api_ms_max": round(max(api_vals), 4),
            "api_tail_p95_over_p50_minus1": round(api_p95 / api_p50 - 1.0, 5),
            "api_slow_gt_1p15_share": round(slow_15, 5),
            "api_gbps_mean": round((rb / 1e9) / (api_mean / 1e3), 4),
            "api_gbps_p50": round((rb / 1e9) / (api_p50 / 1e3), 4),
            "drop_ms_mean": round(drop_mean, 4),
            "drop_ns_per_b": round((drop_mean * 1e6) / rb, 5),
            "drop_inc_ms_mean": round(dinc_mean, 4),
            "drop_inc_ms_p50": round(dinc_p50, 4),
            "drop_inc_gbps_mean": round((rb / 1e9) / (dinc_mean / 1e3), 4),
            "drop_inc_gbps_p50": round((rb / 1e9) / (dinc_p50 / 1e3), 4),
            "minflt_p50": round(pct(mf_vals, 0.50), 1),
            "minflt_mean": round(st.mean(mf_vals), 1),
            "rss_hwm_mib_p50": round(pct(rss_vals, 0.50) / 1024.0, 3),
            "rss_hwm_mib_max": round(max(rss_vals) / 1024.0, 3),
            "cpu_ms_mean": round(st.mean(cpu_vals), 3),
            "nivcsw_mean": round(st.mean(niv_vals), 3),
            "sd_log_api_D": layout_sd[(panel, arm_base, "D")]["sd_log_api"],
            "sd_log_api_J": layout_sd[(panel, arm_base, "J")]["sd_log_api"],
            "sd_log_dinc_D": layout_sd[(panel, arm_base, "D")]["sd_log_dinc"],
            "sd_log_dinc_J": layout_sd[(panel, arm_base, "J")]["sd_log_dinc"],
        }

    # Extract J/D layout shifts from report.json
    jd_cand = []
    jd_ctrl = []
    for c in report["cells"]:
        for key, bucket in [("layout_cand", jd_cand), ("layout_ctrl", jd_ctrl)]:
            if key in c and c[key] is not None:
                v = c[key][0] if isinstance(c[key], list) else c[key]
                bucket.append(v)

    # Check A/A max half-width across all 160 intervals (from report.json)
    return {
        "receipt_commit": "269128ff8ae104b124a3a3f95a8ef0bd325a778e",
        "tarball_sha256": "e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb",
        "candidate_commit": "ce34024c93dd55e741837eebf7268f596785c3df",
        "outcome": report["outcome"],
        "aa_failures": report["aa_failures"],
        "variable_cells": report["variable"],
        "memory_over_1_10": report["memory_over_1.10"],
        "clock_mhz": report["clock_mhz"],
        "package_c_max": report["package_c_max"],
        "core_throttles": report["core_throttles"],
        "outside": report["outside"],
        "low_clock": report["low_clock"],
        "verdicts": report["verdicts_if_valid"],
        "cells": cells_out,
    }


def summarize_832366c2_diagnostics():
    groups = collections.defaultdict(list)
    for path in sorted(glob.glob(os.path.join(RECEIPT_832, "d*-fresh.csv"))):
        base = os.path.basename(path)
        setting = base.split("-", 1)[1].rsplit("-", 1)[0]
        with open(path) as f:
            for r in csv.DictReader(f):
                if r["alloc_mode"] != "calloc_4k" or r["metric"] != "call_ms":
                    continue
                arm = r["arm"]
                if "m3a_lin_composed_aa" in arm:
                    arm = "m3a_lin_composed"
                groups[(r["corpus"], setting, arm, int(r["chunk_kib"]), int(r["threads"]))].append(
                    (float(r["ms"]), float(r["drop_ms"]), int(r["minflt"]))
                )

    out = {}
    for (corpus, setting, arm, cb_kib, threads), vals in sorted(groups.items()):
        ms = [v[0] for v in vals]
        dr = [v[1] for v in vals]
        mf = [v[2] for v in vals]
        p50 = pct(ms, 0.50)
        p95 = pct(ms, 0.95)
        key = f"{corpus}|{setting}|{arm}"
        out[key] = {
            "corpus": corpus,
            "setting": setting,
            "arm": arm,
            "chunk_kib": cb_kib,
            "threads": threads,
            "n": len(ms),
            "call_ms_mean": round(st.mean(ms), 3),
            "call_ms_p5": round(pct(ms, 0.05), 3),
            "call_ms_p50": round(p50, 3),
            "call_ms_p95": round(p95, 3),
            "call_ms_max": round(max(ms), 3),
            "tail_p95_over_p50_minus1": round(p95 / p50 - 1.0, 4),
            "drop_ms_mean": round(st.mean(dr), 3),
            "minflt_p50": round(pct(mf, 0.50), 1),
        }
    return out


def main():
    os.makedirs(os.path.dirname(OUT_PATH), exist_ok=True)
    old_scratch = os.path.join(os.path.dirname(OUT_PATH), "w3_physical_269128ff_cells.json")
    if os.path.exists(old_scratch):
        os.remove(old_scratch)
    data = {
        "schema": "upigz-w3-physical-269128ff-reconciliation-v1",
        "physical_269128ff": summarize_269128ff(),
        "overnight_832366c2_fresh_diagnostics": summarize_832366c2_diagnostics(),
    }
    with open(OUT_PATH, "w") as f:
        json.dump(data, f, indent=2)
    print(f"Wrote {OUT_PATH} ({len(data['physical_269128ff']['cells'])} 269128ff cell-arm rows, "
          f"{len(data['overnight_832366c2_fresh_diagnostics'])} 832366c2 diag rows)")

    # Print key fresh calloc_4k cand rows for quick inspection
    print("\n--- 269128ff W3 M3a (cand) oneshot calloc_4k ---")
    for k, v in sorted(data["physical_269128ff"]["cells"].items()):
        if v["mode"] == "oneshot" and v["how"] == "calloc_4k" and v["arm"] == "cand":
            print(
                f"{v['corpus']:7s} t={v['threads']:2d} cb={v['chunk_kib']:4d}K "
                f"api={v['api_ms_mean']:6.2f}ms ({v['api_gbps_mean']:.2f}GB/s) "
                f"p50={v['api_ms_p50']:6.2f} p95={v['api_ms_p95']:6.2f} tail={v['api_tail_p95_over_p50_minus1']*100:4.1f}% "
                f"drop={v['drop_ms_mean']:5.2f}ms ({v['drop_ns_per_b']:.4f}ns/B) "
                f"dinc={v['drop_inc_ms_mean']:6.2f}ms ({v['drop_inc_gbps_mean']:.2f}GB/s) "
                f"mf={v['minflt_p50']:7.0f} rss={v['rss_hwm_mib_p50']:5.1f}MiB"
            )

    print("\n--- 832366c2 W3 M3a fresh quarter-chunk diagnostics ---")
    for k, v in sorted(data["overnight_832366c2_fresh_diagnostics"].items()):
        if v["arm"] == "m3a_lin_composed":
            print(
                f"{v['corpus']:7s} {v['setting']:18s} cb={v['chunk_kib']:4d}K "
                f"n={v['n']:3d} mean={v['call_ms_mean']:6.2f} p50={v['call_ms_p50']:6.2f} "
                f"p95={v['call_ms_p95']:6.2f} tail={v['tail_p95_over_p50_minus1']*100:4.1f}%"
            )


if __name__ == "__main__":
    main()
