#!/usr/bin/env python3
"""Run isolated Cachegrind (exact CFAR v2 geometry) on Probe 1 and Probe 4 and parse totals."""
import json
import re
import subprocess
from pathlib import Path

DIR = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling")
PROBES = DIR / "probes/target/release"
CG_CMD = [
    "valgrind", "--tool=cachegrind",
    "--cache-sim=yes", "--branch-sim=yes",
    "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
    "--cachegrind-out-file=/dev/null",
]

def run_cg(cmd):
    p = subprocess.run(CG_CMD + cmd, capture_output=True, text=True, check=True)
    txt = p.stderr
    def get(pat):
        m = re.search(pat, txt)
        return int(m.group(1).replace(",", "")) if m else -1
    # Parse D refs (rd + wr), D1 misses (rd + wr), LLd misses (rd + wr), Branches, Mispredicts
    ir = get(r"I refs:\s+([\d,]+)")
    m_d = re.search(r"D refs:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", txt)
    dr, dw = (int(m_d.group(1).replace(",", "")), int(m_d.group(2).replace(",", ""))) if m_d else (-1, -1)
    m_d1 = re.search(r"D1\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", txt)
    d1mr, d1mw = (int(m_d1.group(1).replace(",", "")), int(m_d1.group(2).replace(",", ""))) if m_d1 else (-1, -1)
    m_ll = re.search(r"LLd\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\)", txt)
    dlmr, dlmw = (int(m_ll.group(1).replace(",", "")), int(m_ll.group(2).replace(",", ""))) if m_ll else (-1, -1)
    m_b = re.search(r"Branches:\s+[\d,]+\s+\(\s*([\d,]+)\s+cond", txt)
    bc = int(m_b.group(1).replace(",", "")) if m_b else -1
    m_bm = re.search(r"Mispredicts:\s+[\d,]+\s+\(\s*([\d,]+)\s+cond", txt)
    bcm = int(m_bm.group(1).replace(",", "")) if m_bm else -1
    return {"Ir": ir, "Dr": dr, "Dw": dw, "D1mr": d1mr, "D1mw": d1mw, "DLmr": dlmr, "DLmw": dlmw, "Bc": bc, "Bcm": bcm}

def sub(a, b):
    return {k: a[k] - b[k] for k in a}

results = {"probe1": {}, "probe4": {}}

print("=== PROBE 1: PAL_COLL REGISTER-PRESSURE CACHEGRIND AUDIT ===")
p1_bin = str(PROBES / "probe1_pal_coll")
variants = [
    "w5_crc_base", "w5_crc_pal_exit",
    "w5_nocrc_base", "w5_nocrc_l983_base", "w5_nocrc_pal_exit", "w5_nocrc_pal_inline",
    "clean_slice_base", "clean_slice_pal_exit",
]
for cname, path, raw in [
    ("cg_wd-16", "/home/antigravity/upigz-perf-corpora/cg_wd-16.json.gz", 16_706_190),
    ("cg_binary-8", "/home/antigravity/upigz-perf-corpora/cg_binary-8.tar.gz", 8_388_608),
]:
    noop = run_cg([p1_bin, "noop", path])
    results["probe1"][cname] = {"raw_bytes": raw, "noop": noop, "variants": {}}
    print(f"\n--- {cname} (raw={raw:,}) ---")
    print(f"{'Variant':<22} | {'Ir':>11} {'Ir/B':>6} | {'Dr':>10} {'Dw':>10} | {'D1mr':>8} {'D1mw':>8} | {'Bcm':>9}")
    for v in variants:
        r = sub(run_cg([p1_bin, v, path]), noop)
        results["probe1"][cname]["variants"][v] = r
        print(f"{v:<22} | {r['Ir']:>11,d} {r['Ir']/raw:>6.3f} | {r['Dr']:>10,d} {r['Dw']:>10,d} | {r['D1mr']:>8,d} {r['D1mw']:>8,d} | {r['Bcm']:>9,d}")

print("\n=== PROBE 4: DIOP-IBP SHIFT & COPY_WITHIN CACHEGRIND AUDIT (8 MiB) ===")
p4_bin = str(PROBES / "probe4_diop")
noop4 = run_cg([p4_bin, "noop"])
n4 = 8 * 1024 * 1024
p4_cases = [
    "copy_left_10pct", "copy_right_10pct", "copy_right_50pct", "copy_right_16B",
    "lut256_left_10pct", "lut256_right_10pct", "lut256_right_16B",
    "lut256_split_left", "lut256_scratch_16B",
    "tier16_left_10pct", "tier16_right_10pct", "tier16_right_16B",
]
print(f"{'Case':<22} | {'Ir':>11} {'Ir/B':>6} | {'Dr/B':>6} {'Dw/B':>6} | {'D1mr':>8} {'D1mw':>8} {'DLmr':>8} {'DLmw':>8} | {'Bcm':>9}")
for c in p4_cases:
    r = sub(run_cg([p4_bin, c]), noop4)
    results["probe4"][c] = r
    print(f"{c:<22} | {r['Ir']:>11,d} {r['Ir']/n4:>6.3f} | {r['Dr']/n4:>6.3f} {r['Dw']/n4:>6.3f} | {r['D1mr']:>8,d} {r['D1mw']:>8,d} {r['DLmr']:>8,d} {r['DLmw']:>8,d} | {r['Bcm']:>9,d}")

(DIR / "probe_cg_results.json").write_text(json.dumps(results, indent=2) + "\n")
print(f"\nSaved {DIR / 'probe_cg_results.json'}")
