#!/usr/bin/env python3
"""Compare frozen pre-implementation forecasts (committed at 2343123 BEFORE candidate code)
against controlled VM A/B receipts and Cachegrind counter deltas.
Reports both accurate forecasts and wrong predictions honestly.
"""

import json
import math
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
EV = ROOT / "research/resource_model/evidence"


def score_ab(ab_path, forecast_key_map, title):
    frozen = json.loads((EV / "candidate_forecasts_frozen.json").read_text())
    ab = json.loads(Path(ab_path).read_text())
    print(f"\n================ {title} ================")
    print(
        f"{'Workload':20s} {'Split':7s} {'Cell':10s} | {'Pred':>7s} {'Obs':>7s} {'CI':>15s} | {'Err%':>7s} {'Sign':>5s} {'Verdict'}"
    )
    errs = []
    sign_ok = 0
    total = 0
    for row in ab:
        wl = row["workload"]
        cell = f"{row['contract']}_t{row['threads']}"
        fkey = forecast_key_map.get((row["contract"], row["threads"]))
        if not fkey or wl not in frozen["workloads"]:
            continue
        wrec = frozen["workloads"][wl]
        pred = wrec["calibrated_vm_forecasts"][fkey]
        obs = row["wall_ratio"]
        err_pct = 100.0 * (pred - obs) / obs
        errs.append(abs(err_pct))
        same_dir = (pred < 1.0 and obs < 1.0) or (pred > 1.0 and obs > 1.0) or (abs(pred - 1.0) < 0.005 and row["verdict"] == "INCONCLUSIVE")
        sign_ok += int(same_dir)
        total += 1
        print(
            f"{wl:20s} {wrec['split']:7s} {cell:10s} | {pred:6.3f}x {obs:6.3f}x [{row['wall_lo']:.3f},{row['wall_hi']:.3f}] | {err_pct:+6.2f}% {'OK' if same_dir else 'MISS':>5s} {row['verdict']}"
        )
    if errs:
        print(
            f"Summary ({total} cells): MAPE={statistics.mean(errs):.2f}%  MedianAPE={statistics.median(errs):.2f}%  Sign/Direction={sign_ok}/{total}"
        )


def main():
    if (EV / "ab_c1_keep_out_len.json").exists():
        score_ab(
            EV / "ab_c1_keep_out_len.json",
            {("stream", 1): "C1_s_t1_ratio", ("stream", 4): "C1_s_t4_ratio", ("fresh", 4): "C1_f_t4_ratio"},
            "C1 (keep-out-len alone) vs Frozen Pre-Implementation Forecast",
        )
    if (EV / "ab_c1_c2_c3.json").exists():
        score_ab(
            EV / "ab_c1_c2_c3.json",
            {
                ("stream", 1): "C2_s_t1_ratio",
                ("fresh", 1): "C2_f_t1_ratio",
                ("stream", 4): "C1_s_t4_ratio",
                ("fresh", 4): "C1_f_t4_ratio",
            },
            "C1+C2+C3 (direct-1t + keep-out-len + parallel cleanups) vs Frozen Pre-Implementation Forecast",
        )


if __name__ == "__main__":
    main()
