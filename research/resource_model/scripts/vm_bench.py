#!/usr/bin/env python3
"""Controlled mirrored-pair VM measurements & Cachegrind validation for upigz 0.1.0
and candidate arms, following bench/scaling/protocol.py (mirrored pairs, geometric mean,
Student-t 95% CI, A/A control check).

Usage:
  python3 vm_bench.py baseline [--pairs 6]
  python3 vm_bench.py ab --cand-bin PATH [--pairs 6] [--out PATH]
  python3 vm_bench.py cachegrind [--out PATH]
"""

import argparse
import json
import math
import os
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
MODEL_BIN = ROOT / "research/resource_model/target/release/upigz-resource-model"
LIBDEF_BIN = ROOT / "research/resource_model/target/libdeflate_ref"
WORKLOAD_DIR = ROOT / "target/workloads"
EVIDENCE_DIR = ROOT / "research/resource_model/evidence"

# Two-sided 95% Student-t critical values by df (1..30)
T95 = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
    2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
]


def t_crit(df):
    if df <= 0:
        return 12.706
    return T95[min(df, len(T95)) - 1]


def run_timed(cmd):
    """Run command, return (decoded_bytes, wall_s, cpu_s, peak_rss_bytes)."""
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    err = p.stderr.read().decode().strip()
    p.stderr.close()
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
        raise RuntimeError(f"cmd failed ({status}): {cmd}\n{err}")
    parts = err.splitlines()[-1].split()
    n_bytes = int(parts[0])
    inner_ns = int(parts[1])
    # inner_ns measures the exact decode call; cpu_s from wait4 covers whole process (close for large files)
    wall_s = inner_ns / 1e9
    proc_wall_s = (t1 - t0) / 1e9
    cpu_s = ru.ru_utime + ru.ru_stime
    rss_bytes = ru.ru_maxrss * 1024
    # If driver printed 3rd field (exact inner cpu_ns), prefer it
    if len(parts) >= 3:
        cpu_s = int(parts[2]) / 1e9
    return n_bytes, wall_s, cpu_s, rss_bytes, proc_wall_s


def geo_ci(values):
    logs = [math.log(v) for v in values]
    m = statistics.mean(logs)
    if len(logs) < 2:
        return math.exp(m), math.exp(m), math.exp(m)
    sd = statistics.stdev(logs)
    h = t_crit(len(logs) - 1) * sd / math.sqrt(len(logs))
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def paired_ratio_ci(cand_vals, ref_vals):
    """Paired geometric mean ratio (cand / ref) with 95% Student-t CI on mirrored-pair means."""
    # Group consecutive (forward, reverse) rounds into mirrored pairs
    logs = [math.log(c / r) for c, r in zip(cand_vals, ref_vals)]
    if len(logs) >= 4 and len(logs) % 2 == 0:
        blocks = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    else:
        blocks = logs
    m = statistics.mean(blocks)
    sd = statistics.stdev(blocks) if len(blocks) > 1 else 0.0
    h = t_crit(len(blocks) - 1) * sd / math.sqrt(len(blocks)) if len(blocks) > 1 else 0.0
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def run_mirrored_suite(arms, pairs):
    """arms: list of (label, cmd). Runs 1 warmup + `pairs` mirrored rounds (2*pairs samples)."""
    for _, cmd in arms:
        run_timed(cmd)
    samples = {lbl: [] for lbl, _ in arms}
    for _ in range(pairs):
        for lbl, cmd in arms:
            samples[lbl].append(run_timed(cmd))
        for lbl, cmd in reversed(arms):
            samples[lbl].append(run_timed(cmd))
    return samples


