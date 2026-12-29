#!/usr/bin/env python3
"""Targeted VM diagnostics resolving CP5b misses and testing quarter-chunk tails:
  Exp A: Cold-subprocess paired A/B (cures glibc M_MMAP_THRESHOLD in-process caching, Miss 5).
  Exp B: Valgrind Cachegrind cg_annotate Bcm breakdown on cg_binary-8 (Miss 3).
  Exp C: Quarter-chunk tail diagnostic (wd-64 t=4/10/20, binary t=4/10) + FAULT-2 bgzf-256 timing.

Note: Cloud VM timings are 4-vCPU Xeon diagnostics only, never bare-metal i9-10900K evidence.
"""

import json
import math
import os
import re
import statistics as st
import subprocess
import sys
import tempfile

BIN = "/home/antigravity/wt/fopo-target/release/upigz_fresh_pay_once"
CORPORA = "/home/antigravity/upigz-corpora"
DATA_DIR = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data"
)

# Student-t 97.5% two-sided critical values for df = 1..30 (and large df fallback)
T975 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145,
    15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093, 20: 2.086, 21: 2.080,
    22: 2.074, 23: 2.069, 24: 2.064, 25: 2.060, 26: 2.056, 27: 2.052, 28: 2.048,
    29: 2.045, 30: 2.042, 39: 2.023,
}


def t_crit(df):
    if df in T975:
        return T975[df]
    return 1.96 + 2.4 / max(df, 1)


def run_single(arm, path, threads, cb, timeout=60):
    p = subprocess.run(
        [BIN, "single", arm, "fresh", path, str(threads), str(cb)],
        capture_output=True,
        text=True,
        check=True,
        timeout=timeout,
    )
    return json.loads(p.stdout.strip())


def paired_ratio_ci(cand_vals, ctrl_vals):
    logs = [math.log(c / b) for c, b in zip(cand_vals, ctrl_vals)]
    n = len(logs)
    m = st.mean(logs)
    s = st.stdev(logs) if n > 1 else 0.0
    hw = t_crit(n - 1) * s / math.sqrt(n) if n > 1 else 0.0
    return {
        "n": n,
        "geomean_ratio": round(math.exp(m), 4),
        "ci95_lo": round(math.exp(m - hw), 4),
        "ci95_hi": round(math.exp(m + hw), 4),
        "cand_med": round(st.median(cand_vals), 3),
        "ctrl_med": round(st.median(ctrl_vals), 3),
        "cand_mean": round(st.mean(cand_vals), 3),
        "ctrl_mean": round(st.mean(ctrl_vals), 3),
    }


def pct(vals, p):
    sv = sorted(vals)
    return sv[min(len(sv) - 1, max(0, int(p * len(sv))))]


