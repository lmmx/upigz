#!/usr/bin/env python3
"""Wave 4 Peer 6 CP3 driver:
1. objdump instruction / panic / vmovdqu / bzhi / shrx / cmov audit
2. Deterministic Cachegrind delta matrix across all 6 cg_* slices + heldout-stored
   (1024K stream ablation across all 4 arms + 1024K fresh + 256K/64K chunk-size sensitivity)
3. Indicative shuffled paired A/B (11 rounds, round 0 dropped, log-GM + 95% t-CI) across 1/2/4T x fresh/stream
4. Writes structured JSON artifacts under research/w4_hybrid_extinction_m3a/data/
"""

import csv
import json
import math
import os
import re
import subprocess
import sys
from collections import defaultdict

ROOT = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(ROOT, "data")
CG_DIR = os.path.join(DATA, "cachegrind")
os.makedirs(CG_DIR, exist_ok=True)

CORPORA_DIR = os.environ.get("UPIGZ_CORPORA", "/home/antigravity/upigz-w4-corpora")
TARGET_DIR = os.environ.get("CARGO_TARGET_DIR", "/tmp/w4-targets/hybrid-extinction-m3a")
BIN = os.path.join(TARGET_DIR, "release", "w4_hybrid_extinction_m3a")

ALL_ARMS = ["m3a_lin_composed", "m3a_6a_only", "m3a_6b_only", "m3a_6ab"]

CG_SLICES = [
    ("cg_wd-16", "cg_wd-16.json.gz"),
    ("cg_source-8", "cg_source-8.tar.gz"),
    ("cg_binary-8", "cg_binary-8.tar.gz"),
    ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz"),
    ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz"),
    ("cg_heldout-logs-l1-8", "cg_heldout-logs-l1-8.tar.gz"),
    ("heldout-stored", "heldout-stored.gz"),
]

