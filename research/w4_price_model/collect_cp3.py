#!/usr/bin/env python3
"""Collect CP3 deterministic matched-scheduler Cachegrind matrix (calibration + held-out)
and indicative shuffled paired A/B ablation (round 0 dropped, log-GM + 95% t-CI).

Usage:
    UPIGZ_CORPORA=... CARGO_TARGET_DIR=... python3 collect_cp3.py [--rounds N]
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
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
CORPORA = Path(os.environ["UPIGZ_CORPORA"])
TARGET_DIR = Path(os.environ["CARGO_TARGET_DIR"])
BIN = TARGET_DIR / "release" / "upigz_w4_price_model"

CG_KEYS = ["Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw", "Bc", "Bcm"]

T95 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571,
    6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
    11: 2.201, 12: 2.179, 15: 2.131, 20: 2.086,
}


def chunk_bytes_for(name: str) -> int:
    if "wd" in name or "logs" in name:
        return 1024 * 1024
    if "source" in name or "small" in name or "multimember" in name:
        return 64 * 1024
    return 256 * 1024


def parse_cg(stderr: str) -> dict[str, int]:
    def grab(pat: str) -> int:
        m = re.search(rf"==\d+==\s+{pat}:\s+([0-9,]+)", stderr)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(pat: str) -> tuple[int, int]:
        m = re.search(
            rf"==\d+==\s+{pat}:\s+([0-9,]+)\s+\(\s*([0-9,]+)\s+rd\s+\+\s+([0-9,]+)\s+wr\)",
            stderr,
        )
        if m:
            return int(m.group(2).replace(",", "")), int(m.group(3).replace(",", ""))
        return 0, 0

    ir = grab(r"I refs")
    dr, dw = grab_pair(r"D\s+refs")
    d1mr, d1mw = grab_pair(r"D1\s+misses")
    dlmr, dlmw = grab_pair(r"LLd\s+misses")
    bc = grab(r"Branches")
    bcm = grab(r"Mispredicts")
    return {
        "Ir": ir, "Dr": dr, "Dw": dw,
        "D1mr": d1mr, "D1mw": d1mw,
        "DLmr": dlmr, "DLmw": dlmw,
        "Bc": bc, "Bcm": bcm,
    }


def run_cg(cmd: list[str]) -> tuple[dict[str, int], str]:
    full = [
        "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
    ] + cmd
    p = subprocess.run(full, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    return parse_cg(p.stderr), p.stdout.strip()


def gm_ci(values: list[float]) -> tuple[float, float, float]:
    xs = [math.log(max(v, 1e-9)) for v in values]
    m = statistics.mean(xs)
    if len(xs) < 2:
        g = math.exp(m)
        return g, g, g
    sd = statistics.stdev(xs)
    t = T95.get(len(xs) - 1, 1.96)
    half = t * sd / math.sqrt(len(xs))
    return math.exp(m), math.exp(m - half), math.exp(m + half)


def collect_heldout_cg(manifest: dict) -> dict:
    print("[1/3] Collecting held-out + matched-barrier Cachegrind (t=1)...")
    targets = [
        ("cg_wd-16", manifest["cg_slices"]["cg_wd-16"]["file"]),
        ("cg_source-8", manifest["cg_slices"]["cg_source-8"]["file"]),
        ("cg_binary-8", manifest["cg_slices"]["cg_binary-8"]["file"]),
        ("cg_heldout-docs-8", manifest["cg_slices"]["cg_heldout-docs-8"]["file"]),
        ("cg_heldout-elf-l9-8", manifest["cg_slices"]["cg_heldout-elf-l9-8"]["file"]),
        ("cg_heldout-logs-l1-8", manifest["cg_slices"]["cg_heldout-logs-l1-8"]["file"]),
        ("heldout-small-1m", manifest["corpora"]["heldout-small-1m"]["file"]),
        ("heldout-multimember", manifest["corpora"]["heldout-multimember"]["file"]),
        ("heldout-stored", manifest["corpora"]["heldout-stored"]["file"]),
    ]
    out = {}
    for name, fname in targets:
        path = str(CORPORA / fname)
        cb = str(chunk_bytes_for(name))
        base, _ = run_cg([str(BIN), "bench-one", "none", "barrier", "direct_u8", "1", cb, path])
        entry = {"base": base, "direct_u8": {}, "m3a_lin_composed": {}, "m1_lin_composed": {}, "m0_branchless_composed": {}}
        # direct_u8 fresh & stream
        for mode in ("fresh", "stream"):
            raw, stdout = run_cg([str(BIN), "bench-one", mode, "none", "direct_u8", "1", cb, path])
            delta = {k: max(0, raw[k] - base[k]) for k in CG_KEYS}
            entry["direct_u8"][mode] = {"cg": delta, "meta": json.loads(stdout)}
            print(f"  [cg] {name:22s} direct_u8/{mode:6s} Ir={delta['Ir']:>13,} D1mr={delta['D1mr']:>9,} DLmw={delta['DLmw']:>9,} Bcm={delta['Bcm']:>9,}")
        # Matched barrier stream t=1 across M3a, M1, M0
        for arm in ("m3a_lin_composed", "m1_lin_composed", "m0_branchless_composed"):
            raw, stdout = run_cg([str(BIN), "bench-one", "stream", "barrier", arm, "1", cb, path])
            delta = {k: max(0, raw[k] - base[k]) for k in CG_KEYS}
            entry[arm]["stream"] = {"cg": delta, "meta": json.loads(stdout)}
            print(f"  [cg] {name:22s} {arm:22s} Ir={delta['Ir']:>13,} D1mr={delta['D1mr']:>9,} DLmw={delta['DLmw']:>9,} Bcm={delta['Bcm']:>9,}")
        out[name] = entry
    # Split cleanly into full matrix + heldout-only file for price_model.py --eval
    (DATA / "cp3_matched_cg_matrix.json").write_text(json.dumps(out, indent=2) + "\n")
    ho_only = {k: v for k, v in out.items() if "heldout" in k}
    (DATA / "cp3_heldout_cg.json").write_text(json.dumps(ho_only, indent=2) + "\n")
    return out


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

    max_r = max(r["round"] for r in rows)
    kept = [r for r in rows if r["round"] >= 1] if max_r >= 1 else rows

    grouped: dict[tuple, dict[str, list[dict]]] = defaultdict(lambda: defaultdict(list))
    for r in kept:
        key = (r["mode"], r["corpus"], r["threads"])
        label = f"{r['sched']}/{r['arm']}"
        grouped[key][label].append(r)

    summary = {"rounds_measured": max_r if max_r >= 1 else 1, "note": "Cloud VM indicative only", "cells": []}
    for (mode, corpus, threads), by_label in sorted(grouped.items()):
        out_bytes = next(iter(by_label.values()))[0]["out_bytes"]
        arms = {}
        for label, rs in sorted(by_label.items()):
            gm, lo, hi = gm_ci([x["dec_ms"] for x in rs])
            drop_med = statistics.median([x["drop_ms"] for x in rs])
            arms[label] = {
                "dec_ms_gm": round(gm, 4),
                "dec_ms_lo": round(lo, 4),
                "dec_ms_hi": round(hi, 4),
                "dec_gbs": round((out_bytes / 1e9) / (gm / 1e3), 4),
                "drop_ms_med": round(drop_med, 4),
            }

        def paired_ratio(num: str, den: str) -> dict | None:
            if num not in by_label or den not in by_label:
                return None
            nm = {x["round"]: x["dec_ms"] for x in by_label[num]}
            dm = {x["round"]: x["dec_ms"] for x in by_label[den]}
            common = sorted(set(nm) & set(dm))
            if not common:
                return None
            g, lo, hi = gm_ci([nm[k] / dm[k] for k in common])
            return {"gm": round(g, 4), "ci_lo": round(lo, 4), "ci_hi": round(hi, 4)}

        decomp = {}
        for k_name, num, den in [
            ("repr_m3a_vs_m1_barrier", "barrier/m3a_lin_composed", "barrier/m1_lin_composed"),
            ("repr_m3a_vs_m0_barrier", "barrier/m3a_lin_composed", "barrier/m0_branchless_composed"),
            ("repr_m1_vs_m0_barrier", "barrier/m1_lin_composed", "barrier/m0_branchless_composed"),
            ("pipe_overlap_m3a", "pipelined_t/m3a_lin_composed", "barrier/m3a_lin_composed"),
            ("pipe_overlap_m1", "pipelined_t/m1_lin_composed", "barrier/m1_lin_composed"),
            ("pipe_overlap_m0", "pipelined_t/m0_branchless_composed", "barrier/m0_branchless_composed"),
            ("extra_writer_m3a", "pipelined_t_plus_1/m3a_lin_composed", "pipelined_t/m3a_lin_composed"),
            ("extra_writer_m1", "pipelined_t_plus_1/m1_lin_composed", "pipelined_t/m1_lin_composed"),
            ("extra_writer_m0", "pipelined_t_plus_1/m0_branchless_composed", "pipelined_t/m0_branchless_composed"),
            ("direct_vs_m3a_pipe_t", "none/direct_u8", "pipelined_t/m3a_lin_composed"),
            ("bypass_vs_m3a_pipe_t", "pipelined_t/direct_chunk0_bypass", "pipelined_t/m3a_lin_composed"),
            ("direct_vs_m3a_barrier", "none/direct_u8", "barrier/m3a_lin_composed"),
            ("bypass_vs_m3a_barrier", "barrier/direct_chunk0_bypass", "barrier/m3a_lin_composed"),
            ("orig_vs_pipe_t1_m3a", "orig/m3a_lin_composed", "pipelined_t_plus_1/m3a_lin_composed"),
        ]:
            val = paired_ratio(num, den)
            if val is not None:
                decomp[k_name] = val

        summary["cells"].append({
            "mode": mode,
            "corpus": corpus,
            "threads": threads,
            "out_bytes": out_bytes,
            "arms": arms,
            "decomposition": decomp,
        })
    return summary


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--rounds", type=int, default=6, help="Total A/B rounds incl. round 0 warmup")
    ap.add_argument("--skip-cg", action="store_true")
    ap.add_argument("--skip-ab", action="store_true")
    args = ap.parse_args()

    DATA.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((CORPORA / "MANIFEST.json").read_text())

    if not args.skip_cg:
        collect_heldout_cg(manifest)

    if not args.skip_ab:
        print(f"[2/3] Running indicative shuffled paired A/B ({args.rounds} rounds, round 0 dropped)...")
        p = subprocess.run(
            [str(BIN), "bench-ab", str(CORPORA), str(args.rounds)],
            text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True,
        )
        csv_path = DATA / "cp3_ab.csv"
        csv_path.write_text(p.stdout)
        summary = summarize_ab(csv_path)
        (DATA / "cp3_ab_summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(f"  wrote {csv_path} and cp3_ab_summary.json ({len(summary['cells'])} cells)")

    print("[3/3] Running out-of-sample price model evaluation...")
    subprocess.run(["python3", str(HERE / "price_model.py"), "--eval"], check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