def cmd_baseline(args):
    workloads = [
        "wd_like_64m",
        "silesia_like_64m",
        "long_match_32m",
        "short_match_32m",
        "marker_persist_32m",
        "marker_extinct_32m",
        "balanced_32m",
        "imbalanced_32m",
        "single_chunk_4m",
        "multi_chunk_16m",
        "stored_mixed_16m",
        "dynamic_only_16m",
    ]
    out_rows = []
    for wl in workloads:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        assert gz.exists(), f"missing {gz}; run analyze first"
        arms = [
            ("upigz_010_s_t1", [str(MODEL_BIN), "run-010", str(gz), "1", "stream"]),
            ("upigz_010_s_t4", [str(MODEL_BIN), "run-010", str(gz), "4", "stream"]),
            ("upigz_010_s_t4_dup", [str(MODEL_BIN), "run-010", str(gz), "4", "stream"]),
            ("upigz_010_f_t1", [str(MODEL_BIN), "run-010", str(gz), "1", "fresh"]),
            ("upigz_010_f_t4", [str(MODEL_BIN), "run-010", str(gz), "4", "fresh"]),
            ("libdeflate_f_t1", [str(LIBDEF_BIN), "libdeflate", "fresh", str(gz)]),
            ("zlib_s_t1", [str(LIBDEF_BIN), "zlib", "stream", str(gz)]),
        ]
        samples = run_mirrored_suite(arms, args.pairs)
        aa_m, aa_lo, aa_hi = paired_ratio_ci(
            [x[1] for x in samples["upigz_010_s_t4_dup"]],
            [x[1] for x in samples["upigz_010_s_t4"]],
        )
        aa_pass = 0.95 <= aa_lo and aa_hi <= 1.05
        print(f"\n=== {wl} (A/A t=4 stream: {aa_m:.3f} [{aa_lo:.3f}, {aa_hi:.3f}] {'PASS' if aa_pass else 'WIDE'}) ===")
        for lbl, _ in arms:
            if lbl.endswith("_dup"):
                continue
            rows = samples[lbl]
            n_bytes = rows[0][0]
            w_m, w_lo, w_hi = geo_ci([x[1] for x in rows])
            c_m, _, _ = geo_ci([x[2] for x in rows])
            rss_mib = statistics.median([x[3] for x in rows]) / (1024 * 1024)
            gbs = (n_bytes / 1e9) / w_m
            cpus = c_m / w_m
            print(
                f"  {lbl:18s}: {gbs:5.2f} GB/s  wall={w_m*1000:7.2f} ms [{w_lo*1000:6.2f}, {w_hi*1000:6.2f}]  cpu={c_m*1000:7.2f} ms  cpus={cpus:4.2f}  rss={rss_mib:5.1f} MiB"
            )
            out_rows.append(
                {
                    "workload": wl,
                    "arm": lbl,
                    "decoded_bytes": n_bytes,
                    "wall_s": w_m,
                    "wall_lo_s": w_lo,
                    "wall_hi_s": w_hi,
                    "cpu_s": c_m,
                    "cpus": cpus,
                    "gb_s": gbs,
                    "rss_mib": rss_mib,
                    "aa_t4_stream": [aa_m, aa_lo, aa_hi],
                    "aa_pass": aa_pass,
                }
            )
    out_path = Path(args.out) if args.out else EVIDENCE_DIR / "vm_baseline_0_1_0.json"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(out_rows, indent=2) + "\n")
    print(f"\nSaved baseline VM timings to {out_path}")


def parse_cg_summary(text):
    for line in text.splitlines():
        if line.startswith("summary:"):
            nums = [int(x) for x in line.split()[1:]]
            return nums
    return None


def cmd_cachegrind(args):
    # Cachegrind on compact representative workloads (4-16 MiB) for exact Ir/Dr/Dw/D1m/DLm/Bc/Bcm
    wls = ["single_chunk_4m", "multi_chunk_16m", "stored_mixed_16m", "dynamic_only_16m"]
    results = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for threads in [1, 4]:
            for contract in ["stream", "fresh"]:
                if threads == 4 and wl == "single_chunk_4m":
                    continue
                cg_out = Path(f"/tmp/cg_{wl}_t{threads}_{contract}.out")
                cmd = [
                    "valgrind",
                    "--tool=cachegrind",
                    "--cache-sim=yes",
                    "--branch-sim=yes",
                    f"--cachegrind-out-file={cg_out}",
                    str(args.bin),
                    args.subcmd,
                    str(gz),
                    str(threads),
                    contract,
                ]
                r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
                if r.returncode != 0:
                    raise RuntimeError(f"cachegrind failed: {r.stderr}")
                txt = cg_out.read_text()
                events = []
                for line in txt.splitlines():
                    if line.startswith("events:"):
                        events = line.split()[1:]
                        break
                nums = parse_cg_summary(txt)
                row = dict(zip(events, nums))
                row.update({"workload": wl, "threads": threads, "contract": contract, "bin": str(args.bin)})
                results.append(row)
                print(
                    f"{wl:18s} t={threads} {contract:6s} | Ir={row['Ir']/1e6:7.2f}M Dr={row['Dr']/1e6:6.2f}M Dw={row['Dw']/1e6:6.2f}M D1m={(row['D1mr']+row['D1mw'])/1e6:5.2f}M DLm={(row['DLmr']+row['DLmw'])/1e6:5.2f}M Bcm={row['Bcm']/1e6:5.2f}M"
                )
    out_path = Path(args.out) if args.out else EVIDENCE_DIR / "cachegrind_0_1_0.json"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(results, indent=2) + "\n")
    print(f"\nSaved Cachegrind counts to {out_path}")


