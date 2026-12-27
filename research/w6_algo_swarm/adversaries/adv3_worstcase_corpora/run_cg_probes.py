#!/usr/bin/env python3
"""
Isolated Valgrind Cachegrind (exact CFAR v2 geometry: I1=32K,8,64 D1=32K,8,64 LL=20M,20,64 --branch-sim=yes)
and native x86-64-v3 micro-probe runner for adv3_worstcase_corpora.
Measures:
  1. Arbitrary-code UTF-8 non-contiguous single-pass AVX2 vpcmpeqb+vpblendvb (K=4, 8, 16)
     + 16 KiB L1-hot fused CRC-32 vs contiguous-high vs lut256_u1 / lut256_u8
  2. Adaptive TailPhi (T=128K, T=256K) vs ring_192k vs ring_384k on real dumped adversarial chunks
"""

import json
import os
import re
import struct
import subprocess

BASE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(BASE, "adv3_sim", "target", "release", "probe_adv")
DUMPS = os.path.join(BASE, "chunk_dumps")


def run_cg(args: list) -> dict:
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--I1=32768,8,64",
        "--D1=32768,8,64",
        "--LL=20971520,20,64",
        "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
        BIN,
    ] + args
    p = subprocess.run(cmd, capture_output=True, text=True, check=True)
    stderr = p.stderr
    metrics = {}
    patterns = {
        "Ir": r"I\s+refs:\s+([\d,]+)",
        "Dr": r"D\s+refs:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd",
        "Dw": r"D\s+refs:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr\)",
        "D1mr": r"D1\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd",
        "D1mw": r"D1\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr\)",
        "DLmr": r"LLd\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd",
        "DLmw": r"LLd\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr\)",
        "Bc": r"Branches:\s+[\d,]+\s+\(\s*([\d,]+)\s+cond",
        "Bcm": r"Mispredicts:\s+[\d,]+\s+\(\s*([\d,]+)\s+cond",
    }
    for k, pat in patterns.items():
        m = re.search(pat, stderr)
        metrics[k] = int(m.group(1).replace(",", "")) if m else 0
    return metrics


def sub_metrics(a: dict, b: dict) -> dict:
    return {k: a[k] - b[k] for k in a}


def dump_total_bytes(path: str) -> int:
    with open(path, "rb") as f:
        n = struct.unpack("<I", f.read(4))[0]
        tot = 0
        for _ in range(n):
            out_len, lits_len, cmds_len = struct.unpack("<QQQ", f.read(24))
            tot += out_len
            f.seek(lits_len + cmds_len * 4, os.SEEK_CUR)
    return tot


def main():
    results = {"xlate": {}, "phi": {}, "native": ""}

    print("=== Running Cachegrind on Arbitrary-Code UTF-8 Fused 16K Kernels (4 MiB) ===")
    noop_x = run_cg(["cg_xlate", "noop"])
    n_bytes = 4 * 1024 * 1024
    xlate_kernels = [
        "arb_k4_16k",
        "arb_k8_16k",
        "contig_k8_16k",
        "arb_k16_16k",
        "contig_k16_16k",
        "lut256_u1_16k",
        "lut256_u8_16k",
    ]
    lines = []
    hdr = f"{'Kernel':<18} {'Ir/B':>7} {'Dr/B':>7} {'Dw/B':>7} {'D1mr':>9} {'D1mw':>8} {'DLmw':>7} {'Bcm':>7}"
    print(hdr)
    lines.append("=== Cachegrind: Arbitrary-Code UTF-8 Fused 16K Resolve + CRC-32 (4 MiB, x86-64-v3) ===")
    lines.append(hdr)
    for k in xlate_kernels:
        m = sub_metrics(run_cg(["cg_xlate", k]), noop_x)
        results["xlate"][k] = m
        row = (
            f"{k:<18} {m['Ir']/n_bytes:7.3f} {m['Dr']/n_bytes:7.3f} {m['Dw']/n_bytes:7.3f} "
            f"{m['D1mr']:9d} {m['D1mw']:8d} {m['DLmw']:7d} {m['Bcm']:7d}"
        )
        print(row)
        lines.append(row)

    print("\n=== Running Cachegrind on Adaptive TailPhi vs RingLinear on Dumped Adversarial Chunks ===")
    lines.append("\n=== Cachegrind: Adaptive TailPhi vs RingLinear on Real Dumped Adversarial Chunks ===")
    dump_files = sorted(
        os.path.join(DUMPS, f) for f in os.listdir(DUMPS) if f.endswith(".bin")
    )
    ph_hdr = f"{'Dump':<24} {'Kernel':<11} {'Ir/B':>7} {'D1mr':>9} {'D1mw':>9} {'DLmw':>7} {'Bcm':>9}"
    print(ph_hdr)
    lines.append(ph_hdr)
    for dp in dump_files:
        short = os.path.basename(dp)
        tot_b = dump_total_bytes(dp)
        noop_p = run_cg(["cg_phi", "noop", dp])
        results["phi"][short] = {"total_bytes": tot_b}
        for k in ["ring_192k", "ring_384k", "tp_128k", "tp_256k"]:
            m = sub_metrics(run_cg(["cg_phi", k, dp]), noop_p)
            results["phi"][short][k] = m
            row = (
                f"{short:<24} {k:<11} {m['Ir']/tot_b:7.3f} {m['D1mr']:9d} {m['D1mw']:9d} "
                f"{m['DLmw']:7d} {m['Bcm']:9d}"
            )
            print(row)
            lines.append(row)

    print("\n=== Running Native Wall-Clock Benchmarks ===")
    p_nat = subprocess.run([BIN, "native"] + dump_files, capture_output=True, text=True, check=True)
    print(p_nat.stdout)
    results["native"] = p_nat.stdout
    lines.append("\n" + p_nat.stdout)

    with open(os.path.join(BASE, "cg_probe_results.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.join(BASE, "cg_probe_results.json"), "w") as f:
        json.dump(results, f, indent=2)


if __name__ == "__main__":
    main()
