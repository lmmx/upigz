#!/usr/bin/env python3
"""Controlled A/B ablation runner comparing a working-tree candidate against exact published
upigz-0.1.3.crate on real wd-256 and silesia in BOTH Layout D (ordinary x86-64-v3) and Layout J
(32-byte JCC branch-aligned), using qual_0_1_4's call-window CPU / RSS driver.

Usage:
  python3 research/resource_model/scripts/ablate_10t.py --label v1_baseline --contracts fresh,stream --threads 4,10,20 --pairs 6
"""

import argparse
import hashlib
import json
import math
import os
import shutil
import statistics
import subprocess
import tarfile
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
QUAL = ROOT / "bench/qual_0_1_4"
CACHE = Path.home() / ".cache/upigz/qual-0.1.4"
WORKDIR = ROOT / "target/ablate_10t"
EV = ROOT / "research/resource_model/evidence"

D_FLAGS = "-C target-cpu=x86-64-v3"
J_FLAGS = "-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"

CORPORA = {
    "wd-256": (CACHE / "wd-256.gz", 268385295),
    "silesia": (CACHE / "silesia.gz", 211957760),
}

T975 = {3: 4.3027, 4: 3.1824, 5: 2.7764, 6: 2.5706, 8: 2.3646, 10: 2.2622, 12: 2.2010}


def ensure_base_bins():
    WORKDIR.mkdir(parents=True, exist_ok=True)
    proc_o = WORKDIR / "proc_metrics.o"
    launch = WORKDIR / "launch"
    if not proc_o.exists():
        subprocess.run(
            ["gcc", "-O2", "-DNDEBUG", "-Wall", "-Wextra", "-Wpedantic", "-march=x86-64-v3",
             "-c", str(QUAL / "proc_metrics.c"), "-o", str(proc_o)],
            check=True,
        )
    if not launch.exists():
        subprocess.run(
            ["gcc", "-O2", "-DNDEBUG", "-Wall", "-Wextra", "-Wpedantic", "-march=x86-64-v3",
             str(QUAL / "launch.c"), "-o", str(launch)],
            check=True,
        )
    base_d = WORKDIR / "api-base-d"
    base_j = WORKDIR / "api-base-j"
    if base_d.exists() and base_j.exists():
        return base_d, base_j, proc_o, launch

    crate = CACHE / "upigz-0.1.3.crate"
    if not crate.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        urllib.request.urlretrieve("https://static.crates.io/crates/upigz/upigz-0.1.3.crate", crate)
    with tempfile.TemporaryDirectory(prefix="ablate-base-") as tmp:
        tdir = Path(tmp)
        with tarfile.open(crate) as tar:
            tar.extractall(tdir, filter="data")
        src = tdir / "upigz-0.1.3"
        for tag, flags, out in [("d", D_FLAGS, base_d), ("j", J_FLAGS, base_j)]:
            tgt = WORKDIR / f"cargo-base-{tag}"
            subprocess.run(
                ["cargo", "build", "--release", "--locked", "--manifest-path", str(src / "Cargo.toml"),
                 "--target-dir", str(tgt)],
                env={**os.environ, "RUSTFLAGS": flags},
                check=True,
            )
            subprocess.run(
                ["rustc", "--edition=2021", "-O", *flags.split(), "-C", "lto=fat", "-C", "codegen-units=1",
                 "-L", f"dependency={tgt}/release/deps",
                 "--extern", f"upigz={tgt}/release/libupigz.rlib",
                 "-C", f"link-arg={proc_o}",
                 str(QUAL / "driver.rs"), "-o", str(out)],
                check=True,
            )
    return base_d, base_j, proc_o, launch


def build_cand_bins(label, proc_o):
    cand_d = WORKDIR / f"api-{label}-d"
    cand_j = WORKDIR / f"api-{label}-j"
    for tag, flags, out in [("d", D_FLAGS, cand_d), ("j", J_FLAGS, cand_j)]:
        tgt = WORKDIR / f"cargo-cand-{tag}"
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--manifest-path", str(ROOT / "Cargo.toml"),
             "--target-dir", str(tgt)],
            env={**os.environ, "RUSTFLAGS": flags},
            check=True,
        )
        subprocess.run(
            ["rustc", "--edition=2021", "-O", *flags.split(), "-C", "lto=fat", "-C", "codegen-units=1",
             "-L", f"dependency={tgt}/release/deps",
             "--extern", f"upigz={tgt}/release/libupigz.rlib",
             "-C", f"link-arg={proc_o}",
             str(QUAL / "driver.rs"), "-o", str(out)],
            check=True,
        )
    return cand_d, cand_j


