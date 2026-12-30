#!/usr/bin/env python3
"""Controlled mirrored-pair A/B for:
  1. CLI end-to-end (`upigz -p 1` and `-p 4`, launch-to-exit to /dev/null): 0.1.0 vs C1+C2+C3
  2. Direct head-to-head at 1 worker: C1+C2+C3 vs libdeflate (fresh) and zlib (stream)
"""

import json
import math
import os
import statistics
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
WL_DIR = ROOT / "target/workloads"
EV = ROOT / "research/resource_model/evidence"

T95 = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
]


def t_crit(df):
    return T95[min(max(df, 1), len(T95)) - 1]


def run_cli(cmd):
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    err = p.stderr.read().decode().strip()
    p.stderr.close()
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
        raise RuntimeError(f"failed: {cmd}\n{err}")
    return (t1 - t0) / 1e9, ru.ru_utime + ru.ru_stime, ru.ru_maxrss * 1024


def run_api(cmd):
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    err = p.stderr.read().decode().strip()
    p.stderr.close()
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
        raise RuntimeError(f"failed: {cmd}\n{err}")
    parts = err.splitlines()[-1].split()
    wall_s = int(parts[1]) / 1e9
    cpu_s = int(parts[2]) / 1e9 if len(parts) >= 3 else (ru.ru_utime + ru.ru_stime)
    return int(parts[0]), wall_s, cpu_s, ru.ru_maxrss * 1024


def ratio_ci(cand, ref):
    logs = [math.log(c / r) for c, r in zip(cand, ref)]
    blocks = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    m = statistics.mean(blocks)
    sd = statistics.stdev(blocks) if len(blocks) > 1 else 0.0
    h = t_crit(len(blocks) - 1) * sd / math.sqrt(len(blocks)) if len(blocks) > 1 else 0.0
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def geo(vals):
    return math.exp(statistics.mean(math.log(v) for v in vals))


def main():
    wls = [
        ("wd_like_64m", 64 << 20),
        ("silesia_like_64m", 64 << 20),
        ("short_match_32m", 32 << 20),
        ("stored_mixed_16m", 16 << 20),
    ]
    pairs = 4
    cli_rows = []
    print("=== CLI End-to-End A/B (launch to exit, /dev/null): upigz 0.1.0 vs C1+C2+C3 ===")
    for wl, raw_b in wls:
        gz = str(WL_DIR / f"{wl}.gz")
        for t in [1, 4]:
            c_ref = [str(ROOT / "target/upigz_0_1_0"), "-p", str(t), gz]
            c_cand = [str(ROOT / "target/upigz_c1_c2_c3"), "-p", str(t), gz]
            run_cli(c_ref)
            run_cli(c_cand)
            r_s, c_s = [], []
            for _ in range(pairs):
                r_s.append(run_cli(c_ref))
                c_s.append(run_cli(c_cand))
                c_s.append(run_cli(c_cand))
                r_s.append(run_cli(c_ref))
            rw, lo, hi = ratio_ci([x[0] for x in c_s], [x[0] for x in r_s])
            rc, _, _ = ratio_ci([x[1] for x in c_s], [x[1] for x in r_s])
            ref_gbs = (raw_b / 1e9) / geo([x[0] for x in r_s])
            cand_gbs = (raw_b / 1e9) / geo([x[0] for x in c_s])
            ref_rss = statistics.median([x[2] for x in r_s]) / (1024 * 1024)
            cand_rss = statistics.median([x[2] for x in c_s]) / (1024 * 1024)
            verdict = "FASTER" if hi < 1.0 else ("SLOWER" if lo > 1.0 else "INCONCLUSIVE")
            print(
                f"  {wl:18s} cli t={t} | 0.1.0={ref_gbs:5.2f}G cand={cand_gbs:5.2f}G | wall={rw:.3f}x [{lo:.3f},{hi:.3f}] cpu={rc:.3f}x | rss={ref_rss:4.1f}->{cand_rss:4.1f}M | {verdict}"
            )
            cli_rows.append(
                {
                    "workload": wl,
                    "threads": t,
                    "ref_gb_s": ref_gbs,
                    "cand_gb_s": cand_gbs,
                    "wall_ratio": rw,
                    "wall_lo": lo,
                    "wall_hi": hi,
                    "cpu_ratio": rc,
                    "ref_rss_mib": ref_rss,
                    "cand_rss_mib": cand_rss,
                    "verdict": verdict,
                }
            )

    rival_rows = []
    print("\n=== Single-Worker Head-to-Head: C1+C2+C3 vs libdeflate (fresh) and zlib (stream) ===")
    for wl, raw_b in wls:
        gz = str(WL_DIR / f"{wl}.gz")
        # Fresh vs libdeflate
        c_cand_f = [str(ROOT / "target/bin_c1_c2_c3"), "run-010", gz, "1", "fresh"]
        c_ld_f = [str(ROOT / "research/resource_model/target/libdeflate_ref"), "libdeflate", "fresh", gz]
        run_api(c_cand_f)
        run_api(c_ld_f)
        a_f, b_f = [], []
        for _ in range(pairs):
            a_f.append(run_api(c_cand_f))
            b_f.append(run_api(c_ld_f))
            b_f.append(run_api(c_ld_f))
            a_f.append(run_api(c_cand_f))
        rw_f, lo_f, hi_f = ratio_ci([x[1] for x in a_f], [x[1] for x in b_f])
        cg_f = (raw_b / 1e9) / geo([x[1] for x in a_f])
        lg_f = (raw_b / 1e9) / geo([x[1] for x in b_f])

        # Stream vs zlib
        c_cand_s = [str(ROOT / "target/bin_c1_c2_c3"), "run-010", gz, "1", "stream"]
        c_zl_s = [str(ROOT / "research/resource_model/target/libdeflate_ref"), "zlib", "stream", gz]
        run_api(c_cand_s)
        run_api(c_zl_s)
        a_s, b_s = [], []
        for _ in range(pairs):
            a_s.append(run_api(c_cand_s))
            b_s.append(run_api(c_zl_s))
            b_s.append(run_api(c_zl_s))
            a_s.append(run_api(c_cand_s))
        rw_s, lo_s, hi_s = ratio_ci([x[1] for x in a_s], [x[1] for x in b_s])
        cg_s = (raw_b / 1e9) / geo([x[1] for x in a_s])
        zg_s = (raw_b / 1e9) / geo([x[1] for x in b_s])

        print(
            f"  {wl:18s} | fresh: cand={cg_f:5.2f}G vs libdef={lg_f:5.2f}G (cand/ld={rw_f:.3f}x [{lo_f:.3f},{hi_f:.3f}]) | stream: cand={cg_s:5.2f}G vs zlib={zg_s:5.2f}G (cand/zl={rw_s:.3f}x [{lo_s:.3f},{hi_s:.3f}])"
        )
        rival_rows.append(
            {
                "workload": wl,
                "fresh_cand_gb_s": cg_f,
                "fresh_libdeflate_gb_s": lg_f,
                "fresh_cand_over_libdeflate": [rw_f, lo_f, hi_f],
                "stream_cand_gb_s": cg_s,
                "stream_zlib_gb_s": zg_s,
                "stream_cand_over_zlib": [rw_s, lo_s, hi_s],
            }
        )

    out = EV / "ab_cli_and_rivals.json"
    out.write_text(json.dumps({"cli_ab": cli_rows, "rivals_t1": rival_rows}, indent=2) + "\n")
    print(f"\nSaved CLI & rival comparison to {out}")


if __name__ == "__main__":
    main()
