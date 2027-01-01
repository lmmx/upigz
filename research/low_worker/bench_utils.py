#!/usr/bin/env python3
"""Mirrored ABBA paired benchmark & rival comparison utilities for research/low_worker."""

import json
import math
import os
import random
import statistics
import subprocess
import sys
import tempfile

# Two-sided 95% Student t critical values for df = 1..30 (and large-df fallback).
T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
    6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
    11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145, 15: 2.131,
    16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093, 20: 2.086,
    21: 2.080, 22: 2.074, 23: 2.069, 24: 2.064, 25: 2.060,
    26: 2.056, 27: 2.052, 28: 2.048, 29: 2.045, 30: 2.042,
}

EXPECTED_SHA256 = {
    "wd-256": "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
    "silesia": "0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d",
}
EXPECTED_BYTES = {
    "wd-256": 268385295,
    "silesia": 211957760,
}


def t_crit_95(df: int) -> float:
    if df <= 0:
        return float("inf")
    if df in T95:
        return T95[df]
    return 1.96 + 2.4 / df


def paired_log_ratio_ci(cand_vals, base_vals):
    assert len(cand_vals) == len(base_vals) and len(cand_vals) >= 2
    logs = [math.log(c / b) for c, b in zip(cand_vals, base_vals)]
    n = len(logs)
    mean = statistics.mean(logs)
    sd = statistics.stdev(logs)
    half = t_crit_95(n - 1) * sd / math.sqrt(n)
    return {
        "ratio": round(math.exp(mean), 4),
        "ci95": [round(math.exp(mean - half), 4), round(math.exp(mean + half), 4)],
        "gain_pct": round((1.0 / math.exp(mean) - 1.0) * 100.0, 2),
    }


def run_launch(launch_bin, out_path, err_path, cmd, cpus=None):
    full = []
    if cpus:
        full.extend(["taskset", "-c", cpus])
    full.extend([launch_bin, out_path, err_path])
    full.extend(cmd)
    p = subprocess.run(full, capture_output=True, text=True, check=True)
    parts = p.stdout.strip().split()
    exit_code, wall_ns, cpu_us, rss_kib = int(parts[0]), int(parts[1]), int(parts[2]), int(parts[3])
    if exit_code != 0:
        err_txt = open(err_path).read() if os.path.exists(err_path) else ""
        raise RuntimeError(f"Command failed (exit={exit_code}): {cmd}\n{err_txt[:500]}")
    err_txt = open(err_path).read().strip() if os.path.exists(err_path) else ""
    return {
        "proc_wall_ms": wall_ns / 1e6,
        "proc_cpu_ms": cpu_us / 1e3,
        "rss_kib": rss_kib,
        "stderr": err_txt,
    }


def make_cmd(exe, corpus_path, contract, threads, check=False, is_rival=False):
    if contract == "cli":
        if is_rival:
            name = os.path.basename(exe)
            if name == "rapidgzip":
                return [exe, "-P", str(threads), "--verify", "-d", "-c", corpus_path]
            if name == "rapidgzip-rust":
                return [exe, "-P", str(threads), "-d", "-c", corpus_path]
            if name == "gzippy":
                return [exe, "-p", str(threads), "-d", "-c", corpus_path]
            if name == "igzip":
                return [exe, "-d", "-c", corpus_path]
            if name == "libdeflate-gzip":
                return [exe, "-d", "-c", corpus_path]
        return [exe, "-p", str(threads), "-c", corpus_path]
    mode = "check" if check else "time"
    return [exe, corpus_path, str(threads), contract, mode]


def parse_timing(res, contract, is_api_rival=False):
    if contract == "cli":
        wall_ms = res["proc_wall_ms"]
        cpu_ms = res["proc_cpu_ms"]
        return wall_ms, cpu_ms, res["rss_kib"]
    parts = res["stderr"].split()
    if len(parts) >= 3:
        # api-* rival prints: bytes elapsed_ns cpu_ns
        wall_ms = int(parts[1]) / 1e6
        cpu_ms = int(parts[2]) / 1e6
    elif len(parts) == 2:
        # upigz driver prints: bytes elapsed_ns (CPU from process rusage)
        wall_ms = int(parts[1]) / 1e6
        cpu_ms = res["proc_cpu_ms"]
    else:
        raise RuntimeError(f"Unexpected stderr timing: {res['stderr']!r}")
    return wall_ms, cpu_ms, res["rss_kib"]


