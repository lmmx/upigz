#!/usr/bin/env python3
"""Reproducible verification & benchmark driver for upigz_integration_candidate.

Usage:
    python3 bench_repro.py --smoke        # fast review (~15-30s): build + unit tests + adv + corpora + 1-round bench
    python3 bench_repro.py                # full run: verify (545 adv + spectest 2000 + corpora) + 11-round A/B + CLI baselines + cachegrind
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import os
import re
import statistics
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "/home/antigravity/upigz-corpora"))
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", str(HERE.parent.parent / "target")))
BIN = TARGET_DIR / "release" / "upigz_integration_candidate"

# Two-sided 95% Student's t critical values by degrees of freedom.
T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
    6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
    11: 2.201, 12: 2.179, 15: 2.131, 20: 2.086,
}

ARMS = [
    "m3a_lin_composed",
    "m1_lin_composed",
    "m0_branchless_composed",
    "m3a_lin_base",
    "m0_master",
]

CG_KEYS = ["Ir", "Dr", "D1mr", "DLmr", "Dw", "DLmw", "Bc", "Bcm"]


def run(cmd: list[str], env=None, capture: bool = True, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd,
        env=env,
        text=True,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.PIPE if capture else None,
        check=check,
    )


def build() -> None:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(TARGET_DIR)
    print(f"[build] CARGO_TARGET_DIR={TARGET_DIR}")
    run(["cargo", "build", "--release", "--manifest-path", str(HERE / "Cargo.toml")], env=env, capture=False)


def gm_ci(values: list[float]) -> tuple[float, float, float]:
    xs = [math.log(max(v, 1e-9)) for v in values]
    m = statistics.mean(xs)
    if len(xs) < 2:
        g = math.exp(m)
        return g, g, g
    sd = statistics.stdev(xs)
    df = len(xs) - 1
    t = T95.get(df, 1.96)
    half = t * sd / math.sqrt(len(xs))
    return math.exp(m), math.exp(m - half), math.exp(m + half)


def summarize_ab(csv_path: Path) -> dict:
    rows = []
    with open(csv_path) as f:
        for r in csv.DictReader(f):
            r["threads"] = int(r["threads"])
            r["round"] = int(r["round"])
            r["chunk_bytes"] = int(r["chunk_bytes"])
            r["out_bytes"] = int(r["out_bytes"])
            r["dec_ms"] = float(r["dec_ms"])
            r["drop_ms"] = float(r["drop_ms"])
            r["tot_ms"] = float(r["tot_ms"])
            rows.append(r)

    # Drop round 0 warmup if there are >= 2 rounds
    max_r = max(r["round"] for r in rows)
    kept = [r for r in rows if r["round"] >= 1] if max_r >= 1 else rows

    grouped: dict[tuple, dict[str, list[dict]]] = defaultdict(lambda: defaultdict(list))
    for r in kept:
        key = (r["mode"], r["corpus"], r["threads"])
        grouped[key][r["arm"]].append(r)

    summary = {"rounds_measured": max_r if max_r >= 1 else 1, "cells": []}
    for (mode, corpus, threads), by_arm in sorted(grouped.items()):
        out_bytes = next(iter(by_arm.values()))[0]["out_bytes"]
        cell = {
            "mode": mode,
            "corpus": corpus,
            "threads": threads,
            "out_bytes": out_bytes,
            "arms": {},
            "ratios": {},
        }
        for arm in ARMS:
            if arm not in by_arm:
                continue
            rs = sorted(by_arm[arm], key=lambda x: x["round"])
            dec_gm, dec_lo, dec_hi = gm_ci([x["dec_ms"] for x in rs])
            tot_gm, tot_lo, tot_hi = gm_ci([x["tot_ms"] for x in rs])
            drop_med = statistics.median([x["drop_ms"] for x in rs])
            cell["arms"][arm] = {
                "dec_ms_gm": round(dec_gm, 4),
                "dec_ms_lo": round(dec_lo, 4),
                "dec_ms_hi": round(dec_hi, 4),
                "dec_gbs": round((out_bytes / 1e9) / (dec_gm / 1e3), 4),
                "tot_ms_gm": round(tot_gm, 4),
                "tot_ms_lo": round(tot_lo, 4),
                "tot_ms_hi": round(tot_hi, 4),
                "tot_gbs": round((out_bytes / 1e9) / (tot_gm / 1e3), 4),
                "drop_ms_med": round(drop_med, 4),
            }
        # Paired log-scale ratios vs m3a_lin_composed (ratio < 1 means m3a_lin_composed is faster;
        # we report arm/m3a_lin_composed? Wait: report m3a_lin_composed / ref so < 1 means win!)
        if "m3a_lin_composed" in by_arm:
            c_map = {x["round"]: x for x in by_arm["m3a_lin_composed"]}
            for ref in ["m3a_lin_base", "m1_lin_composed", "m0_branchless_composed", "m0_master"]:
                if ref not in by_arm:
                    continue
                r_map = {x["round"]: x for x in by_arm[ref]}
                common = sorted(set(c_map) & set(r_map))
                if not common:
                    continue
                ratios = [c_map[k]["dec_ms"] / r_map[k]["dec_ms"] for k in common]
                gm, lo, hi = gm_ci(ratios)
                cell["ratios"][f"m3a_lin_composed/{ref}"] = {
                    "gm": round(gm, 4),
                    "ci_lo": round(lo, 4),
                    "ci_hi": round(hi, 4),
                }
        summary["cells"].append(cell)
    return summary


def parse_time_v(stderr: str) -> dict:
    def grab(pat, cast=float):
        m = re.search(pat, stderr)
        return cast(m.group(1)) if m else 0

    usr = grab(r"User time \(seconds\):\s*([0-9.]+)")
    sys_t = grab(r"System time \(seconds\):\s*([0-9.]+)")
    rss_kb = grab(r"Maximum resident set size \(kbytes\):\s*([0-9]+)", int)
    minflt = grab(r"Minor \(reclaiming a frame\) page faults:\s*([0-9]+)", int)
    return {"user_ms": usr * 1e3, "sys_ms": sys_t * 1e3, "rss_mib": rss_kb / 1024.0, "minflt": minflt}


def bench_cli_baselines(out_csv: Path, iters: int = 5) -> list[dict]:
    gz = CORPORA / "wd-256.json.gz"
    out_bytes = 268385295
    unmod = Path("/home/antigravity/lmmx/upigz/target/release/upigz")
    rapid = CORPORA / "venv" / "bin" / "rapidgzip"
    tools = [
        ("igzip 2.31.0", ["igzip", "-dc", str(gz)]),
        ("libdeflate-gunzip 1.19", ["libdeflate-gunzip", "-dc", str(gz)]),
        ("rapidgzip 0.16.2 -P1 --verify", [str(rapid), "-P1", "--verify", "-dc", str(gz)]),
        ("rapidgzip 0.16.2 -P4 --verify", [str(rapid), "-P4", "--verify", "-dc", str(gz)]),
        ("upigz unmod zcat 1T", [str(unmod), "zcat", str(gz), "1", "1024"]),
        ("upigz unmod zcat 4T", [str(unmod), "zcat", str(gz), "4", "1024"]),
        ("candidate zcat stream 1T", [str(BIN), "zcat", str(gz), "1", "1024"]),
        ("candidate zcat stream 4T", [str(BIN), "zcat", str(gz), "4", "1024"]),
        ("candidate zcat fresh 1T", [str(BIN), "zcat", str(gz), "1", "1024", "--fresh"]),
        ("candidate zcat fresh 4T", [str(BIN), "zcat", str(gz), "4", "1024", "--fresh"]),
    ]
    rows = []
    for name, cmd in tools:
        # 1 warmup
        with open(os.devnull, "wb") as dn:
            subprocess.run(cmd, stdout=dn, stderr=subprocess.DEVNULL, check=True)
        samples = []
        for _ in range(iters):
            t0 = time.perf_counter()
            with open(os.devnull, "wb") as dn:
                proc = subprocess.Popen(cmd, stdout=dn, stderr=subprocess.DEVNULL)
                _, status, ru = os.wait4(proc.pid, 0)
            wall_ms = (time.perf_counter() - t0) * 1e3
            if status != 0:
                raise RuntimeError(f"{name} exited with status {status}")
            tv = {
                "wall_ms": wall_ms,
                "user_ms": ru.ru_utime * 1e3,
                "sys_ms": ru.ru_stime * 1e3,
                "rss_mib": ru.ru_maxrss / 1024.0,
                "minflt": ru.ru_minflt,
            }
            samples.append(tv)
        row = {
            "tool": name,
            "wall_ms_med": round(statistics.median([s["wall_ms"] for s in samples]), 2),
            "user_ms_med": round(statistics.median([s["user_ms"] for s in samples]), 2),
            "sys_ms_med": round(statistics.median([s["sys_ms"] for s in samples]), 2),
            "gbs": round((out_bytes / 1e9) / (statistics.median([s["wall_ms"] for s in samples]) / 1e3), 3),
            "rss_mib_med": round(statistics.median([s["rss_mib"] for s in samples]), 1),
            "minflt_med": int(statistics.median([s["minflt"] for s in samples])),
        }
        rows.append(row)
        print(f"  [cli] {name:32s}  wall={row['wall_ms_med']:7.2f} ms  {row['gbs']:.3f} GB/s  rss={row['rss_mib_med']:6.1f} MiB  minflt={row['minflt_med']}")

    with open(out_csv, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)
    return rows


def parse_cg_stderr(text: str) -> dict[str, int]:
    res = {}
    for line in text.splitlines():
        m = re.match(r"==\d+==\s+([A-Za-z0-9]+)\s+(?:refs|misses):\s+([0-9,]+)", line)
        if m:
            key = m.group(1)
            val = int(m.group(2).replace(",", ""))
            if key == "I":
                res["Ir"] = val
            elif key == "D":
                res["Dr"] = val
            elif key == "D1":
                res["D1mr"] = val
            elif key == "LLd":
                res["DLmr"] = val
    # More accurate summary lines:
    def grab_cg(label):
        m = re.search(rf"==\d+==\s+{label}:\s+([0-9,]+)", text)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(label):
        m = re.search(rf"==\d+==\s+{label}:\s+([0-9,]+)\s+\(\s*([0-9,]+)\s+rd\s+\+\s+([0-9,]+)\s+wr\)", text)
        if m:
            return int(m.group(2).replace(",", "")), int(m.group(3).replace(",", ""))
        return 0, 0

    ir = grab_cg("I refs")
    dr, dw = grab_pair(r"D\s+refs")
    d1r, _ = grab_pair(r"D1\s+misses")
    dlr, dlw = grab_pair(r"LLd\s+misses")
    bc = grab_cg("Branches")
    bcm = grab_cg("Mispredicts")
    return {"Ir": ir, "Dr": dr, "D1mr": d1r, "DLmr": dlr, "Dw": dw, "DLmw": dlw, "Bc": bc, "Bcm": bcm}


def run_cachegrind(cg_dir: Path) -> dict:
    cg_dir.mkdir(parents=True, exist_ok=True)
    jobs = [
        ("wd-64", CORPORA / "wd-64.json.gz", 1024 * 1024, "stream"),
        ("wd-64", CORPORA / "wd-64.json.gz", 1024 * 1024, "fresh"),
        ("source", CORPORA / "source.tar.gz", 64 * 1024, "stream"),
    ]
    out_data = {}
    for cname, path, chunk_bytes, mode in jobs:
        # Baseline `none`
        base_cmd = [
            "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
            "--cachegrind-out-file=/dev/null",
            str(BIN), "cg", "none", "m3a_lin_composed", str(path), str(chunk_bytes), "1",
        ]
        bp = run(base_cmd)
        (cg_dir / f"{cname}_{mode}_none.stderr").write_text(bp.stderr)
        base = parse_cg_stderr(bp.stderr)
        key = f"{cname}/{mode}"
        out_data[key] = {"base": base, "arms": {}}
        for arm in ARMS:
            cmd = [
                "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
                "--cachegrind-out-file=/dev/null",
                str(BIN), "cg", mode, arm, str(path), str(chunk_bytes), "1",
            ]
            p = run(cmd)
            (cg_dir / f"{cname}_{mode}_{arm}.stderr").write_text(p.stderr)
            raw_m = parse_cg_stderr(p.stderr)
            delta = {k: max(0, raw_m[k] - base[k]) for k in CG_KEYS}
            out_data[key]["arms"][arm] = delta
            print(f"  [cg] {key:14s} {arm:24s} Ir={delta['Ir']:>13,} D1mr={delta['D1mr']:>10,} DLmr={delta['DLmr']:>8,} DLmw={delta['DLmw']:>10,} Bcm={delta['Bcm']:>10,}")
    (DATA / "cachegrind.json").write_text(json.dumps(out_data, indent=2) + "\n")
    return out_data


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--smoke", action="store_true", help="Fast 1-round smoke run for cold review")
    ap.add_argument("--skip-cg", action="store_true", help="Skip valgrind cachegrind")
    ap.add_argument("--skip-cli", action="store_true", help="Skip external CLI baselines")
    ap.add_argument("--rounds", type=int, default=0, help="Override total rounds (incl. round 0 warmup)")
    ap.add_argument("--out-dir", type=Path, default=None, help="Output directory (defaults to tempdir for --smoke, data/ otherwise)")
    args = ap.parse_args()

    build()

    if args.smoke:
        print("[smoke] Running unit tests (incl. 545/545 adversarial)...")
        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = str(TARGET_DIR)
        run(["cargo", "test", "--release", "--manifest-path", str(HERE / "Cargo.toml")], env=env, capture=False)
        print("[smoke] Running 2-round (1 warmup + 1 measured) matched A/B...")
        rounds = args.rounds or 2
        p = run([str(BIN), "bench", str(CORPORA), str(rounds)])
        if args.out_dir is not None:
            args.out_dir.mkdir(parents=True, exist_ok=True)
            smoke_csv = args.out_dir / "smoke_ab.csv"
            smoke_csv.write_text(p.stdout)
            summary = summarize_ab(smoke_csv)
        else:
            with tempfile.TemporaryDirectory(prefix="upigz-smoke-") as td:
                smoke_csv = Path(td) / "smoke_ab.csv"
                smoke_csv.write_text(p.stdout)
                summary = summarize_ab(smoke_csv)
        for c in summary["cells"]:
            if c["threads"] == 4 and c["corpus"] in ("wd-256", "source"):
                m3 = c["arms"]["m3a_lin_composed"]
                mb = c["arms"]["m3a_lin_base"]
                r = c["ratios"]["m3a_lin_composed/m3a_lin_base"]["gm"]
                print(f"  [smoke] {c['mode']:6s} {c['corpus']:6s} t=4: m3a_c={m3['dec_gbs']:.3f} GB/s  m3a_b={mb['dec_gbs']:.3f} GB/s  ratio={r:.4f}")
        print("[smoke] PASS")
        return 0

    out_data = args.out_dir if args.out_dir is not None else DATA
    out_data.mkdir(parents=True, exist_ok=True)

    print("[verify] Running 545/545 adversarial + spectest 2000 + 4 corpora exactness...")
    vp = run([str(BIN), "verify", str(CORPORA)])
    (out_data / "verify.txt").write_text(vp.stdout + vp.stderr)
    print(vp.stdout.strip())

    rounds = args.rounds or 12
    print(f"[bench] Running paired shuffled A/B ({rounds} rounds: 1 warmup + {rounds - 1} measured)...")
    bp = run([str(BIN), "bench", str(CORPORA), str(rounds)])
    ab_csv = out_data / "bench_ab.csv"
    ab_csv.write_text(bp.stdout)
    summary = summarize_ab(ab_csv)
    (out_data / "bench_summary.json").write_text(json.dumps(summary, indent=2) + "\n")

    lines = []
    for c in summary["cells"]:
        a = c["arms"]
        r = c["ratios"]
        lines.append(
            f"{c['mode']:6s} {c['corpus']:6s} t={c['threads']} | "
            f"m3a_c={a['m3a_lin_composed']['dec_gbs']:.3f} "
            f"m3a_b={a['m3a_lin_base']['dec_gbs']:.3f} "
            f"m1_c={a['m1_lin_composed']['dec_gbs']:.3f} "
            f"m0_c={a['m0_branchless_composed']['dec_gbs']:.3f} "
            f"m0_m={a['m0_master']['dec_gbs']:.3f} | "
            f"c/base={r['m3a_lin_composed/m3a_lin_base']['gm']:.4f} "
            f"[{r['m3a_lin_composed/m3a_lin_base']['ci_lo']:.4f},{r['m3a_lin_composed/m3a_lin_base']['ci_hi']:.4f}]"
        )
    text_sum = "\n".join(lines) + "\n"
    (out_data / "bench_summary.txt").write_text(text_sum)
    print(text_sum)

    if not args.skip_cli:
        print("[cli] Running separate CLI baselines on wd-256.json.gz -> /dev/null...")
        bench_cli_baselines(out_data / "cli_baselines.csv", iters=5)

    if not args.skip_cg:
        print("[cg] Running deterministic valgrind cachegrind matrix...")
        run_cachegrind(out_data / "cachegrind")

    print("[done] All outputs written to", out_data)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
