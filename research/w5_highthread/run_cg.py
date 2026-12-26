#!/usr/bin/env python3
"""Run deterministic Valgrind Cachegrind factorial matrix for w5_highthread.

Uses UPIGZ_CORPORA (default /tmp/w5-corpus) and CARGO_TARGET_DIR
(default /tmp/w5-targets/highthread-comp). Zero hardcoded user home paths.
"""

import concurrent.futures
import json
import os
import re
import subprocess
import sys
from pathlib import Path

CORPORA_DIR = Path(os.environ.get("UPIGZ_CORPORA", "/tmp/w5-corpus"))
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", "/tmp/w5-targets/highthread-comp"))
BIN = TARGET_DIR / "release" / "upigz_w5_highthread"
OUT_JSON = Path(__file__).resolve().parent / "data" / "cg_matrix.json"

SLICES = [
    ("cg_wd-16", "cg_wd-16.json.gz"),
    ("cg_source-8", "cg_source-8.tar.gz"),
    ("cg_binary-8", "cg_binary-8.tar.gz"),
    ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz"),
    ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz"),
    ("cg_heldout-logs-l1-8", "cg_heldout-logs-l1-8.tar.gz"),
]
MODES = ["stream", "fresh"]
CHUNKS_KIB = [1024, 256]
ARMS = [
    "m3a_w3_matched",
    "m3a_plus_l2",
    "m3a_plus_6a",
    "m3a_l2_6a",
    "m3a_l2_6a_c0",
    "m1_lin_matched",
    "m0_branchless_matched",
]


def parse_cg_stderr(text: str) -> dict:
    def grab(pat: str) -> int:
        m = re.search(pat + r":\s+([\d,]+)", text)
        return int(m.group(1).replace(",", "")) if m else 0

    def grab_pair(pat: str) -> tuple[int, int]:
        m = re.search(pat + r":\s+[\d,]+\s+\(\s*([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", text)
        if not m:
            return (0, 0)
        return (int(m.group(1).replace(",", "")), int(m.group(2).replace(",", "")))

    ir = grab(r"I refs")
    dr, dw = grab_pair(r"D\s+refs")
    d1mr, d1mw = grab_pair(r"D1\s+misses")
    dlmr, dlmw = grab_pair(r"LLd\s+misses")
    bc = grab(r"Branches")
    bcm = grab(r"Mispredicts")
    return {
        "Ir": ir,
        "Dr": dr,
        "Dw": dw,
        "D1mr": d1mr,
        "D1mw": d1mw,
        "DLmr": dlmr,
        "DLmw": dlmw,
        "Bc": bc,
        "Bcm": bcm,
    }


def parse_cg_stdout(text: str) -> dict:
    out = {}
    for line in text.splitlines():
        if line.startswith("CG_OK "):
            for tok in line.split()[1:]:
                if "=" in tok:
                    k, v = tok.split("=", 1)
                    if k in ("out", "prefix", "tail", "tok", "extinct", "c0", "fp", "t", "chunk_kib"):
                        out[k] = int(v)
                    else:
                        out[k] = v
    return out


def model_i9(cg: dict, out_bytes: int, ipc: float = 3.5) -> dict:
    b = max(out_bytes, 1)
    ir_b = cg["Ir"] / b
    d1mr_b = cg["D1mr"] / b
    dlmr_b = cg["DLmr"] / b
    dlmw_b = cg["DLmw"] / b
    bcm_b = cg["Bcm"] / b
    ooo = ir_b / ipc
    bcm = 17.0 * bcm_b
    mem = 10.0 * d1mr_b + 90.0 * (dlmr_b + dlmw_b)
    cyc_b = ooo + bcm + mem
    dram_b = 64.0 * (cg["DLmr"] + cg["DLmw"]) / b
    return {
        "Ir_B": ir_b,
        "Dr_B": cg["Dr"] / b,
        "Dw_B": cg["Dw"] / b,
        "D1mr_B": d1mr_b,
        "D1mw_B": cg["D1mw"] / b,
        "DLmr_B": dlmr_b,
        "DLmw_B": dlmw_b,
        "Bc_B": cg["Bc"] / b,
        "Bcm_B": bcm_b,
        "dram_B_per_B": dram_b,
        "ooo": ooo,
        "bcm": bcm,
        "mem": mem,
        "cyc_B": cyc_b,
        "GBs_1c_49": 4.9 / cyc_b if cyc_b > 0 else 0.0,
    }


def run_one(job: tuple) -> tuple[str, dict]:
    slice_name, gz_file, mode, chunk_kib, arm = job
    gz_path = CORPORA_DIR / gz_file
    key = f"{slice_name}|{mode}|{chunk_kib}K|{arm}"
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--I1=32768,8,64",
        "--D1=32768,8,64",
        "--LL=16777216,16,64",
        "--cachegrind-out-file=/dev/null",
        str(BIN),
        "cg",
        arm,
        mode,
        "1",
        str(chunk_kib),
        str(gz_path),
        "pipe",
    ]
    p = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if p.returncode != 0:
        raise RuntimeError(f"Failed {key}: rc={p.returncode}\nstderr={p.stderr[-800:]}")
    cg = parse_cg_stderr(p.stderr)
    meta = parse_cg_stdout(p.stdout)
    out_bytes = meta.get("out", 0)
    rec = {
        "slice": slice_name,
        "mode": mode,
        "chunk_kib": chunk_kib,
        "arm": arm,
        "counts": cg,
        "meta": meta,
        "model": model_i9(cg, out_bytes, ipc=3.5),
    }
    return key, rec