def verify_exact(launch_bin, exe, corpus_name, corpus_path, contract, threads, tmpdir, is_rival=False):
    out_p = os.path.join(tmpdir, "check.out")
    err_p = os.path.join(tmpdir, "check.err")
    cmd = make_cmd(exe, corpus_path, contract, threads, check=True, is_rival=is_rival)
    run_launch(launch_bin, out_p, err_p, cmd)
    sha = subprocess.check_output(["sha256sum", out_p], text=True).split()[0]
    os.remove(out_p)
    exp = EXPECTED_SHA256[corpus_name]
    if sha != exp:
        raise AssertionError(
            f"SHA256 MISMATCH for {exe} {corpus_name}:{contract}:t{threads}: got {sha}, expected {exp}"
        )


def run_single(launch_bin, exe, corpus_name, corpus_path, contract, threads, tmpdir, reps=5, warmup=1, is_rival=False):
    cpus = "0" if threads == 1 else "0-3"
    err_p = os.path.join(tmpdir, "run.err")
    cmd = make_cmd(exe, corpus_path, contract, threads, check=False, is_rival=is_rival)
    for _ in range(warmup):
        run_launch(launch_bin, "/dev/null", err_p, cmd, cpus=cpus)
    walls, cpus_ms, rsss = [], [], []
    for _ in range(reps):
        res = run_launch(launch_bin, "/dev/null", err_p, cmd, cpus=cpus)
        w, c, r = parse_timing(res, contract, is_api_rival=is_rival)
        walls.append(w)
        cpus_ms.append(c)
        rsss.append(r)
    med_w = statistics.median(walls)
    med_c = statistics.median(cpus_ms)
    med_r = statistics.median(rsss)
    n = EXPECTED_BYTES[corpus_name]
    return {
        "med_ms": round(med_w, 2),
        "med_cpu_ms": round(med_c, 2),
        "cpus": round(med_c / med_w, 3) if med_w > 0 else 0.0,
        "gbs": round(n / (med_w * 1e6), 4),
        "rss_kib": int(med_r),
        "walls_ms": [round(x, 3) for x in walls],
        "cpus_ms": [round(x, 3) for x in cpus_ms],
    }