def exp_a_cold_paired(n_rounds=20):
    print(f"=== Exp A: Cold-subprocess paired A/B ({n_rounds} rounds each) ===")
    pairs = [
        ("wd-64_t2_vs_w3_cold", "wd-64.json.gz", 2, 1048576, "w3_m3a_lin_composed"),
        ("wd-64_t2_vs_w5_s2t_cold", "wd-64.json.gz", 2, 1048576, "w5_split_direct_2t"),
        ("wd-64_t4_vs_w3_cold", "wd-64.json.gz", 4, 1048576, "w3_m3a_lin_composed"),
        ("wd-256_t4_vs_w3_cold", "wd-256.json.gz", 4, 1048576, "w3_m3a_lin_composed"),
        ("binary_t4_vs_w3_cold", "binary.tar.gz", 4, 262144, "w3_m3a_lin_composed"),
    ]
    results = []
    for label, fname, t, cb, ctrl_arm in pairs:
        path = os.path.join(CORPORA, fname)
        cand_rows, ctrl_rows = [], []
        for r in range(n_rounds):
            if r % 2 == 0:
                cr = run_single("pay_once_fresh", path, t, cb)
                br = run_single(ctrl_arm, path, t, cb)
            else:
                br = run_single(ctrl_arm, path, t, cb)
                cr = run_single("pay_once_fresh", path, t, cb)
            assert cr["fnv"] == br["fnv"] and cr["out_bytes"] == br["out_bytes"], (
                f"Parity mismatch in {label} round {r}"
            )
            cand_rows.append(cr)
            ctrl_rows.append(br)

        res = {
            "label": label,
            "corpus": fname,
            "threads": t,
            "chunk_bytes": cb,
            "cand_arm": "pay_once_fresh",
            "ctrl_arm": ctrl_arm,
            "rounds": n_rounds,
            "call_ms": paired_ratio_ci(
                [x["call_ms"] for x in cand_rows], [x["call_ms"] for x in ctrl_rows]
            ),
            "drop_ms": paired_ratio_ci(
                [x["drop_ms"] for x in cand_rows], [x["drop_ms"] for x in ctrl_rows]
            ),
            "drop_inc_ms": paired_ratio_ci(
                [x["drop_inc_ms"] for x in cand_rows], [x["drop_inc_ms"] for x in ctrl_rows]
            ),
            "minflt_p50_cand": int(pct([x["call_minflt"] for x in cand_rows], 0.5)),
            "minflt_p50_ctrl": int(pct([x["call_minflt"] for x in ctrl_rows], 0.5)),
            "hwm_mib_p50_cand": round(pct([x["hwm_after_call_kib"] for x in cand_rows], 0.5) / 1024.0, 2),
            "hwm_mib_p50_ctrl": round(pct([x["hwm_after_call_kib"] for x in ctrl_rows], 0.5) / 1024.0, 2),
            "po_eff_cb": cand_rows[0].get("po_eff_cb"),
            "po_chunks_kept": cand_rows[0].get("po_chunks_kept"),
            "po_spills": max(x.get("po_spills", 0) for x in cand_rows),
        }
        print(
            f"  {label:26s} call={res['call_ms']['geomean_ratio']:.4f} "
            f"[{res['call_ms']['ci95_lo']:.4f},{res['call_ms']['ci95_hi']:.4f}] "
            f"({res['call_ms']['cand_med']:.2f}/{res['call_ms']['ctrl_med']:.2f}ms) "
            f"drop_inc={res['drop_inc_ms']['geomean_ratio']:.4f} "
            f"mf={res['minflt_p50_cand']}/{res['minflt_p50_ctrl']} "
            f"hwm={res['hwm_mib_p50_cand']}/{res['hwm_mib_p50_ctrl']}MiB"
        )
        results.append(res)
    return results


def parse_cg_summary(stderr_text):
    out = {}
    for line in stderr_text.splitlines():
        m = re.match(r"==\d+==\s+([A-Za-z0-9 ]+):\s+([0-9,]+)", line)
        if m:
            k = m.group(1).strip()
            v = int(m.group(2).replace(",", ""))
            if k in ("I refs", "D refs", "D rd", "D wr", "LL refs", "LL misses", "Branches", "Mispredicts", "Bcm", "I1 misses", "D1 misses"):
                out[k] = v
    return out


