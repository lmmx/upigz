#!/usr/bin/env python3
"""Indicative cloud-VM shuffled paired A/B sanity check (round 0 dropped, log-GM + 95% t-CI).

NOTE: Cloud VM wall-clock timings are indicative sanity checks ONLY — never physical acceptance.
Reads UPIGZ_CORPORA and CARGO_TARGET_DIR from environment.
"""

import json
import math
import os
import random
import statistics
import subprocess
import sys
import time
from pathlib import Path

# Two-sided 95% Student's t critical values by df
T_CRIT_95 = {
    4: 2.7764,
    5: 2.5706,
    6: 2.4469,
    7: 2.3646,
    8: 2.3060,
    9: 2.2622,
    10: 2.2281,
}

def time_cmd(cmd: list[str], env: dict[str, str]) -> float:
    t0 = time.perf_counter()
    subprocess.run(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    return (time.perf_counter() - t0) * 1000.0

def log_gm_ci(ratios: list[float]) -> tuple[float, float, float]:
    logs = [math.log(r) for r in ratios]
    n = len(logs)
    mu = statistics.mean(logs)
    sd = statistics.stdev(logs) if n > 1 else 0.0
    tval = T_CRIT_95.get(n - 1, 2.2622)
    half = tval * sd / math.sqrt(n) if n > 1 else 0.0
    return (math.exp(mu), math.exp(mu - half), math.exp(mu + half))

def main() -> None:
    out_json = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("data/cp3_ab.json")
    rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 11  # round 0 dropped -> n = 10
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    binary = target_dir / "release" / "upigz_w5_repairs"
    env = os.environ.copy()
    rng = random.Random(0x5735_5245)

    cases = [
        ("heldout-stored_c1M", ["cg-base", "heldout-stored.gz", "fresh", "1048576"],
         ["cg-rep", "heldout-stored.gz", "rep", "1048576", "0", "1"], "defect"),
        ("heldout-multimember_c64K", ["cg-base", "heldout-multimember.gz", "fresh", "65536"],
         ["cg-rep", "heldout-multimember.gz", "rep", "65536", "0", "1"], "defect"),
        ("probe_d1_len258", ["probe-base", "match_d1_len258", "p2"],
         ["probe-rep", "match_d1_len258", "p2_skip0"], "defect"),
        ("cg_wd-16_c1M", ["cg-base", "cg_wd-16.json.gz", "fresh", "1048576"],
         ["cg-rep", "cg_wd-16.json.gz", "rep", "1048576", "0", "1"], "normal"),
        ("cg_source-8_c1M", ["cg-base", "cg_source-8.tar.gz", "fresh", "1048576"],
         ["cg-rep", "cg_source-8.tar.gz", "rep", "1048576", "0", "1"], "normal"),
        ("cg_binary-8_c1M", ["cg-base", "cg_binary-8.tar.gz", "fresh", "1048576"],
         ["cg-rep", "cg_binary-8.tar.gz", "rep", "1048576", "0", "1"], "normal"),
        ("cg_heldout-docs-8_c1M", ["cg-base", "cg_heldout-docs-8.tar.gz", "fresh", "1048576"],
         ["cg-rep", "cg_heldout-docs-8.tar.gz", "rep", "1048576", "0", "1"], "normal"),
        ("cg_heldout-elf-l9-8_c1M", ["cg-base", "cg_heldout-elf-l9-8.tar.gz", "fresh", "1048576"],
         ["cg-rep", "cg_heldout-elf-l9-8.tar.gz", "rep", "1048576", "0", "1"], "normal"),
        ("cg_heldout-logs-l1-8_c1M", ["cg-base", "cg_heldout-logs-l1-8.tar.gz", "fresh", "1048576"],
         ["cg-rep", "cg_heldout-logs-l1-8.tar.gz", "rep", "1048576", "0", "1"], "normal"),
    ]

    summary = {"note": "indicative cloud VM sanity check only; round 0 dropped; ratio < 1.0 means repaired faster", "rounds": rounds, "cases": {}}
    for name, base_args, rep_args, kind in cases:
        ratios = []
        base_ms = []
        rep_ms = []
        for r in range(rounds):
            order = [("base", base_args), ("rep", rep_args)]
            rng.shuffle(order)
            t = {}
            for lbl, a in order:
                t[lbl] = time_cmd([str(binary), *a], env)
            if r == 0:
                continue  # drop warmup round 0
            base_ms.append(t["base"])
            rep_ms.append(t["rep"])
            ratios.append(t["rep"] / t["base"])
        gm, lo, hi = log_gm_ci(ratios)
        summary["cases"][name] = {
            "kind": kind,
            "base_median_ms": round(statistics.median(base_ms), 3),
            "rep_median_ms": round(statistics.median(rep_ms), 3),
            "ratio_gm": round(gm, 4),
            "ci95_lo": round(lo, 4),
            "ci95_hi": round(hi, 4),
            "n": len(ratios),
        }
        print(f"[AB {kind}] {name}: base={summary['cases'][name]['base_median_ms']}ms "
              f"rep={summary['cases'][name]['rep_median_ms']}ms "
              f"ratio={gm:.4f} [{lo:.4f}, {hi:.4f}]", flush=True)

    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(summary, indent=2) + "\n")
    print(f"Wrote {out_json}")

if __name__ == "__main__":
    main()
