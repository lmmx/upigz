#!/usr/bin/env python3
"""Score observed VM A/B results against the frozen pre-implementation CLI forecast."""

import json
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parent / "evidence"
FROZEN = EVIDENCE / "cli_forecasts_frozen.json"
AB = EVIDENCE / "vm_ab_m2.json"
OUT = EVIDENCE / "forecast_score.json"


def main():
    frozen = json.loads(FROZEN.read_text())
    ab = json.loads(AB.read_text())

    fc_map = {
        (c["workload"], c["threads"]): c
        for c in frozen["vm_cells"]
    }
    scored = []
    primary_pass = True
    guard_pass = True
    for cell in ab["cells"]:
        ratio = cell["wall_ratio"][0]
        lo, hi = cell["wall_ratio"][1], cell["wall_ratio"][2]
        gain_pct = round(100.0 * (1.0 / ratio - 1.0), 2)
        entry = {
            "kind": cell["kind"],
            "layout": cell["layout"],
            "corpus": cell["corpus"],
            "threads": cell["threads"],
            "base_wall_ms": cell["base_wall_ms"],
            "cand_wall_ms": cell["cand_wall_ms"],
            "observed_ratio": ratio,
            "observed_ci95": [lo, hi],
            "observed_gain_pct": gain_pct,
            "aa_ratio": cell["aa_ratio"][0],
            "cpu_ratio": cell["cpu_ratio"][0],
            "rss_delta_mib": cell["rss_delta_mib"],
            "base_minflt": cell["base_minflt"],
            "cand_minflt": cell["cand_minflt"],
        }
        key = (cell["corpus"], cell["threads"])
        if cell["kind"] == "cli" and key in fc_map and fc_map[key]["split"] == "primary":
            fc = fc_map[key]
            entry["predicted_ratio"] = fc["predicted_ratio"]
            entry["predicted_gain_pct"] = fc["predicted_throughput_gain_pct"]
            entry["ratio_err_pp"] = round(100.0 * (ratio - fc["predicted_ratio"]), 2)
            entry["predicted_rss_delta_mib"] = fc["predicted_rss_delta_mib"]
            if cell["threads"] == 4:
                entry["meets_10pct_bar"] = hi <= (1.0 / 1.10)
                if not (ratio <= 1.0 / 1.10):
                    primary_pass = False
        elif cell["kind"] in ("cli", "cli-pipe", "cli-stdin", "stream", "fresh"):
            # Guard: must not regress > 5% beyond noise (lo > 1.05)
            regressed = lo > 1.05
            entry["guard_ok"] = not regressed
            if regressed:
                guard_pass = False
        scored.append(entry)

    payload = {
        "schema": "upigz-cli-forecast-score/v1",
        "primary_4t_ge_10pct": primary_pass,
        "all_guards_ok": guard_pass,
        "cells": scored,
    }
    OUT.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"wrote {OUT}")
    print(f"primary_4t_ge_10pct={primary_pass}  all_guards_ok={guard_pass}")
    for s in scored:
        extra = ""
        if "predicted_ratio" in s:
            extra = f" pred={s['predicted_ratio']:.4f} err={s['ratio_err_pp']:+.2f}pp"
        elif "guard_ok" in s:
            extra = f" guard={'OK' if s['guard_ok'] else 'FAIL'}"
        print(
            f"  {s['kind']:9s} {s['layout']} {s['corpus']:11s} {s['threads']:2d}T: "
            f"ratio={s['observed_ratio']:.4f} [{s['observed_ci95'][0]:.4f},{s['observed_ci95'][1]:.4f}] "
            f"({s['observed_gain_pct']:+5.1f}%) dRSS={s['rss_delta_mib']:+6.1f}M "
            f"flt={s['base_minflt']:5d}->{s['cand_minflt']:5d}{extra}"
        )


if __name__ == "__main__":
    main()