def cmd_ab(args):
    workloads = args.workloads.split(",")
    threads_list = [int(t) for t in args.threads.split(",")]
    contracts = args.contracts.split(",")
    results = []
    for wl in workloads:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for contract in contracts:
            for t in threads_list:
                arms = [
                    ("ref", [args.ref_bin, "run-010", str(gz), str(t), contract]),
                    ("cand", [args.cand_bin, "run-010", str(gz), str(t), contract]),
                ]
                samples = run_mirrored_suite(arms, args.pairs)
                ref_w = [x[1] for x in samples["ref"]]
                cand_w = [x[1] for x in samples["cand"]]
                ref_c = [x[2] for x in samples["ref"]]
                cand_c = [x[2] for x in samples["cand"]]
                n_bytes = samples["ref"][0][0]
                assert n_bytes == samples["cand"][0][0], "decoded byte count mismatch!"
                rw_m, rw_lo, rw_hi = paired_ratio_ci(cand_w, ref_w)
                rc_m, rc_lo, rc_hi = paired_ratio_ci(cand_c, ref_c)
                ref_gbs = (n_bytes / 1e9) / geo_ci(ref_w)[0]
                cand_gbs = (n_bytes / 1e9) / geo_ci(cand_w)[0]
                ref_rss = statistics.median([x[3] for x in samples["ref"]]) / (1024 * 1024)
                cand_rss = statistics.median([x[3] for x in samples["cand"]]) / (1024 * 1024)
                verdict = "FASTER" if rw_hi < 1.0 else ("SLOWER" if rw_lo > 1.0 else "INCONCLUSIVE")
                print(
                    f"{wl:20s} {contract:6s} t={t} | ref={ref_gbs:5.2f}G cand={cand_gbs:5.2f}G | wall={rw_m:.3f}x [{rw_lo:.3f},{rw_hi:.3f}] cpu={rc_m:.3f}x | rss={ref_rss:4.1f}->{cand_rss:4.1f}M | {verdict}"
                )
                results.append(
                    {
                        "workload": wl,
                        "contract": contract,
                        "threads": t,
                        "decoded_bytes": n_bytes,
                        "ref_gb_s": ref_gbs,
                        "cand_gb_s": cand_gbs,
                        "wall_ratio": rw_m,
                        "wall_lo": rw_lo,
                        "wall_hi": rw_hi,
                        "cpu_ratio": rc_m,
                        "cpu_lo": rc_lo,
                        "cpu_hi": rc_hi,
                        "ref_rss_mib": ref_rss,
                        "cand_rss_mib": cand_rss,
                        "verdict": verdict,
                    }
                )
    if args.out:
        out_p = Path(args.out)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(results, indent=2) + "\n")
        print(f"Saved A/B receipt to {out_p}")


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    p1 = sub.add_parser("baseline")
    p1.add_argument("--pairs", type=int, default=4)
    p1.add_argument("--out", default=None)

    p2 = sub.add_parser("cachegrind")
    p2.add_argument("--bin", default=str(MODEL_BIN))
    p2.add_argument("--subcmd", default="run-010")
    p2.add_argument("--out", default=None)

    p3 = sub.add_parser("ab")
    p3.add_argument("--ref-bin", required=True)
    p3.add_argument("--cand-bin", required=True)
    p3.add_argument("--workloads", default="wd_like_64m,silesia_like_64m,short_match_32m,balanced_32m")
    p3.add_argument("--threads", default="1,4")
    p3.add_argument("--contracts", default="stream,fresh")
    p3.add_argument("--pairs", type=int, default=5)
    p3.add_argument("--out", default=None)

    args = ap.parse_args()
    if args.cmd == "baseline":
        cmd_baseline(args)
    elif args.cmd == "cachegrind":
        cmd_cachegrind(args)
    elif args.cmd == "ab":
        cmd_ab(args)


if __name__ == "__main__":
    main()