def run_paired_abba(launch_bin, base_exe, cand_exe, corpus_name, corpus_path, contract, threads, tmpdir, pairs=6, seed=42):
    cpus = "0" if threads == 1 else "0-3"
    err_p = os.path.join(tmpdir, "run.err")
    cmd_b = make_cmd(base_exe, corpus_path, contract, threads, check=False)
    cmd_c = make_cmd(cand_exe, corpus_path, contract, threads, check=False)
    # Warmup
    run_launch(launch_bin, "/dev/null", err_p, cmd_b, cpus=cpus)
    run_launch(launch_bin, "/dev/null", err_p, cmd_c, cpus=cpus)
    rng = random.Random(seed)
    base_w, cand_w = [], []
    base_c, cand_c = [], []
    base_r, cand_r = [], []
    for _ in range(pairs):
        order = ["ABBA"] if rng.random() < 0.5 else ["BAAB"]
        # Run 1 mirrored pair (A then B, or B then A, then reversed) -> average both halves for 1 pair?
        # Even cleaner: each ABBA block yields 2 paired samples (or mean of 2 A vs mean of 2 B).
        # Using block-mean eliminates linear drift cleanly.
        bw_blk, cw_blk, bc_blk, cc_blk = [], [], [], []
        for ch in order[0]:
            if ch == "A":
                res = run_launch(launch_bin, "/dev/null", err_p, cmd_b, cpus=cpus)
                w, c, r = parse_timing(res, contract)
                bw_blk.append(w); bc_blk.append(c); base_r.append(r)
            else:
                res = run_launch(launch_bin, "/dev/null", err_p, cmd_c, cpus=cpus)
                w, c, r = parse_timing(res, contract)
                cw_blk.append(w); cc_blk.append(c); cand_r.append(r)
        base_w.append(math.sqrt(bw_blk[0] * bw_blk[1]))
        cand_w.append(math.sqrt(cw_blk[0] * cw_blk[1]))
        base_c.append(math.sqrt(bc_blk[0] * bc_blk[1]))
        cand_c.append(math.sqrt(cc_blk[0] * cc_blk[1]))
    wt = paired_log_ratio_ci(cand_w, base_w)
    ct = paired_log_ratio_ci(cand_c, base_c)
    b_med = statistics.median(base_w)
    c_med = statistics.median(cand_w)
    b_cpu = statistics.median(base_c)
    c_cpu = statistics.median(cand_c)
    b_rss = int(statistics.median(base_r))
    c_rss = int(statistics.median(cand_r))
    n = EXPECTED_BYTES[corpus_name]
    return {
        "base_med_ms": round(b_med, 2),
        "cand_med_ms": round(c_med, 2),
        "base_gbs": round(n / (b_med * 1e6), 4),
        "cand_gbs": round(n / (c_med * 1e6), 4),
        "time_ratio": wt["ratio"],
        "ci95": wt["ci95"],
        "gain_pct": wt["gain_pct"],
        "base_cpu_ms": round(b_cpu, 2),
        "cand_cpu_ms": round(c_cpu, 2),
        "cpu_ratio": ct["ratio"],
        "cpu_ci95": ct["ci95"],
        "base_rss_kib": b_rss,
        "cand_rss_kib": c_rss,
        "rss_ratio": round(c_rss / b_rss, 4) if b_rss > 0 else 1.0,
        "base_walls_ms": [round(x, 3) for x in base_w],
        "cand_walls_ms": [round(x, 3) for x in cand_w],
    }


