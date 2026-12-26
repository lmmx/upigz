#!/usr/bin/env python3
"""Indicative cloud VM shuffled paired A/B sanity check (round 0 dropped, log-GM + 95% t-CI).

NOTE: Cloud VM wall-clock timings are indicative sanity-checks ONLY. Physical acceptance on
bare-metal i9-10900K uses deterministic objdump, Valgrind Cachegrind, DRAM B/B, and the
calibrated analytical cycle model (`w5_price_model.py`).
"""
from __future__ import annotations

import csv
import json
import math
import os
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "/tmp/w5-corpus"))
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "/tmp/w5-targets/independent-pricing"))
CAND_BIN = TARGET / "release" / "upigz_w5_candidate"

# Student's t critical value (two-sided 95%) for small df
T_CRIT_95 = {1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228}


def paired_log_gm(num_vals: list[float], den_vals: list[float]) -> dict:
    ratios = [math.log(a / b) for a, b in zip(num_vals, den_vals) if a > 0 and b > 0]
    n = len(ratios)
    if n == 0:
        return {"n": 0, "gm": float("nan"), "ci_lo": float("nan"), "ci_hi": float("nan")}
    mean = sum(ratios) / n
    if n == 1:
        g = math.exp(mean)
        return {"n": 1, "gm": g, "ci_lo": g, "ci_hi": g}
    var = sum((x - mean) ** 2 for x in ratios) / (n - 1)
    se = math.sqrt(var / n)
    tcrit = T_CRIT_95.get(n - 1, 2.0)
    return {
        "n": n,
        "gm": math.exp(mean),
        "ci_lo": math.exp(mean - tcrit * se),
        "ci_hi": math.exp(mean + tcrit * se),
    }


def main() -> int:
    rounds = 6  # round 0 dropped -> 5 measured rounds
    threads = "1,2,4"
    arms = "w5_candidate,w5_direct_1t,w5_split_direct_2t,w5_decoupled_spsc_2t,w5_highthread,w3_m3a_lin_composed,w3_m3a_matched"
    cmd = [str(CAND_BIN), "bench", str(CORPORA), str(rounds), threads, arms]
    print(f"[ab] Running: {' '.join(cmd)}")
    proc = subprocess.run(cmd, capture_output=True, text=True, check=True)
    csv_path = DATA / "cp3_indicative_ab.csv"
    csv_path.write_text(proc.stdout)

    rows = list(csv.DictReader(proc.stdout.splitlines()))
    grouped: dict = defaultdict(lambda: defaultdict(list))
    out_bytes: dict = {}
    for r in rows:
        rnd = int(r["round"])
        if rnd == 0:
            continue  # drop warmup round 0
        key = (r["mode"], r["corpus"], int(r["threads"]))
        grouped[key][r["arm"]].append((rnd, float(r["dec_ms"]), float(r["drop_ms"]), float(r["tot_ms"])))
        out_bytes[r["corpus"]] = int(r["out_bytes"])

    summary = {"note": "INDICATIVE VM SANITY CHECK ONLY (round 0 dropped, 95% Student t-CI)", "cells": []}
    for (mode, corpus, t), arm_map in sorted(grouped.items()):
        ob = out_bytes[corpus]
        # Align by round
        def by_rnd(arm_name: str, field_idx: int) -> list[float]:
            vals = sorted(arm_map.get(arm_name, []), key=lambda x: x[0])
            return [x[field_idx] for x in vals]

        gbs = {}
        for a in arm_map:
            ms_vals = by_rnd(a, 1)  # dec_ms (call_only)
            tot_vals = by_rnd(a, 3)  # tot_ms (drop_included)
            med_dec = sorted(ms_vals)[len(ms_vals) // 2]
            med_tot = sorted(tot_vals)[len(tot_vals) // 2]
            gbs[a] = {
                "dec_ms_med": round(med_dec, 3),
                "tot_ms_med": round(med_tot, 3),
                "call_gbs": round(ob / (med_dec * 1e6), 4) if med_dec > 0 else 0.0,
                "drop_gbs": round(ob / (med_tot * 1e6), 4) if med_tot > 0 else 0.0,
            }

        cell = {"mode": mode, "corpus": corpus, "threads": t, "out_bytes": ob, "arms": gbs, "ratios": {}}
        if "w5_candidate" in arm_map and "w3_m3a_lin_composed" in arm_map:
            cell["ratios"]["w5_vs_w3_m3a_dec"] = paired_log_gm(by_rnd("w5_candidate", 1), by_rnd("w3_m3a_lin_composed", 1))
        if "w5_candidate" in arm_map and "w3_m3a_matched" in arm_map:
            cell["ratios"]["w5_vs_w3_matched_dec"] = paired_log_gm(by_rnd("w5_candidate", 1), by_rnd("w3_m3a_matched", 1))
        if "w5_split_direct_2t" in arm_map and "w5_direct_1t" in arm_map:
            cell["ratios"]["split2t_vs_direct1t_dec"] = paired_log_gm(by_rnd("w5_split_direct_2t", 1), by_rnd("w5_direct_1t", 1))
        if "w5_split_direct_2t" in arm_map and "w5_decoupled_spsc_2t" in arm_map:
            cell["ratios"]["split2t_vs_spsc2t_dec"] = paired_log_gm(by_rnd("w5_split_direct_2t", 1), by_rnd("w5_decoupled_spsc_2t", 1))
        summary["cells"].append(cell)

    (DATA / "cp3_indicative_ab_summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(f"[ab] Saved {len(summary['cells'])} cells to {DATA / 'cp3_indicative_ab_summary.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
