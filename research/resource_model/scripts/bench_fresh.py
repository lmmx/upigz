#!/usr/bin/env python3
"""Controlled cold-subprocess mirrored-pair VM harness, rusage/minflt/VmHWM collector,
strace allocator census, and deterministic Valgrind Cachegrind runner for fresh-output
evaluation against exact released v0.1.2.

Usage:
  python3 bench_fresh.py baseline --ref-bin target/bin_0_1_2 [--pairs 4] [--out PATH]
  python3 bench_fresh.py ab --ref-bin target/bin_0_1_2 --cand-bin PATH [--pairs 5] [--out PATH]
  python3 bench_fresh.py cachegrind --bin PATH --label TAG [--out PATH]
  python3 bench_fresh.py strace --bin PATH --label TAG [--out PATH]
  python3 bench_fresh.py cli --ref-cli target/upigz_0_1_2 --cand-cli PATH [--pairs 4] [--out PATH]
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
WORKLOAD_DIR = ROOT / "target/workloads"
EVIDENCE_DIR = ROOT / "research/resource_model/evidence"

CORE_TRAIN = [
    "wd_like_64m",
    "silesia_like_64m",
    "long_match_32m",
    "short_match_32m",
    "single_chunk_4m",
    "stored_mixed_16m",
]
CORE_HELDOUT = [
    "marker_persist_32m",
    "marker_extinct_32m",
    "balanced_32m",
    "imbalanced_32m",
    "multi_chunk_16m",
    "dynamic_only_16m",
]
FRESH_STRESS = [
    "wd_like_128m",
    "mm_lead2b_wd32m",
    "mm_8x_wd32m",
    "stored_32m",
]
ALL_WORKLOADS = CORE_TRAIN + CORE_HELDOUT + FRESH_STRESS

T95 = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
    2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
]


def t_crit(df):
    if df <= 0:
        return 12.706
    return T95[min(df, len(T95)) - 1]


def split_of(wl):
    if wl in CORE_TRAIN:
        return "train"
    if wl in CORE_HELDOUT:
        return "heldout"
    return "heldout_stress"


def run_timed(cmd, env=None):
    """Run one cold subprocess `run-fresh`.
    Returns dict with decoded_bytes, call_s, drop_inc_s, cpu_s, user_s, sys_s, rss_mib, minflt, crc.
    """
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=env)
    _, status, ru = os.wait4(p.pid, 0)
    err = p.stderr.read().decode().strip()
    p.stderr.close()
    if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
        raise RuntimeError(f"cmd failed ({status}): {cmd}\n{err}")
    parts = err.splitlines()[-1].split()
    n_bytes = int(parts[0])
    call_ns = int(parts[1])
    drop_inc_ns = int(parts[2])
    crc = parts[3]
    return {
        "decoded_bytes": n_bytes,
        "call_s": call_ns / 1e9,
        "drop_inc_s": drop_inc_ns / 1e9,
        "cpu_s": ru.ru_utime + ru.ru_stime,
        "user_s": ru.ru_utime,
        "sys_s": ru.ru_stime,
        "rss_mib": ru.ru_maxrss / 1024.0,
        "minflt": ru.ru_minflt,
        "crc": crc,
    }


def geo_ci(values):
    logs = [math.log(max(v, 1e-12)) for v in values]
    m = statistics.mean(logs)
    if len(logs) < 2:
        return math.exp(m), math.exp(m), math.exp(m)
    sd = statistics.stdev(logs)
    h = t_crit(len(logs) - 1) * sd / math.sqrt(len(logs))
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def paired_ratio_ci(cand_vals, ref_vals):
    logs = [math.log(max(c, 1e-12) / max(r, 1e-12)) for c, r in zip(cand_vals, ref_vals)]
    if len(logs) >= 4 and len(logs) % 2 == 0:
        blocks = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    else:
        blocks = logs
    m = statistics.mean(blocks)
    sd = statistics.stdev(blocks) if len(blocks) > 1 else 0.0
    h = t_crit(len(blocks) - 1) * sd / math.sqrt(len(blocks)) if len(blocks) > 1 else 0.0
    return math.exp(m), math.exp(m - h), math.exp(m + h)


def run_mirrored(arms, pairs):
    for _, cmd in arms:
        run_timed(cmd)
    samples = {lbl: [] for lbl, _ in arms}
    for _ in range(pairs):
        for lbl, cmd in arms:
            samples[lbl].append(run_timed(cmd))
        for lbl, cmd in reversed(arms):
            samples[lbl].append(run_timed(cmd))
    return samples


def verify_crc_parity(ref_bin, cand_bin, workloads, threads_list):
    """Preflight byte-exact length & CRC-32 check across all (workload, threads) cells."""
    env = os.environ.copy()
    env["UPIGZ_CHECK_CRC"] = "1"
    checked = 0
    for wl in workloads:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        ref = run_timed([str(ref_bin), "run-fresh", str(gz), "1", "fresh", "0"], env=env)
        for t in threads_list:
            cand = run_timed([str(cand_bin), "run-fresh", str(gz), str(t), "fresh", "0"], env=env)
            if cand["decoded_bytes"] != ref["decoded_bytes"] or cand["crc"] != ref["crc"]:
                raise RuntimeError(
                    f"PARITY FAIL on {wl} t={t}: ref=({ref['decoded_bytes']}, {ref['crc']}) "
                    f"cand=({cand['decoded_bytes']}, {cand['crc']})"
                )
            checked += 1
    print(f"Preflight CRC-32 parity PASS: {checked}/{checked} cells exact.")


def cmd_baseline(args):
    wls = args.workloads.split(",") if args.workloads else ALL_WORKLOADS
    out_rows = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        assert gz.exists(), f"missing {gz}; run analyze-fresh first"
        arms = [
            ("v012_s_t1", [args.ref_bin, "run-fresh", str(gz), "1", "stream", "0"]),
            ("v012_s_t2", [args.ref_bin, "run-fresh", str(gz), "2", "stream", "0"]),
            ("v012_s_t4", [args.ref_bin, "run-fresh", str(gz), "4", "stream", "0"]),
            ("v012_f_t1", [args.ref_bin, "run-fresh", str(gz), "1", "fresh", "0"]),
            ("v012_f_t2", [args.ref_bin, "run-fresh", str(gz), "2", "fresh", "0"]),
            ("v012_f_t4", [args.ref_bin, "run-fresh", str(gz), "4", "fresh", "0"]),
            ("v012_f_t4_aa", [args.ref_bin, "run-fresh", str(gz), "4", "fresh", "0"]),
        ]
        samples = run_mirrored(arms, args.pairs)
        aa_m, aa_lo, aa_hi = paired_ratio_ci(
            [x["call_s"] for x in samples["v012_f_t4_aa"]],
            [x["call_s"] for x in samples["v012_f_t4"]],
        )
        aa_pass = 0.95 <= aa_lo and aa_hi <= 1.05
        print(
            f"\n=== {wl} [{split_of(wl)}] (A/A fresh t=4: {aa_m:.3f} [{aa_lo:.3f}, {aa_hi:.3f}] "
            f"{'PASS' if aa_pass else 'WIDE'}) ==="
        )
        for lbl, _ in arms:
            if lbl.endswith("_aa"):
                continue
            rows = samples[lbl]
            n_bytes = rows[0]["decoded_bytes"]
            c_m, c_lo, c_hi = geo_ci([x["call_s"] for x in rows])
            d_m, d_lo, d_hi = geo_ci([x["drop_inc_s"] for x in rows])
            cpu_m, _, _ = geo_ci([x["cpu_s"] for x in rows])
            rss_mib = statistics.median([x["rss_mib"] for x in rows])
            minflt = int(statistics.median([x["minflt"] for x in rows]))
            gbs = (n_bytes / 1e9) / c_m
            cpus = cpu_m / max(d_m, 1e-9)
            print(
                f"  {lbl:12s}: {gbs:5.2f} GB/s | call={c_m*1000:7.2f}ms [{c_lo*1000:6.2f},{c_hi*1000:6.2f}] "
                f"drop={d_m*1000:7.2f}ms | cpu={cpu_m*1000:7.2f}ms ({cpus:4.2f}c) | flt={minflt:6d} rss={rss_mib:5.1f}M"
            )
            out_rows.append(
                {
                    "workload": wl,
                    "split": split_of(wl),
                    "arm": lbl,
                    "decoded_bytes": n_bytes,
                    "call_ms": c_m * 1000.0,
                    "call_lo_ms": c_lo * 1000.0,
                    "call_hi_ms": c_hi * 1000.0,
                    "drop_inc_ms": d_m * 1000.0,
                    "drop_inc_lo_ms": d_lo * 1000.0,
                    "drop_inc_hi_ms": d_hi * 1000.0,
                    "cpu_ms": cpu_m * 1000.0,
                    "cpus": cpus,
                    "gb_s": gbs,
                    "rss_mib": rss_mib,
                    "minflt": minflt,
                    "aa_f_t4": [aa_m, aa_lo, aa_hi],
                    "aa_pass": aa_pass,
                }
            )
    out_p = Path(args.out) if args.out else EVIDENCE_DIR / "vm_baseline_fresh_0_1_2.json"
    out_p.parent.mkdir(parents=True, exist_ok=True)
    out_p.write_text(json.dumps(out_rows, indent=2) + "\n")
    print(f"\nSaved v0.1.2 baseline fresh receipts to {out_p}")


def cmd_ab(args):
    wls = args.workloads.split(",") if args.workloads else ALL_WORKLOADS
    threads_list = [int(t) for t in args.threads.split(",")]
    contracts = args.contracts.split(",")
    verify_crc_parity(args.ref_bin, args.cand_bin, wls, threads_list)

    results = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for contract in contracts:
            for t in threads_list:
                arms = [
                    ("ref", [args.ref_bin, "run-fresh", str(gz), str(t), contract, "0"]),
                    ("cand", [args.cand_bin, "run-fresh", str(gz), str(t), contract, "0"]),
                ]
                samples = run_mirrored(arms, args.pairs)
                ref_s = samples["ref"]
                cand_s = samples["cand"]
                n_bytes = ref_s[0]["decoded_bytes"]
                assert n_bytes == cand_s[0]["decoded_bytes"]

                rc_m, rc_lo, rc_hi = paired_ratio_ci(
                    [x["call_s"] for x in cand_s], [x["call_s"] for x in ref_s]
                )
                rd_m, rd_lo, rd_hi = paired_ratio_ci(
                    [x["drop_inc_s"] for x in cand_s], [x["drop_inc_s"] for x in ref_s]
                )
                ru_m, ru_lo, ru_hi = paired_ratio_ci(
                    [x["cpu_s"] for x in cand_s], [x["cpu_s"] for x in ref_s]
                )
                ref_call_ms = geo_ci([x["call_s"] for x in ref_s])[0] * 1000.0
                cand_call_ms = geo_ci([x["call_s"] for x in cand_s])[0] * 1000.0
                ref_drop_ms = geo_ci([x["drop_inc_s"] for x in ref_s])[0] * 1000.0
                cand_drop_ms = geo_ci([x["drop_inc_s"] for x in cand_s])[0] * 1000.0
                ref_gbs = (n_bytes / 1e9) / (ref_call_ms / 1e3)
                cand_gbs = (n_bytes / 1e9) / (cand_call_ms / 1e3)
                ref_rss = statistics.median([x["rss_mib"] for x in ref_s])
                cand_rss = statistics.median([x["rss_mib"] for x in cand_s])
                ref_flt = int(statistics.median([x["minflt"] for x in ref_s]))
                cand_flt = int(statistics.median([x["minflt"] for x in cand_s]))
                verdict = "FASTER" if rc_hi < 1.0 else ("SLOWER" if rc_lo > 1.0 else "INCONCLUSIVE")
                print(
                    f"{wl:18s} {contract:6s} t={t} | {ref_gbs:5.2f}->{cand_gbs:5.2f}G | "
                    f"call={rc_m:.3f}x [{rc_lo:.3f},{rc_hi:.3f}] drop={rd_m:.3f}x cpu={ru_m:.3f}x | "
                    f"flt={ref_flt:5d}->{cand_flt:5d} rss={ref_rss:5.1f}->{cand_rss:5.1f}M | {verdict}"
                )
                results.append(
                    {
                        "workload": wl,
                        "split": split_of(wl),
                        "contract": contract,
                        "threads": t,
                        "decoded_bytes": n_bytes,
                        "ref_call_ms": ref_call_ms,
                        "cand_call_ms": cand_call_ms,
                        "ref_drop_ms": ref_drop_ms,
                        "cand_drop_ms": cand_drop_ms,
                        "ref_gb_s": ref_gbs,
                        "cand_gb_s": cand_gbs,
                        "call_ratio": rc_m,
                        "call_lo": rc_lo,
                        "call_hi": rc_hi,
                        "drop_ratio": rd_m,
                        "drop_lo": rd_lo,
                        "drop_hi": rd_hi,
                        "cpu_ratio": ru_m,
                        "ref_rss_mib": ref_rss,
                        "cand_rss_mib": cand_rss,
                        "ref_minflt": ref_flt,
                        "cand_minflt": cand_flt,
                        "verdict": verdict,
                    }
                )
    if args.out:
        out_p = Path(args.out)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(results, indent=2) + "\n")
        print(f"Saved A/B receipt to {out_p}")


def parse_cg_summary(text):
    events = []
    nums = None
    for line in text.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:"):
            nums = [int(x) for x in line.split()[1:]]
    return dict(zip(events, nums)) if events and nums else None


def cmd_cachegrind(args):
    wls = ["single_chunk_4m", "multi_chunk_16m", "stored_mixed_16m", "dynamic_only_16m"]
    results = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for t in [1, 4]:
            for contract in ["fresh", "stream"]:
                if t == 4 and wl == "single_chunk_4m" and contract == "stream":
                    continue
                cg_out = Path(f"/tmp/cg_fresh_{args.label}_{wl}_t{t}_{contract}.out")
                cmd = [
                    "valgrind",
                    "--tool=cachegrind",
                    "--fair-sched=yes",
                    "--cache-sim=yes",
                    "--branch-sim=yes",
                    f"--cachegrind-out-file={cg_out}",
                    args.bin,
                    "run-fresh",
                    str(gz),
                    str(t),
                    contract,
                    "0",
                ]
                r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
                if r.returncode != 0:
                    raise RuntimeError(f"cachegrind failed: {r.stderr}")
                row = parse_cg_summary(cg_out.read_text())
                row.update({"workload": wl, "threads": t, "contract": contract, "label": args.label})
                results.append(row)
                print(
                    f"{args.label:10s} {wl:18s} t={t} {contract:6s} | "
                    f"Ir={row['Ir']/1e6:7.2f}M Dr={row['Dr']/1e6:6.2f}M Dw={row['Dw']/1e6:6.2f}M "
                    f"D1m={(row['D1mr']+row['D1mw'])/1e6:5.2f}M DLm={(row['DLmr']+row['DLmw'])/1e6:5.2f}M "
                    f"Bcm={row['Bcm']/1e6:5.2f}M"
                )
    out_p = Path(args.out) if args.out else EVIDENCE_DIR / f"cachegrind_fresh_{args.label}.json"
    out_p.parent.mkdir(parents=True, exist_ok=True)
    out_p.write_text(json.dumps(results, indent=2) + "\n")
    print(f"Saved Cachegrind counts to {out_p}")


def cmd_strace(args):
    """Count mmap/mremap/munmap/brk syscalls and byte volumes for fresh mode at t=1 and t=4."""
    wls = ["wd_like_64m", "silesia_like_64m", "wd_like_128m", "mm_lead2b_wd32m", "mm_8x_wd32m", "stored_32m"]
    results = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for t in [1, 4]:
            cmd = [
                "strace",
                "-f",
                "-e",
                "trace=mmap,mremap,munmap,clone,clone3",
                args.bin,
                "run-fresh",
                str(gz),
                str(t),
                "fresh",
                "0",
            ]
            r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
            if r.returncode != 0:
                raise RuntimeError(f"strace failed: {r.stderr[-400:]}")
            mmap_anon = 0
            mmap_anon_bytes = 0
            mremap_cnt = 0
            munmap_cnt = 0
            munmap_bytes = 0
            clones = 0
            for line in r.stderr.splitlines():
                if "MAP_ANONYMOUS" in line and "mmap(" in line:
                    m = re.search(r"mmap\([^,]+,\s*(\d+),", line)
                    if m:
                        mmap_anon += 1
                        mmap_anon_bytes += int(m.group(1))
                elif "mremap(" in line:
                    mremap_cnt += 1
                elif "munmap(" in line:
                    m = re.search(r"munmap\([^,]+,\s*(\d+)\)", line)
                    if m:
                        munmap_cnt += 1
                        munmap_bytes += int(m.group(1))
                elif "clone3(" in line or "clone(" in line:
                    clones += 1
            row = {
                "label": args.label,
                "workload": wl,
                "threads": t,
                "mmap_anon_calls": mmap_anon,
                "mmap_anon_mb": round(mmap_anon_bytes / 1e6, 2),
                "mremap_calls": mremap_cnt,
                "munmap_calls": munmap_cnt,
                "munmap_mb": round(munmap_bytes / 1e6, 2),
                "thread_clones": clones,
            }
            results.append(row)
            print(
                f"{args.label:10s} {wl:18s} t={t} | mmap={mmap_anon:3d} ({row['mmap_anon_mb']:6.1f}M) "
                f"mremap={mremap_cnt:2d} munmap={munmap_cnt:3d} ({row['munmap_mb']:6.1f}M) clones={clones}"
            )
    out_p = Path(args.out) if args.out else EVIDENCE_DIR / f"strace_fresh_{args.label}.json"
    out_p.parent.mkdir(parents=True, exist_ok=True)
    out_p.write_text(json.dumps(results, indent=2) + "\n")
    print(f"Saved strace allocator census to {out_p}")


def cmd_cli(args):
    """Verify CLI end-to-end streaming non-regression (upigz -c -p T -> /dev/null)."""
    wls = ["wd_like_64m", "silesia_like_64m", "short_match_32m", "stored_mixed_16m"]
    results = []
    for wl in wls:
        gz = WORKLOAD_DIR / f"{wl}.gz"
        for t in [1, 4]:
            def measure_cli(bin_path):
                t0 = time.perf_counter_ns()
                p = subprocess.Popen(
                    [bin_path, "-c", "-p", str(t), str(gz)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                )
                _, status, ru = os.wait4(p.pid, 0)
                dt = (time.perf_counter_ns() - t0) / 1e9
                p.stderr.close()
                if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
                    raise RuntimeError(f"cli failed: {bin_path}")
                return {"call_s": dt, "cpu_s": ru.ru_utime + ru.ru_stime, "rss_mib": ru.ru_maxrss / 1024.0}

            for b in [args.ref_cli, args.cand_cli]:
                measure_cli(b)
            ref_s, cand_s = [], []
            for _ in range(args.pairs):
                ref_s.append(measure_cli(args.ref_cli))
                cand_s.append(measure_cli(args.cand_cli))
                cand_s.append(measure_cli(args.cand_cli))
                ref_s.append(measure_cli(args.ref_cli))
            rw_m, rw_lo, rw_hi = paired_ratio_ci(
                [x["call_s"] for x in cand_s], [x["call_s"] for x in ref_s]
            )
            ref_ms = geo_ci([x["call_s"] for x in ref_s])[0] * 1000.0
            cand_ms = geo_ci([x["call_s"] for x in cand_s])[0] * 1000.0
            verdict = "FASTER" if rw_hi < 1.0 else ("SLOWER" if rw_lo > 1.0 else "INCONCLUSIVE")
            print(
                f"CLI {wl:18s} t={t} | ref={ref_ms:6.1f}ms cand={cand_ms:6.1f}ms | "
                f"ratio={rw_m:.3f}x [{rw_lo:.3f},{rw_hi:.3f}] | {verdict}"
            )
            results.append(
                {
                    "workload": wl,
                    "threads": t,
                    "ref_ms": ref_ms,
                    "cand_ms": cand_ms,
                    "wall_ratio": rw_m,
                    "wall_lo": rw_lo,
                    "wall_hi": rw_hi,
                    "verdict": verdict,
                }
            )
    if args.out:
        out_p = Path(args.out)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(results, indent=2) + "\n")
        print(f"Saved CLI non-regression receipt to {out_p}")


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)

    p1 = sub.add_parser("baseline")
    p1.add_argument("--ref-bin", required=True)
    p1.add_argument("--workloads", default=None)
    p1.add_argument("--pairs", type=int, default=4)
    p1.add_argument("--out", default=None)

    p2 = sub.add_parser("ab")
    p2.add_argument("--ref-bin", required=True)
    p2.add_argument("--cand-bin", required=True)
    p2.add_argument("--workloads", default=None)
    p2.add_argument("--threads", default="1,2,4")
    p2.add_argument("--contracts", default="fresh,stream")
    p2.add_argument("--pairs", type=int, default=5)
    p2.add_argument("--out", default=None)

    p3 = sub.add_parser("cachegrind")
    p3.add_argument("--bin", required=True)
    p3.add_argument("--label", required=True)
    p3.add_argument("--out", default=None)

    p4 = sub.add_parser("strace")
    p4.add_argument("--bin", required=True)
    p4.add_argument("--label", required=True)
    p4.add_argument("--out", default=None)

    p5 = sub.add_parser("cli")
    p5.add_argument("--ref-cli", required=True)
    p5.add_argument("--cand-cli", required=True)
    p5.add_argument("--pairs", type=int, default=4)
    p5.add_argument("--out", default=None)

    args = ap.parse_args()
    {"baseline": cmd_baseline, "ab": cmd_ab, "cachegrind": cmd_cachegrind, "strace": cmd_strace, "cli": cmd_cli}[
        args.cmd
    ](args)


if __name__ == "__main__":
    main()