def main():
    action = sys.argv[1]
    launch = sys.argv[2]
    if action == "baseline_curve":
        # baseline_curve LAUNCH CORPUS_DIR RIVAL_DIR OUT_JSON BASE_D BASE_J BASE_CLI_D BASE_CLI_J
        corpus_dir, rival_dir, out_json = sys.argv[3], sys.argv[4], sys.argv[5]
        base_d, base_j, base_cli_d, base_cli_j = sys.argv[6], sys.argv[7], sys.argv[8], sys.argv[9]
        result = {"upigz": {}, "rivals": {}}
        with tempfile.TemporaryDirectory(prefix="lw-") as tmp:
            # 1. Verify exactness first
            for corpus in ("wd-256", "silesia"):
                cpath = os.path.join(corpus_dir, f"{corpus}.gz")
                for t in (1, 2, 3, 4, 10, 20):
                    for ct, exe in [("stream", base_d), ("fresh", base_d), ("cli", base_cli_d)]:
                        verify_exact(launch, exe, corpus, cpath, ct, t, tmp)
                for t in (1, 2, 3, 4):
                    for ct, exe in [("stream", base_j), ("fresh", base_j), ("cli", base_cli_j)]:
                        verify_exact(launch, exe, corpus, cpath, ct, t, tmp)
            # 2. upigz 8010a06 scaling curve (D and J)
            for layout, exe_api, exe_cli in [("D", base_d, base_cli_d), ("J", base_j, base_cli_j)]:
                for corpus in ("wd-256", "silesia"):
                    cpath = os.path.join(corpus_dir, f"{corpus}.gz")
                    for ct, exe in [("stream", exe_api), ("fresh", exe_api), ("cli", exe_cli)]:
                        threads_list = (1, 2, 3, 4, 10, 20) if layout == "D" else (1, 2, 3, 4)
                        for t in threads_list:
                            k = f"{corpus}:{ct}:t{t}:{layout}"
                            result["upigz"][k] = run_single(
                                launch, exe, corpus, cpath, ct, t, tmp, reps=5, warmup=1
                            )
                            print(f"  {k}: {result['upigz'][k]['med_ms']} ms ({result['upigz'][k]['gbs']} GB/s, {result['upigz'][k]['cpus']}c)", flush=True)
            # 3. Rivals at t=1..4
            rival_specs = [
                ("libdeflate", "api-libdeflate", "fresh", (1,)),
                ("libdeflate", "libdeflate-gzip", "cli", (1,)),
                ("isa-l", "api-isa-l", "stream", (1,)),
                ("isa-l", "api-isa-l", "fresh", (1,)),
                ("isa-l", "igzip", "cli", (1,)),
                ("gzippy", "api-gzippy", "stream", (1, 2, 3, 4)),
                ("gzippy", "api-gzippy", "fresh", (1, 2, 3, 4)),
                ("gzippy", "gzippy", "cli", (1, 2, 3, 4)),
                ("rapidgzip", "api-rapidgzip", "stream", (1, 2, 3, 4)),
                ("rapidgzip", "api-rapidgzip", "fresh", (1, 2, 3, 4)),
                ("rapidgzip", "rapidgzip", "cli", (1, 2, 3, 4)),
                ("rapidgzip-rust", "api-rapidgzip-rust", "stream", (1, 2, 3, 4)),
                ("rapidgzip-rust", "api-rapidgzip-rust", "fresh", (1, 2, 3, 4)),
                ("rapidgzip-rust", "rapidgzip-rust", "cli", (1, 2, 3, 4)),
            ]
            for name, bin_name, ct, ts in rival_specs:
                exe = os.path.join(rival_dir, bin_name)
                if not os.path.exists(exe):
                    continue
                for corpus in ("wd-256", "silesia"):
                    cpath = os.path.join(corpus_dir, f"{corpus}.gz")
                    for t in ts:
                        k = f"{name}:{corpus}:{ct}:t{t}"
                        verify_exact(launch, exe, corpus, cpath, ct, t, tmp, is_rival=True)
                        result["rivals"][k] = run_single(
                            launch, exe, corpus, cpath, ct, t, tmp, reps=5, warmup=1, is_rival=True
                        )
                        print(f"  {k}: {result['rivals'][k]['med_ms']} ms ({result['rivals'][k]['gbs']} GB/s, {result['rivals'][k]['cpus']}c)", flush=True)
        with open(out_json, "w") as f:
            json.dump(result, f, indent=2)
        print(f"Wrote {out_json}")

    elif action == "compare":
        # compare LAUNCH CORPUS_DIR OUT_JSON BASE_API CAND_API BASE_CLI CAND_CLI PAIRS SEED CELL...
        corpus_dir, out_json = sys.argv[3], sys.argv[4]
        base_api, cand_api, base_cli, cand_cli = sys.argv[5], sys.argv[6], sys.argv[7], sys.argv[8]
        pairs, seed = int(sys.argv[9]), int(sys.argv[10])
        cells = sys.argv[11:]
        result = {}
        with tempfile.TemporaryDirectory(prefix="lw-cmp-") as tmp:
            for idx, cell in enumerate(cells):
                corpus, ct, t_str = cell.split(":")
                t = int(t_str.lstrip("t"))
                cpath = os.path.join(corpus_dir, f"{corpus}.gz")
                b_exe = base_cli if ct == "cli" else base_api
                c_exe = cand_cli if ct == "cli" else cand_api
                verify_exact(launch, c_exe, corpus, cpath, ct, t, tmp)
                r = run_paired_abba(launch, b_exe, c_exe, corpus, cpath, ct, t, tmp, pairs=pairs, seed=seed + idx)
                result[cell] = r
                print(
                    f"  {cell}: base={r['base_med_ms']}ms cand={r['cand_med_ms']}ms "
                    f"ratio={r['time_ratio']} {r['ci95']} ({r['gain_pct']:+.2f}%) "
                    f"cpu_r={r['cpu_ratio']} rss_r={r['rss_ratio']}",
                    flush=True,
                )
        with open(out_json, "w") as f:
            json.dump(result, f, indent=2)
        print(f"Wrote {out_json}")
    else:
        raise ValueError(f"Unknown action: {action}")


if __name__ == "__main__":
    main()
