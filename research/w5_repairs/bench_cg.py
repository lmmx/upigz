#!/usr/bin/env python3
"""Deterministic Valgrind Cachegrind runner with i9-10900K cache geometry.

Reads UPIGZ_CORPORA and CARGO_TARGET_DIR from environment (no hardcoded user paths).
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

CG_FLAGS = [
    "--tool=cachegrind",
    "--I1=32768,8,64",
    "--D1=32768,8,64",
    "--LL=20971520,20,64",
    "--cache-sim=yes",
    "--branch-sim=yes",
]

METRICS = ["Ir", "Dr", "Dw", "I1mr", "D1mr", "D1mw", "ILmr", "DLmr", "DLmw", "Bc", "Bcm"]

def parse_cg_out(path: Path) -> dict[str, int]:
    events: list[str] = []
    summary: dict[str, int] = {}
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("events:"):
                events = line.split(":", 1)[1].strip().split()
            elif line.startswith("summary:"):
                vals = [int(x) for x in line.split(":", 1)[1].strip().split()]
                summary = dict(zip(events, vals))
                break
    return {k: summary.get(k, 0) for k in METRICS}

def run_cg(binary: Path, args: list[str], env: dict[str, str]) -> dict[str, int]:
    with tempfile.NamedTemporaryFile(suffix=".cgout", delete=False) as tf:
        out_path = Path(tf.name)
    try:
        cmd = ["valgrind", *CG_FLAGS, f"--cachegrind-out-file={out_path}", str(binary), *args]
        proc = subprocess.run(cmd, env=env, capture_output=True, text=True, check=True)
        res = parse_cg_out(out_path)
        res["stdout"] = proc.stdout.strip()
        return res
    finally:
        out_path.unlink(missing_ok=True)

def delta(a: dict[str, int], b: dict[str, int]) -> dict[str, int]:
    return {k: a[k] - b[k] for k in METRICS}

def main() -> None:
    if len(sys.argv) < 3:
        print("usage: bench_cg.py <cp1|cp3> <out_json>", file=sys.stderr)
        sys.exit(2)
    mode = sys.argv[1]
    out_json = Path(sys.argv[2])
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    corpora_dir = Path(os.environ["UPIGZ_CORPORA"])
    binary = target_dir / "release" / "upigz_w5_repairs"
    manifest = json.loads((corpora_dir / "MANIFEST.json").read_text())
    env = os.environ.copy()

    def raw_bytes(fname: str) -> int:
        for group in ("corpora", "cg_slices"):
            for _k, v in manifest[group].items():
                if v["file"] == fname:
                    return int(v["raw_bytes"])
        raise KeyError(fname)

    results: dict = {"geometry": "I1=32768,8,64 D1=32768,8,64 LL=20971520,20,64", "runs": {}}

    if mode == "cp1":
        probes = [
            ("match_d1_len16", 40_000),
            ("match_d1_len258", 10_000),
            ("match_d4_len64", 40_000),
            ("match_d16_len64", 40_000),
            ("match_d1000_len16", 40_000),
            ("match_d1000_len258", 10_000),
        ]
        probe_res = {}
        for pname, matches in probes:
            base_none = run_cg(binary, ["probe-base", pname, "none"], env)
            p_direct = delta(run_cg(binary, ["probe-base", pname, "direct"], env), base_none)
            p1 = delta(run_cg(binary, ["probe-base", pname, "p1"], env), base_none)
            p12 = delta(run_cg(binary, ["probe-base", pname, "p2"], env), base_none)
            p2 = {k: p12[k] - p1[k] for k in METRICS}
            probe_res[pname] = {
                "matches": matches,
                "direct_ir_per_match": round(p_direct["Ir"] / matches, 2),
                "p1_ir_per_match": round(p1["Ir"] / matches, 2),
                "p2_ir_per_match": round(p2["Ir"] / matches, 2),
                "p2_bcm_per_match": round(p2["Bcm"] / matches, 4),
                "raw": {"direct": p_direct, "p1": p1, "p2": p2},
            }
            print(f"[CP1 probe] {pname}: direct={probe_res[pname]['direct_ir_per_match']} "
                  f"p1={probe_res[pname]['p1_ir_per_match']} p2={probe_res[pname]['p2_ir_per_match']} Ir/match", flush=True)
        results["runs"]["defect1_probes"] = probe_res

        defect2_files = [
            ("heldout-stored.gz", 1048576),
            ("heldout-multimember.gz", 8192),
            ("heldout-multimember.gz", 65536),
            ("heldout-multimember.gz", 1048576),
        ]
        d2_res = {}
        for fname, chunk in defect2_files:
            key = f"{fname}_c{chunk}"
            rb = raw_bytes(fname)
            bnone = run_cg(binary, ["cg-base", fname, "none", str(chunk)], env)
            r_fresh = run_cg(binary, ["cg-base", fname, "fresh", str(chunk)], env)
            d_fresh = delta(r_fresh, bnone)
            d2_res[key] = {
                "raw_bytes": rb,
                "chunk_bytes": chunk,
                "stdout": r_fresh["stdout"],
                "metrics": d_fresh,
                "ir_per_b": round(d_fresh["Ir"] / rb, 3),
                "bcm_per_b": round(d_fresh["Bcm"] / rb, 5),
                "dram_bb": round(64.0 * (d_fresh["DLmr"] + d_fresh["DLmw"]) / rb, 4),
            }
            print(f"[CP1 d2] {key}: Ir={d_fresh['Ir']:,} ({d2_res[key]['ir_per_b']} Ir/B) "
                  f"Bcm={d_fresh['Bcm']:,} | {r_fresh['stdout']}", flush=True)
        results["runs"]["defect2_baseline"] = d2_res

        cg_files = [
            "cg_wd-16.json.gz",
            "cg_source-8.tar.gz",
            "cg_binary-8.tar.gz",
            "cg_heldout-docs-8.tar.gz",
            "cg_heldout-elf-l9-8.tar.gz",
            "cg_heldout-logs-l1-8.tar.gz",
        ]
        normal_res = {}
        for fname in cg_files:
            rb = raw_bytes(fname)
            bnone = run_cg(binary, ["cg-base", fname, "none", "1048576"], env)
            r_fresh = run_cg(binary, ["cg-base", fname, "fresh", "1048576"], env)
            d_fresh = delta(r_fresh, bnone)
            normal_res[fname] = {
                "raw_bytes": rb,
                "chunk_bytes": 1048576,
                "stdout": r_fresh["stdout"],
                "metrics": d_fresh,
                "ir_per_b": round(d_fresh["Ir"] / rb, 3),
                "bcm_per_b": round(d_fresh["Bcm"] / rb, 5),
                "dram_bb": round(64.0 * (d_fresh["DLmr"] + d_fresh["DLmw"]) / rb, 4),
            }
            print(f"[CP1 normal 1M] {fname}: Ir={d_fresh['Ir']:,} ({normal_res[fname]['ir_per_b']} Ir/B) "
                  f"Bcm={d_fresh['Bcm']:,} | {r_fresh['stdout']}", flush=True)
        results["runs"]["normal_baseline_1m"] = normal_res

    elif mode == "cp3":
        # 1. Defect 1 repaired micro-probes (pad vs skip0)
        probes = [
            ("match_d1_len16", 40_000),
            ("match_d1_len258", 10_000),
            ("match_d4_len64", 40_000),
            ("match_d16_len64", 40_000),
            ("match_d1000_len16", 40_000),
            ("match_d1000_len258", 10_000),
        ]
        probe_res = {}
        for pname, matches in probes:
            bnone = run_cg(binary, ["probe-rep", pname, "none"], env)
            p1 = delta(run_cg(binary, ["probe-rep", pname, "p1"], env), bnone)
            p12_pad = delta(run_cg(binary, ["probe-rep", pname, "p2_pad"], env), bnone)
            p12_skip0 = delta(run_cg(binary, ["probe-rep", pname, "p2_skip0"], env), bnone)
            p2_pad = {k: p12_pad[k] - p1[k] for k in METRICS}
            p2_skip0 = {k: p12_skip0[k] - p1[k] for k in METRICS}
            probe_res[pname] = {
                "matches": matches,
                "p2_pad_ir_per_match": round(p2_pad["Ir"] / matches, 2),
                "p2_pad_bcm_per_match": round(p2_pad["Bcm"] / matches, 4),
                "p2_skip0_ir_per_match": round(p2_skip0["Ir"] / matches, 2),
                "p2_skip0_bcm_per_match": round(p2_skip0["Bcm"] / matches, 4),
                "raw": {"p2_pad": p2_pad, "p2_skip0": p2_skip0},
            }
            print(f"[CP3 d1] {pname}: pad={probe_res[pname]['p2_pad_ir_per_match']} Ir/m ({probe_res[pname]['p2_pad_bcm_per_match']} Bcm/m) "
                  f"| skip0={probe_res[pname]['p2_skip0_ir_per_match']} Ir/m ({probe_res[pname]['p2_skip0_bcm_per_match']} Bcm/m)", flush=True)
        results["runs"]["defect1_repaired"] = probe_res

        # 2. Defect 2 defect cases (stored + multimember ablations)
        d2_cases = [
            ("heldout-stored.gz", 1048576, 0, 1),
            ("heldout-stored.gz", 1048576, 16384, 1),
            ("heldout-stored.gz", 1048576, 32768, 1),
            ("heldout-multimember.gz", 8192, 0, 1),
            ("heldout-multimember.gz", 8192, 16384, 1),
            ("heldout-multimember.gz", 65536, 0, 1),
            ("heldout-multimember.gz", 65536, 16384, 1),
            ("heldout-multimember.gz", 1048576, 0, 1),
        ]
        d2_res = {}
        for fname, chunk, budget, ma in d2_cases:
            key = f"{fname}_c{chunk}_b{budget}_ma{ma}"
            rb = raw_bytes(fname)
            bnone = run_cg(binary, ["cg-rep", fname, "none", str(chunk), str(budget), str(ma)], env)
            rr = run_cg(binary, ["cg-rep", fname, "rep", str(chunk), str(budget), str(ma)], env)
            d = delta(rr, bnone)
            d2_res[key] = {
                "raw_bytes": rb,
                "chunk_bytes": chunk,
                "dyn_budget": budget,
                "member_aware": ma,
                "stdout": rr["stdout"],
                "metrics": d,
                "ir_per_b": round(d["Ir"] / rb, 3),
                "bcm_per_b": round(d["Bcm"] / rb, 5),
                "dram_bb": round(64.0 * (d["DLmr"] + d["DLmw"]) / rb, 4),
            }
            print(f"[CP3 d2] {key}: Ir={d['Ir']:,} ({d2_res[key]['ir_per_b']} Ir/B) Bcm={d['Bcm']:,} | {rr['stdout']}", flush=True)
        results["runs"]["defect2_repaired"] = d2_res

        # 3. Normal dynamic cg_* slices: m3a repaired vs baseline (chunk=1 MiB)
        cg_files = [
            "cg_wd-16.json.gz",
            "cg_source-8.tar.gz",
            "cg_binary-8.tar.gz",
            "cg_heldout-docs-8.tar.gz",
            "cg_heldout-elf-l9-8.tar.gz",
            "cg_heldout-logs-l1-8.tar.gz",
        ]
        m3a_res = {}
        for fname in cg_files:
            rb = raw_bytes(fname)
            bnone_r = run_cg(binary, ["cg-rep", fname, "none", "1048576", "0", "1"], env)
            m3a_res[fname] = {"raw_bytes": rb}
            for tag, mode_arg, budget, ma in [
                ("rep_b0_ma1", "rep", 0, 1),
                ("rep_b16k_ma1", "rep", 16384, 1),
                ("rep_b0_ma0", "rep", 0, 0),
                ("rep_skip0_b0_ma1", "rep_skip0", 0, 1),
            ]:
                rr = run_cg(binary, ["cg-rep", fname, mode_arg, "1048576", str(budget), str(ma)], env)
                d = delta(rr, bnone_r)
                m3a_res[fname][tag] = {
                    "stdout": rr["stdout"],
                    "metrics": d,
                    "ir_per_b": round(d["Ir"] / rb, 3),
                    "bcm_per_b": round(d["Bcm"] / rb, 5),
                    "dram_bb": round(64.0 * (d["DLmr"] + d["DLmw"]) / rb, 4),
                }
            print(f"[CP3 m3a] {fname}: b0_ma1={m3a_res[fname]['rep_b0_ma1']['ir_per_b']} "
                  f"b16k_ma1={m3a_res[fname]['rep_b16k_ma1']['ir_per_b']} "
                  f"b0_ma0={m3a_res[fname]['rep_b0_ma0']['ir_per_b']} "
                  f"skip0={m3a_res[fname]['rep_skip0_b0_ma1']['ir_per_b']} Ir/B", flush=True)
        results["runs"]["normal_m3a_repaired_1m"] = m3a_res

        # 4. Defect 3: DirectDecoderRepaired (build_opt_inline + L983 3-step-safe refill variants)
        d3_res = {}
        for fname in cg_files:
            rb = raw_bytes(fname)
            bnone_d = run_cg(binary, ["cg-direct", fname, "none"], env)
            d3_res[fname] = {"raw_bytes": rb}
            for v in ("base", "hoisted", "uncond"):
                rr = run_cg(binary, ["cg-direct", fname, v], env)
                d = delta(rr, bnone_d)
                d3_res[fname][v] = {
                    "stdout": rr["stdout"],
                    "metrics": d,
                    "ir_per_b": round(d["Ir"] / rb, 3),
                    "bcm_per_b": round(d["Bcm"] / rb, 5),
                    "dram_bb": round(64.0 * (d["DLmr"] + d["DLmw"]) / rb, 4),
                }
            print(f"[CP3 d3] {fname}: base={d3_res[fname]['base']['ir_per_b']} ({d3_res[fname]['base']['metrics']['Bcm']:,} Bcm) "
                  f"hoisted={d3_res[fname]['hoisted']['ir_per_b']} ({d3_res[fname]['hoisted']['metrics']['Bcm']:,} Bcm) "
                  f"uncond={d3_res[fname]['uncond']['ir_per_b']} ({d3_res[fname]['uncond']['metrics']['Bcm']:,} Bcm)", flush=True)
        results["runs"]["defect3_refill_1m"] = d3_res

    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(results, indent=2) + "\n")
    print(f"Wrote {out_json}")

if __name__ == "__main__":
    main()