def run_one(launch, binary, gz, size, contract, threads, err_path):
    res = subprocess.run(
        [str(launch), os.devnull, str(err_path), str(binary), str(gz), str(threads), contract, "sample"],
        stdout=subprocess.PIPE,
        text=True,
        check=True,
        env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"},
    )
    status, wall_ns, cpu_us, rss_kib, _minflt = map(int, res.stdout.split())
    assert status == 0, f"failed: {err_path.read_text()}"
    parts = list(map(int, err_path.read_text().split()))
    n, call_ns, drop_ns, call_cpu_ns, call_minflt, load_ns, load_cpu_ns, rss_load, rss_ret, rss_drop, td_ns, td_cpu = parts
    assert n == size
    return {
        "call_ns": call_ns,
        "drop_ns": drop_ns,
        "cpu_ns": call_cpu_ns,
        "rss_kib": rss_kib,
        "minflt": call_minflt,
        "rss_load_kib": rss_load,
        "rss_ret_kib": rss_ret,
        "td_ns": td_ns,
    }


def ratio_ci(vals):
    logs = [math.log(v) for v in vals]
    pairs = [(a + b) / 2.0 for a, b in zip(logs[::2], logs[1::2])]
    mean = statistics.mean(pairs)
    sd = statistics.stdev(pairs) if len(pairs) > 1 else 0.0
    tval = T975.get(len(pairs), 2.2622)
    hw = tval * sd / math.sqrt(len(pairs))
    return [math.exp(mean), math.exp(mean - hw), math.exp(mean + hw)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--label", required=True)
    ap.add_argument("--contracts", default="fresh,stream")
    ap.add_argument("--corpora", default="wd-256,silesia")
    ap.add_argument("--threads", default="4,10,20")
    ap.add_argument("--pairs", type=int, default=6)
    ap.add_argument("--layouts", default="D,J")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    base_d, base_j, proc_o, launch = ensure_base_bins()
    cand_d, cand_j = build_cand_bins(args.label, proc_o)
    bins = {"D": (base_d, cand_d), "J": (base_j, cand_j)}

    contracts = args.contracts.split(",")
    corpora = args.corpora.split(",")
    threads = [int(x) for x in args.threads.split(",")]
    layouts = args.layouts.split(",")
    err_path = WORKDIR / f"err_{args.label}.txt"

    results = []
    print(f"\n=== ABLATION `{args.label}` vs published 0.1.3 ({args.pairs} mirrored pairs) ===")
    print(
        f"{'cell':18} {'L':1} {'t':>2} | {'wall_r [95% CI]':>23} | {'cpu_r [95% CI]':>23} | "
        f"{'cpus b->c':>10} | {'rss b->c (r)':>19} | {'flt_r':>5}"
    )
    for corpus in corpora:
        gz, size = CORPORA[corpus]
        for contract in contracts:
            for layout in layouts:
                b_bin, c_bin = bins[layout]
                for t in threads:
                    # 1 warmup pair
                    run_one(launch, b_bin, gz, size, contract, t, err_path)
                    run_one(launch, c_bin, gz, size, contract, t, err_path)
                    b_rows, c_rows = [], []
                    for _ in range(args.pairs):
                        b_rows.append(run_one(launch, b_bin, gz, size, contract, t, err_path))
                        c_rows.append(run_one(launch, c_bin, gz, size, contract, t, err_path))
                        c_rows.append(run_one(launch, c_bin, gz, size, contract, t, err_path))
                        b_rows.append(run_one(launch, b_bin, gz, size, contract, t, err_path))
                    wr = ratio_ci([c["call_ns"] / b["call_ns"] for b, c in zip(b_rows, c_rows)])
                    cr = ratio_ci([c["cpu_ns"] / b["cpu_ns"] for b, c in zip(b_rows, c_rows)])
                    b_cpus = sum(x["cpu_ns"] for x in b_rows) / sum(x["call_ns"] for x in b_rows)
                    c_cpus = sum(x["cpu_ns"] for x in c_rows) / sum(x["call_ns"] for x in c_rows)
                    b_rss = statistics.median(x["rss_kib"] for x in b_rows) / 1024.0
                    c_rss = statistics.median(x["rss_kib"] for x in c_rows) / 1024.0
                    rr = c_rss / b_rss
                    b_flt = statistics.median(x["minflt"] for x in b_rows)
                    c_flt = statistics.median(x["minflt"] for x in c_rows)
                    fr = c_flt / max(1, b_flt)
                    print(
                        f"{corpus+':'+contract:18} {layout:1} {t:2d} | "
                        f"{wr[0]:.4f} [{wr[1]:.4f},{wr[2]:.4f}] | "
                        f"{cr[0]:.4f} [{cr[1]:.4f},{cr[2]:.4f}] | "
                        f"{b_cpus:4.2f}->{c_cpus:4.2f} | "
                        f"{b_rss:5.1f}->{c_rss:5.1f} ({rr:.3f}) | {fr:5.3f}"
                    )
                    results.append({
                        "label": args.label,
                        "corpus": corpus,
                        "contract": contract,
                        "layout": layout,
                        "threads": t,
                        "wall_ratio": [round(x, 4) for x in wr],
                        "cpu_ratio": [round(x, 4) for x in cr],
                        "base_cpus": round(b_cpus, 3),
                        "cand_cpus": round(c_cpus, 3),
                        "base_rss_mib": round(b_rss, 2),
                        "cand_rss_mib": round(c_rss, 2),
                        "rss_ratio": round(rr, 4),
                        "minflt_ratio": round(fr, 4),
                    })
    if args.out:
        Path(args.out).write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    main()