def compute_interactions(results: dict) -> list[dict]:
    rows = []
    for slice_name, _ in SLICES:
        for mode in MODES:
            for chunk_kib in CHUNKS_KIB:
                k0 = f"{slice_name}|{mode}|{chunk_kib}K|m3a_w3_matched"
                kl = f"{slice_name}|{mode}|{chunk_kib}K|m3a_plus_l2"
                k6 = f"{slice_name}|{mode}|{chunk_kib}K|m3a_plus_6a"
                kb = f"{slice_name}|{mode}|{chunk_kib}K|m3a_l2_6a"
                kc = f"{slice_name}|{mode}|{chunk_kib}K|m3a_l2_6a_c0"
                if not all(k in results for k in (k0, kl, k6, kb, kc)):
                    continue
                r0, rl, r6, rb, rc = (results[k] for k in (k0, kl, k6, kb, rc_key := kc))
                ir0 = r0["counts"]["Ir"]
                d_l2 = rl["counts"]["Ir"] - ir0
                d_6a = r6["counts"]["Ir"] - ir0
                d_both = rb["counts"]["Ir"] - ir0
                resid = d_both - (d_l2 + d_6a)
                d_c0 = rc["counts"]["Ir"] - rb["counts"]["Ir"]

                cyc0 = r0["model"]["cyc_B"]
                cyc_l2 = rl["model"]["cyc_B"] - cyc0
                cyc_6a = r6["model"]["cyc_B"] - cyc0
                cyc_both = rb["model"]["cyc_B"] - cyc0
                cyc_resid = cyc_both - (cyc_l2 + cyc_6a)
                cyc_c0 = rc["model"]["cyc_B"] - rb["model"]["cyc_B"]
                rows.append({
                    "slice": slice_name,
                    "mode": mode,
                    "chunk_kib": chunk_kib,
                    "ir_base": ir0,
                    "d_l2_pct": 100.0 * d_l2 / ir0,
                    "d_6a_pct": 100.0 * d_6a / ir0,
                    "d_both_pct": 100.0 * d_both / ir0,
                    "ir_residual": resid,
                    "ir_residual_pct": 100.0 * resid / ir0,
                    "d_c0_vs_both_pct": 100.0 * d_c0 / rb["counts"]["Ir"],
                    "cyc_base": cyc0,
                    "cyc_l2_pct": 100.0 * cyc_l2 / cyc0,
                    "cyc_6a_pct": 100.0 * cyc_6a / cyc0,
                    "cyc_both_pct": 100.0 * cyc_both / cyc0,
                    "cyc_residual_pct": 100.0 * cyc_resid / cyc0,
                    "cyc_c0_vs_both_pct": 100.0 * cyc_c0 / rb["model"]["cyc_B"],
                    "dlmw_base": r0["counts"]["DLmw"],
                    "dlmw_6a": r6["counts"]["DLmw"],
                    "dlmw_both": rb["counts"]["DLmw"],
                    "dlmr_base": r0["counts"]["DLmr"],
                    "dlmr_both": rb["counts"]["DLmr"],
                    "dram_both": rb["model"]["dram_B_per_B"],
                    "dram_c0": rc["model"]["dram_B_per_B"],
                })
    return rows


def main() -> None:
    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    jobs = []
    for slice_name, gz_file in SLICES:
        for mode in MODES:
            for chunk_kib in CHUNKS_KIB:
                for arm in ARMS:
                    jobs.append((slice_name, gz_file, mode, chunk_kib, arm))
    workers = int(os.environ.get("CG_JOBS", "4"))
    print(f"Running {len(jobs)} Cachegrind jobs with {workers} workers (LL=16MiB)...", flush=True)
    results = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as ex:
        for i, (key, rec) in enumerate(ex.map(run_one, jobs), 1):
            results[key] = rec
            if i % 14 == 0 or i == len(jobs):
                print(f"  [{i}/{len(jobs)}] {key} Ir/B={rec['model']['Ir_B']:.2f} cyc/B={rec['model']['cyc_B']:.2f}", flush=True)
    payload = {
        "cache_geometry": {"I1": "32768,8,64", "D1": "32768,8,64", "LL": "16777216,16,64"},
        "note": "LL set to 16 MiB (closest power-of-2 to i9-10900K 20 MiB L3) to avoid hiding tail_buf evictions.",
        "results": results,
        "interactions": compute_interactions(results),
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"Wrote {OUT_JSON}")


if __name__ == "__main__":
    main()