# Valgrind cachegrind line regexes
CG_PATTERNS = {
    "Ir": re.compile(r"I\s+refs:\s+([\d,]+)"),
    "Dr": re.compile(r"D\s+refs:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
    "Dw": re.compile(r"D\s+refs:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
    "D1mr": re.compile(r"D1\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
    "D1mw": re.compile(r"D1\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
    "DLmr": re.compile(r"LLd\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s+rd"),
    "DLmw": re.compile(r"LLd\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s+rd\s+\+\s+([\d,]+)\s+wr"),
    "Bc": re.compile(r"Branches:\s+([\d,]+)"),
    "Bcm": re.compile(r"Mispredicts:\s+([\d,]+)"),
}


def parse_cg(text):
    out = {}
    for k, pat in CG_PATTERNS.items():
        m = pat.search(text)
        if not m:
            raise RuntimeError(f"missing {k} in cachegrind output:\n{text}")
        out[k] = int(m.group(1).replace(",", ""))
    return out


def run_cg(mode, arm, path, chunk_bytes, threads=1, save_name=None):
    cmd = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=yes",
        "--branch-sim=yes",
        "--cachegrind-out-file=/dev/null",
        BIN,
        "cg",
        mode,
        arm,
        path,
        str(chunk_bytes),
        str(threads),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, check=True)
    if save_name:
        with open(os.path.join(CG_DIR, save_name), "w") as f:
            f.write(res.stderr)
    meta = {}
    m = re.search(r"bytes=(\d+)(?: ext_ch=(\d+) tail=(\d+))?", res.stdout)
    if m:
        meta["bytes"] = int(m.group(1))
        if m.group(2) is not None:
            meta["ext_ch"] = int(m.group(2))
            meta["tail"] = int(m.group(3))
    return parse_cg(res.stderr), meta


def delta_cg(arm_vals, base_vals):
    return {k: arm_vals[k] - base_vals[k] for k in CG_PATTERNS}


def run_objdump_audit():
    print("=== Objdump audit ===")
    cmd = ["objdump", "-d", "-C", "--no-show-raw-insn", BIN]
    res = subprocess.run(cmd, capture_output=True, text=True, check=True)
    funcs = []
    cur_name = None
    cur_stats = None
    for line in res.stdout.splitlines():
        m = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if m:
            if cur_name and cur_stats["insns"] >= 40 and "w4_hybrid_extinction_m3a" in cur_name:
                funcs.append((cur_name, cur_stats))
            cur_name = m.group(1)
            cur_stats = {
                "insns": 0,
                "panics": 0,
                "vmovdqu": 0,
                "vpor": 0,
                "bzhi": 0,
                "shrx": 0,
                "cmov": 0,
                "calls": 0,
            }
        elif cur_name and re.match(r"^\s+[0-9a-f]+:\s+", line):
            cur_stats["insns"] += 1
            if "vmovdqu" in line:
                cur_stats["vmovdqu"] += 1
            if "vpor" in line:
                cur_stats["vpor"] += 1
            if "\tbzhi" in line or " bzhi" in line:
                cur_stats["bzhi"] += 1
            if "\tshrx" in line or " shrx" in line:
                cur_stats["shrx"] += 1
            if "cmov" in line:
                cur_stats["cmov"] += 1
            if "\tcall" in line or " call " in line:
                cur_stats["calls"] += 1
                if "panic" in line or "unwrap_failed" in line or "expect_failed" in line or "bounds_check" in line:
                    cur_stats["panics"] += 1
    if cur_name and cur_stats["insns"] >= 40 and "w4_hybrid_extinction_m3a" in cur_name:
        funcs.append((cur_name, cur_stats))
    funcs.sort(key=lambda x: -x[1]["insns"])
    summary_lines = []
    out_list = []
    for name, st in funcs[:60]:
        line = (
            f"{st['insns']:6d} insns | {st['panics']:2d} panics | {st['vmovdqu']:3d} vmovdqu | "
            f"{st['vpor']:2d} vpor | {st['bzhi']:2d} bzhi | {st['shrx']:2d} shrx | "
            f"{st['cmov']:2d} cmov | {name}"
        )
        summary_lines.append(line)
        out_list.append({"name": name, **st})
        if any(k in name for k in ["body_tokens", "body_direct_u8", "replay_prefix_bce", "window_is_concrete", "run_inner"]):
            print("  " + line)
    with open(os.path.join(DATA, "objdump_summary.txt"), "w") as f:
        f.write("\n".join(summary_lines) + "\n")
    with open(os.path.join(DATA, "objdump_stats.json"), "w") as f:
        json.dump(out_list, f, indent=2)


def run_cachegrind_matrix():
    print("\n=== Cachegrind matrix (1024K stream x 7 slices x 4 arms) ===")
    results = {"stream_1m": {}, "fresh_1m": {}, "sensitivity": {}}
    none_cache = {}

    for sname, fname in CG_SLICES:
        path = os.path.join(CORPORA_DIR, fname)
        none_vals, _ = run_cg("none", "m3a_lin_composed", path, 1048576, 1, f"{sname}_none.stderr")
        none_cache[sname] = none_vals
        results["stream_1m"][sname] = {"none": none_vals, "arms": {}}
        base_ir = None
        for arm in ALL_ARMS:
            vals, meta = run_cg("stream", arm, path, 1048576, 1, f"{sname}_stream_1m_{arm}.stderr")
            d = delta_cg(vals, none_vals)
            d["meta"] = meta
            results["stream_1m"][sname]["arms"][arm] = d
            if arm == "m3a_lin_composed":
                base_ir = d["Ir"]
            pct = 100.0 * (d["Ir"] - base_ir) / base_ir if base_ir else 0.0
            print(
                f"  stream 1M {sname:20} {arm:17} Ir={d['Ir']:>11,} ({pct:+6.2f}%) "
                f"D1mr={d['D1mr']:>9,} DLmr={d['DLmr']:>7,} DLmw={d['DLmw']:>7,} Bcm={d['Bcm']:>9,} "
                f"tail={meta.get('tail',0):>9,}"
            )

    print("\n=== Cachegrind fresh 1M (4 key slices x 4 arms) ===")
    for sname, fname in [
        ("cg_wd-16", "cg_wd-16.json.gz"),
        ("cg_binary-8", "cg_binary-8.tar.gz"),
        ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz"),
        ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz"),
    ]:
        path = os.path.join(CORPORA_DIR, fname)
        none_vals = none_cache[sname]
        results["fresh_1m"][sname] = {"arms": {}}
        base_ir = None
        for arm in ALL_ARMS:
            vals, meta = run_cg("fresh", arm, path, 1048576, 1, f"{sname}_fresh_1m_{arm}.stderr")
            d = delta_cg(vals, none_vals)
            d["meta"] = meta
            results["fresh_1m"][sname]["arms"][arm] = d
            if arm == "m3a_lin_composed":
                base_ir = d["Ir"]
            pct = 100.0 * (d["Ir"] - base_ir) / base_ir if base_ir else 0.0
            print(
                f"  fresh  1M {sname:20} {arm:17} Ir={d['Ir']:>11,} ({pct:+6.2f}%) "
                f"D1mr={d['D1mr']:>9,} DLmr={d['DLmr']:>7,} DLmw={d['DLmw']:>7,} Bcm={d['Bcm']:>9,}"
            )

    print("\n=== Chunk-size sensitivity (stream, 64K & 256K, m3a_lin_composed vs m3a_6ab) ===")
    for cb in [64 * 1024, 256 * 1024]:
        cb_key = f"{cb // 1024}K"
        results["sensitivity"][cb_key] = {}
        for sname, fname in [
            ("cg_wd-16", "cg_wd-16.json.gz"),
            ("cg_binary-8", "cg_binary-8.tar.gz"),
            ("cg_heldout-docs-8", "cg_heldout-docs-8.tar.gz"),
            ("cg_heldout-elf-l9-8", "cg_heldout-elf-l9-8.tar.gz"),
        ]:
            path = os.path.join(CORPORA_DIR, fname)
            none_vals = none_cache[sname]
            results["sensitivity"][cb_key][sname] = {}
            base_ir = None
            for arm in ["m3a_lin_composed", "m3a_6ab"]:
                vals, meta = run_cg("stream", arm, path, cb, 1, f"{sname}_stream_{cb_key}_{arm}.stderr")
                d = delta_cg(vals, none_vals)
                d["meta"] = meta
                results["sensitivity"][cb_key][sname][arm] = d
                if arm == "m3a_lin_composed":
                    base_ir = d["Ir"]
                pct = 100.0 * (d["Ir"] - base_ir) / base_ir if base_ir else 0.0
                print(
                    f"  stream {cb_key:4} {sname:20} {arm:17} Ir={d['Ir']:>11,} ({pct:+6.2f}%) "
                    f"Bcm={d['Bcm']:>9,} tail={meta.get('tail',0):>9,}"
                )

    with open(os.path.join(DATA, "cachegrind.json"), "w") as f:
        json.dump(results, f, indent=2)


# Two-sided 95% Student's t critical value for df=10 (11 rounds, round 0 dropped)
T95_DF = {5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179}


def log_gm_ci(ratios):
    n = len(ratios)
    logs = [math.log(r) for r in ratios]
    mean = sum(logs) / n
    var = sum((x - mean) ** 2 for x in logs) / max(n - 1, 1)
    se = math.sqrt(var / n)
    tcrit = T95_DF.get(n - 1, 2.228)
    return math.exp(mean), math.exp(mean - tcrit * se), math.exp(mean + tcrit * se)


def run_indicative_ab(rounds=11):
    print(f"\n=== Indicative shuffled paired A/B ({rounds} rounds, round 0 dropped) ===")
    res = subprocess.run([BIN, "bench", CORPORA_DIR, str(rounds)], capture_output=True, text=True, check=True)
    csv_path = os.path.join(DATA, "bench_ab.csv")
    with open(csv_path, "w") as f:
        f.write(res.stdout)

    rows = list(csv.DictReader(res.stdout.splitlines()))
    grouped = defaultdict(lambda: defaultdict(dict))
    out_bytes = {}
    for r in rows:
        rd = int(r["round"])
        if rd == 0:
            continue
        key = (r["mode"], r["corpus"], int(r["threads"]))
        grouped[key][rd][r["arm"]] = float(r["dec_ms"])
        out_bytes[key] = int(r["out_bytes"])

    summary = {}
    for key in sorted(grouped.keys()):
        mode, corpus, t = key
        nb = out_bytes[key]
        arm_gbs = {}
        for arm in ALL_ARMS:
            ms_vals = [grouped[key][rd][arm] for rd in sorted(grouped[key])]
            gm_ms = math.exp(sum(math.log(x) for x in ms_vals) / len(ms_vals))
            arm_gbs[arm] = (nb / 1e9) / (gm_ms / 1e3)
        ratios = {}
        for arm in ["m3a_6a_only", "m3a_6b_only", "m3a_6ab"]:
            rs = [grouped[key][rd][arm] / grouped[key][rd]["m3a_lin_composed"] for rd in sorted(grouped[key])]
            gm, lo, hi = log_gm_ci(rs)
            ratios[arm] = {"ratio": gm, "ci_lo": lo, "ci_hi": hi}
        sk = f"{mode}/{corpus}/t{t}"
        summary[sk] = {"gbs": arm_gbs, "ratio_vs_base": ratios}
        r6 = ratios["m3a_6ab"]
        print(
            f"  {mode:6} {corpus:16} t={t}  base={arm_gbs['m3a_lin_composed']:.3f} "
            f"6A={arm_gbs['m3a_6a_only']:.3f} 6B={arm_gbs['m3a_6b_only']:.3f} "
            f"6AB={arm_gbs['m3a_6ab']:.3f} GB/s  6AB/base={r6['ratio']:.4f} [{r6['ci_lo']:.4f}, {r6['ci_hi']:.4f}]"
        )
    with open(os.path.join(DATA, "bench_summary.json"), "w") as f:
        json.dump(summary, f, indent=2)


if __name__ == "__main__":
    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    if mode in ("all", "objdump"):
        run_objdump_audit()
    if mode in ("all", "cg"):
        run_cachegrind_matrix()
    if mode in ("all", "ab"):
        run_indicative_ab(11)