def parse_cg_annotate_exclusive(cg_out_file, top_n=20):
    """Parse exclusive per-function Ir/Dw/Bcm from `cg_annotate --auto=no --show=Ir,Dw,Bcm`.
    Valgrind's `cg_annotate` prints exclusive (self) counts per symbol in a single table
    under `file:function` right after `PROGRAM TOTALS`; stopping at any subsequent blank
    block or source listing guarantees zero caller+callee double counting.
    """
    p = subprocess.run(
        ["cg_annotate", "--auto=no", "--sort=Bcm", "--threshold=0.01", "--show=Ir,Dw,Bcm", cg_out_file],
        capture_output=True,
        text=True,
        check=True,
    )
    rows = []
    buckets = {
        "finder": {"ir": 0, "dw": 0, "bcm": 0},
        "decode_or_replay": {"ir": 0, "dw": 0, "bcm": 0},
        "memcpy_or_other": {"ir": 0, "dw": 0, "bcm": 0},
    }
    program_totals = None
    in_table = False
    seen_header = False
    total_ir_parsed = 0
    total_dw_parsed = 0
    total_bcm_parsed = 0
    for line in p.stdout.splitlines():
        if "PROGRAM TOTALS" in line:
            parts = line.split()
            if len(parts) >= 6:
                try:
                    program_totals = {
                        "Ir": int(parts[0].replace(",", "")),
                        "Dw": int(parts[2].replace(",", "")),
                        "Bcm": int(parts[4].replace(",", "")),
                    }
                except ValueError:
                    pass
            continue
        if "-- Function:file summary" in line:
            in_table = True
            continue
        if not in_table:
            continue
        if "function:file" in line:
            seen_header = True
            continue
        if not seen_header:
            continue
        if "User-annotated source" in line or "Auto-annotated source" in line:
            break
        # Exact exclusive per-function total lines start with `> `
        if not line.startswith(">"):
            continue
        m = re.match(
            r"^>\s*([0-9,]+)\s+\([^)]+\)\s+([0-9,]+)\s+\([^)]+\)\s+([0-9,]+)\s+\([^)]+\)\s+(.+)$",
            line,
        )
        if not m:
            continue
        ir = int(m.group(1).replace(",", ""))
        dw = int(m.group(2).replace(",", ""))
        bcm = int(m.group(3).replace(",", ""))
        sym = m.group(4).strip().rstrip(":")
        total_ir_parsed += ir
        total_dw_parsed += dw
        total_bcm_parsed += bcm
        if len(rows) < top_n:
            rows.append({"ir": ir, "dw": dw, "bcm": bcm, "sym": sym})
        sl = sym.lower()
        if any(
            k in sl
            for k in (
                "finder",
                "find_block",
                "find_chunk",
                "lut_find",
                "header_ok",
                "probe_header",
                "precode_complete",
                "find_stored",
                "scan_next_member",
                "scan_member_spans",
            )
        ):
            bk = "finder"
        elif any(
            k in sl
            for k in (
                "pay_once",
                "m3a",
                "token",
                "replay",
                "decode",
                "crc",
                "phi",
                "direct",
                "huff",
                "resolve",
                "copy_match",
                "copy_window",
            )
        ):
            bk = "decode_or_replay"
        else:
            bk = "memcpy_or_other"
        buckets[bk]["ir"] += ir
        buckets[bk]["dw"] += dw
        buckets[bk]["bcm"] += bcm
    return {
        "program_totals": program_totals,
        "parsed_sum": {"Ir": total_ir_parsed, "Dw": total_dw_parsed, "Bcm": total_bcm_parsed},
        "buckets": buckets,
        "top20": rows,
    }


def exp_b_cg_bcm():
    print("=== Exp B: Cachegrind cg_binary-8 exclusive Bcm attribution (t=4, cb=1MiB & cb=256KiB) ===")
    path = os.path.join(CORPORA, "cg_binary-8.tar.gz")
    out = {}
    with tempfile.TemporaryDirectory() as td:
        for cb in (1048576, 262144):
            cb_key = f"cb_{cb // 1024}k"
            raw_res = {}
            for arm in ("none", "w3_m3a_lin_composed", "pay_once_fresh"):
                cg_file = os.path.join(td, f"{cb_key}_{arm}.cg")
                cmd = [
                    "valgrind",
                    "--tool=cachegrind",
                    "--fair-sched=yes",
                    "--cache-sim=yes",
                    "--branch-sim=yes",
                    "--LL=20971520,20,64",
                    f"--cachegrind-out-file={cg_file}",
                    BIN,
                    "cg",
                    arm,
                    "fresh",
                    path,
                    "4",
                    str(cb),
                ]
                p = subprocess.run(cmd, capture_output=True, text=True, check=True, timeout=180)
                summary = parse_cg_summary(p.stderr)
                ann = parse_cg_annotate_exclusive(cg_file, top_n=20)
                raw_res[arm] = {"summary": summary, **ann}
                pt = ann["program_totals"] or {}
                ps = ann["parsed_sum"]
                ok = (not pt) or (ps["Ir"] <= pt["Ir"] and ps["Bcm"] <= pt["Bcm"])
                print(
                    f"  {cb_key} {arm:20s} Ir={summary.get('I refs')} "
                    f"Dw={summary.get('D wr')} Bcm={summary.get('Mispredicts')} "
                    f"LLm={summary.get('LL misses')} parsed_ok={ok}"
                )
            base_s = raw_res["none"]["summary"]
            net = {}
            for arm in ("w3_m3a_lin_composed", "pay_once_fresh"):
                s = raw_res[arm]["summary"]
                net[arm] = {
                    k: max(0, s[k] - base_s.get(k, 0))
                    for k in ("I refs", "D refs", "D wr", "LL refs", "LL misses", "Branches", "Mispredicts")
                    if k in s
                }
                print(
                    f"  {cb_key} NET {arm:16s} Ir={net[arm]['I refs']} "
                    f"Dw={raw_res[arm]['program_totals']['Dw'] - raw_res['none']['program_totals']['Dw']} "
                    f"Bcm={net[arm]['Mispredicts']} "
                    f"LLm={net[arm]['LL misses']} buckets_bcm={ {bk: v['bcm'] for bk, v in raw_res[arm]['buckets'].items()} }"
                )
            out[cb_key] = {"chunk_bytes": cb, "net_minus_none": net, "raw": raw_res}
    return out


def exp_c_quarter_chunks_and_bgzf():
    print("=== Exp C: Quarter-chunk tail diagnostic + FAULT-2 bgzf-256 timing ===")
    specs = [
        ("wd-64_t4", "wd-64.json.gz", 4, 40, [
            ("w3_1m", "w3_m3a_lin_composed", 1048576),
            ("w3_256k", "w3_m3a_lin_composed", 262144),
            ("pay_once_1m", "pay_once_fresh", 1048576),
        ]),
        ("wd-64_t10", "wd-64.json.gz", 10, 40, [
            ("w3_1m", "w3_m3a_lin_composed", 1048576),
            ("w3_256k", "w3_m3a_lin_composed", 262144),
            ("pay_once_1m", "pay_once_fresh", 1048576),
        ]),
        ("wd-64_t20", "wd-64.json.gz", 20, 20, [
            ("w3_1m", "w3_m3a_lin_composed", 1048576),
            ("w3_256k", "w3_m3a_lin_composed", 262144),
            ("pay_once_1m", "pay_once_fresh", 1048576),
        ]),
        ("binary_t4", "binary.tar.gz", 4, 40, [
            ("w3_256k", "w3_m3a_lin_composed", 262144),
            ("w3_64k", "w3_m3a_lin_composed", 65536),
            ("pay_once_256k", "pay_once_fresh", 262144),
        ]),
        ("binary_t10", "binary.tar.gz", 10, 40, [
            ("w3_256k", "w3_m3a_lin_composed", 262144),
            ("w3_64k", "w3_m3a_lin_composed", 65536),
            ("pay_once_256k", "pay_once_fresh", 262144),
        ]),
    ]
    cells = []
    for label, fname, t, n_rounds, arms in specs:
        path = os.path.join(CORPORA, fname)
        samples = {a[0]: [] for a in arms}
        for r in range(n_rounds):
            # Rotate start index for round-order balance
            rot = r % len(arms)
            order = arms[rot:] + arms[:rot]
            ref_fnv = None
            for alabel, arm_name, cb in order:
                row = run_single(arm_name, path, t, cb)
                if ref_fnv is None:
                    ref_fnv = row["fnv"]
                else:
                    assert row["fnv"] == ref_fnv, f"FNV mismatch in {label} {alabel}"
                samples[alabel].append(row)

        arm_stats = {}
        for alabel, _, cb in arms:
            L = samples[alabel]
            call = [x["call_ms"] for x in L]
            dr = [x["drop_ms"] for x in L]
            di = [x["drop_inc_ms"] for x in L]
            mf = [x["call_minflt"] for x in L]
            hwm = [x["hwm_after_call_kib"] / 1024.0 for x in L]
            p50 = pct(call, 0.50)
            p95 = pct(call, 0.95)
            d = {
                "cb": cb,
                "n": len(L),
                "call_ms_mean": round(st.mean(call), 3),
                "call_ms_p5": round(pct(call, 0.05), 3),
                "call_ms_p50": round(p50, 3),
                "call_ms_p95": round(p95, 3),
                "call_ms_max": round(max(call), 3),
                "tail_p95_over_p50_minus1": round(p95 / p50 - 1.0, 4),
                "drop_ms_mean": round(st.mean(dr), 3),
                "drop_inc_ms_mean": round(st.mean(di), 3),
                "minflt_p50": int(pct(mf, 0.50)),
                "hwm_mib_p50": round(pct(hwm, 0.50), 2),
                "po_eff_cb": L[0].get("po_eff_cb"),
                "po_chunks_kept": L[0].get("po_chunks_kept"),
                "po_spills": max(x.get("po_spills", 0) for x in L),
            }
            arm_stats[alabel] = d
            print(
                f"  {label:11s} {alabel:14s} mean={d['call_ms_mean']:6.2f} p50={d['call_ms_p50']:6.2f} "
                f"p95={d['call_ms_p95']:6.2f} tail={d['tail_p95_over_p50_minus1']*100:5.1f}% "
                f"dinc={d['drop_inc_ms_mean']:6.2f} mf={d['minflt_p50']:6d} hwm={d['hwm_mib_p50']:6.2f}MiB"
                + (f" eff_cb={d['po_eff_cb']} chunks={d['po_chunks_kept']}" if d["po_eff_cb"] else "")
            )
        cells.append({"label": label, "corpus": fname, "threads": t, "rounds": n_rounds, "arms": arm_stats})

    # FAULT-2 bgzf-256 single-block BGZF check using limits.py logic
    bgzf_check = {}
    with tempfile.TemporaryDirectory() as td:
        gen_cmd = [
            "python3", "-c",
            f"""
import gzip, struct, zlib
text = gzip.open('{CORPORA}/wd-64.json.gz').read()
def member(d):
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    b = c.compress(d) + c.flush()
    head = b'\\x1f\\x8b\\x08\\x04\\0\\0\\0\\0\\0\\xff\\x06\\0BC\\x02\\0' + struct.pack('<H', len(b) + 25)
    return head + b + struct.pack('<II', zlib.crc32(d), len(d))
parts = [text[i:i+65280] for i in range(0, 256*65280, 65280)]
data = b''.join(member(p) for p in parts) + member(b'')
open('{td}/bgzf-256.gz', 'wb').write(data)
print(len(data), 256*65280)
""",
        ]
        gen = subprocess.run(gen_cmd, capture_output=True, text=True, check=True)
        gz_len, raw_len = map(int, gen.stdout.strip().split())
        bgzf_path = os.path.join(td, "bgzf-256.gz")
        bgzf_check = {"gz_bytes": gz_len, "raw_bytes": raw_len, "members": 257, "threads": 4, "chunk_bytes": 1048576, "arms": {}}
        for arm in ("pay_once_fresh", "w5_direct_1t", "w3_m3a_lin_composed"):
            try:
                r = run_single(arm, bgzf_path, 4, 1048576, timeout=30)
                bgzf_check["arms"][arm] = {
                    "call_ms": r["call_ms"],
                    "drop_ms": r["drop_ms"],
                    "drop_inc_ms": r["drop_inc_ms"],
                    "minflt": r["call_minflt"],
                    "hwm_mib": round(r["hwm_after_call_kib"] / 1024.0, 2),
                    "out_bytes": r["out_bytes"],
                    "fnv": r["fnv"],
                    "po_path": r.get("po_path"),
                    "po_members": r.get("po_members"),
                }
                print(f"  bgzf-256 {arm:22s} call={r['call_ms']:.2f}ms mf={r['call_minflt']} path={r.get('po_path')}")
            except subprocess.TimeoutExpired:
                bgzf_check["arms"][arm] = {"timeout_s": 30}
                print(f"  bgzf-256 {arm:22s} TIMEOUT (>30s)")
    return {"note": "Cloud VM 4-vCPU Xeon 8581C diagnostic only; NOT i9-10900K evidence.", "cells": cells, "fault_2_bgzf_256": bgzf_check}


def main():
    which = set(sys.argv[1:]) or {"A", "B", "C"}
    miss_path = os.path.join(DATA_DIR, "miss_resolution_diag.json")
    tail_path = os.path.join(DATA_DIR, "quarter_chunk_tail_diag.json")
    miss_data = json.load(open(miss_path)) if os.path.exists(miss_path) else {}
    if "A" in which:
        miss_data["exp_a_cold_paired_ab"] = exp_a_cold_paired(20)
    if "B" in which:
        miss_data["exp_b_cg_binary8_bcm"] = exp_b_cg_bcm()
    if "A" in which or "B" in which:
        with open(miss_path, "w") as f:
            json.dump(miss_data, f, indent=2)
        print(f"Wrote {miss_path}")
    if "C" in which:
        tail_data = exp_c_quarter_chunks_and_bgzf()
        with open(tail_path, "w") as f:
            json.dump(tail_data, f, indent=2)
        print(f"Wrote {tail_path}")


if __name__ == "__main__":
    main()
