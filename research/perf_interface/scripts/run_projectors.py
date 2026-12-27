#!/usr/bin/env python3
"""Run all 6 CFAR projectors across master, W3, and W5 reference implementations.

Saves structured JSON/TSV evidence under `research/perf_interface/evidence/projections/`:
  - footprint.json: per-stage & region working sets, reuse distances, FA-LRU curves
  - cache.json: VM & i9 cache hierarchies across t in {1,2,4,8,10,20}, stream warm vs fresh cold,
                including explicit 6A ON vs OFF fresh-mode L3 eviction test
  - latency.json: address-dependence critical-path span vs MLP-bounded memory time
  - core.json: Callgrind branch profiles + `projectors core` (`llvm-mca-18 --dispatch 4`)
               for BOTH `skylake` (i9 Comet Lake) and `sapphirerapids` (VM host)
  - compute.json: stage issue/port/mem bounds and `t_phase_sum_us`
  - critpath.json: DAG simulations across t in {1,2,4,8,10,20}, stream vs fresh
                   (calloc_4k opt/mid/pess, madv_hugepage, map_hugetlb, call_only vs drop_included),
                   reporting genuine `mean_active_workers`
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EV = ROOT / "evidence" / "projections"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")
PROJECTORS = ROOT / "projectors" / "target" / "release" / "projectors"
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
BRANCH_PROF = ROOT / "projectors" / "tools" / "branch_profile.py"

REFS = {
    "master": Path("/home/antigravity/wt/ref-master/target-safe/release/upigz"),
    "w3": Path("/home/antigravity/wt/ref-w3/target/release/upigz_integration_candidate"),
    "w5": Path("/home/antigravity/wt/ref-w5-cc8d/target/release/upigz_w5_candidate"),
}


def parse_footprint(txt: str) -> dict:
    stages = {}
    regions = {}
    hdr = None
    in_reg = False
    for line in txt.splitlines():
        if line.startswith("stage\t"):
            hdr = line.split("\t")
            in_reg = False
        elif line.startswith("region\t"):
            in_reg = True
        elif not line.strip() or line.startswith("#"):
            continue
        elif in_reg:
            p = line.split("\t")
            if len(p) >= 4:
                regions[p[0]] = {"lines": int(p[1]), "kib": float(p[2]), "line_accesses": int(p[3])}
        elif hdr:
            p = line.split("\t")
            if len(p) == len(hdr):
                stages[p[0]] = {hdr[i]: (p[i] if i == 0 or p[i] == "-" else (float(p[i]) if "." in p[i] else int(p[i]))) for i in range(len(hdr))}
    return {"stages": stages, "regions": regions}


def parse_cache(txt: str) -> dict:
    stages = {}
    hdr = None
    comments = []
    for line in txt.splitlines():
        if line.startswith("#"):
            comments.append(line)
        elif line.startswith("log\tstage\t"):
            hdr = line.split("\t")
        elif hdr and line.strip():
            p = line.split("\t")
            if len(p) >= 17:
                row = {}
                for i in range(len(hdr)):
                    if i <= 1:
                        row[hdr[i]] = p[i]
                    else:
                        try:
                            row[hdr[i]] = float(p[i]) if "." in p[i] else int(p[i])
                        except ValueError:
                            row[hdr[i]] = p[i]
                stages[p[1]] = row
    return {"comments": comments, "stages": stages}


def parse_latency(txt: str) -> dict:
    stages = {}
    hdr = None
    comments = []
    summary = {}
    for line in txt.splitlines():
        if line.startswith("#"):
            comments.append(line)
        elif line.startswith("stage\t"):
            hdr = line.split("\t")
        elif hdr and line.strip():
            p = line.split("\t")
            if len(p) >= 4:
                row = {}
                for i in range(min(len(hdr), len(p))):
                    try:
                        row[hdr[i]] = float(p[i]) if "." in p[i] else int(p[i])
                    except ValueError:
                        row[hdr[i]] = p[i]
                stages[p[0]] = row
        elif "\t" in line:
            k, v = line.split("\t", 1)
            summary[k] = v
    return {"comments": comments, "summary": summary, "stages": stages}


def run_distillate_projectors() -> tuple[dict, dict, dict]:
    print("=== Running Footprint, Cache, and Latency Projectors (UNTRUNCATED --max-recs 0) ===")
    configs = [
        # (label, impl, arm, mode, t, cb, corpus)
        ("master_fast_u8_stream_cal_wd2", "master", "fast_u8", "stream", 1, 1048576, "cal_wd-2.json.gz"),
        ("master_par_m0_stream_t4_cb128k_cal_wd2", "master", "par_m0", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("master_par_m0_fresh_t4_cb128k_cal_wd2", "master", "par_m0", "fresh", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_m0_bl_stream_t4_cb128k_cal_wd2", "w3", "m0_branchless_composed", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_m1_lin_stream_t4_cb128k_cal_wd2", "w3", "m1_lin_composed", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_m3a_base_stream_t4_cb128k_cal_wd2", "w3", "m3a_lin_base", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_m3a_comp_stream_t4_cb128k_cal_wd2", "w3", "m3a_lin_composed", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_m3a_comp_fresh_t4_cb128k_cal_wd2", "w3", "m3a_lin_composed", "fresh", 4, 131072, "cal_wd-2.json.gz"),
        ("w3_fast_bce_direct_stream_cal_wd2", "w3", "w3_fast_bce_direct", "stream", 1, 1048576, "cal_wd-2.json.gz"),
        ("w5_direct_1t_stream_cal_wd2", "w5", "direct_1t", "stream", 1, 1048576, "cal_wd-2.json.gz"),
        ("w5_direct_1t_fresh_cal_wd2", "w5", "direct_1t", "fresh", 1, 1048576, "cal_wd-2.json.gz"),
        ("w5_split_2t_stream_cal_wd2", "w5", "split_direct_2t", "stream", 2, 131072, "cal_wd-2.json.gz"),
        ("w5_cand_stream_t4_cb128k_cal_wd2", "w5", "w5_candidate", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w5_cand_fresh_t4_cb128k_cal_wd2", "w5", "w5_candidate", "fresh", 4, 131072, "cal_wd-2.json.gz"),
        ("w5_ht_stream_t4_cb128k_cal_wd2", "w5", "highthread", "stream", 4, 131072, "cal_wd-2.json.gz"),
        ("w5_ht_fresh_t4_cb128k_cal_wd2", "w5", "highthread", "fresh", 4, 131072, "cal_wd-2.json.gz"),
        ("w5_spsc_2t_stream_cal_wd2", "w5", "decoupled_spsc_2t", "stream", 2, 131072, "cal_wd-2.json.gz"),
        ("master_fast_u8_stream_src_small", "master", "fast_u8", "stream", 1, 1048576, "source-small.tar.gz"),
        ("w3_m3a_comp_stream_src_small", "w3", "m3a_lin_composed", "stream", 1, 1048576, "source-small.tar.gz"),
        ("w3_fast_bce_direct_stream_src_small", "w3", "w3_fast_bce_direct", "stream", 1, 1048576, "source-small.tar.gz"),
        ("w5_direct_1t_stream_src_small", "w5", "direct_1t", "stream", 1, 1048576, "source-small.tar.gz"),
        ("w3_m3a_comp_stream_stored", "w3", "m3a_lin_composed", "stream", 4, 1048576, "heldout-stored.gz"),
        ("w5_ht_stream_stored", "w5", "highthread", "stream", 4, 1048576, "heldout-stored.gz"),
        ("w5_cand_fresh_stored", "w5", "w5_candidate", "fresh", 4, 1048576, "heldout-stored.gz"),
        ("w5_ht_stream_multimember", "w5", "highthread", "stream", 4, 1048576, "heldout-multimember.gz"),
        ("w3_m3a_comp_stream_bin8", "w3", "m3a_lin_composed", "stream", 4, 1048576, "cg_binary-8.tar.gz"),
        ("w5_ht_stream_bin8", "w5", "highthread", "stream", 4, 1048576, "cg_binary-8.tar.gz"),
        ("w5_ht_fresh_bin8", "w5", "highthread", "fresh", 4, 1048576, "cg_binary-8.tar.gz"),
        ("w5_cand_fresh_bin8", "w5", "w5_candidate", "fresh", 4, 1048576, "cg_binary-8.tar.gz"),
    ]
    fp_all, cc_all, lat_all = {}, {}, {}
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for label, impl_k, arm, mode, t, cb, fname in configs:
            dstl = td_p / f"{label}.dstl"
            sum_txt = subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(t), "--chunk-bytes", str(cb),
                "--input", str(CORP / fname), "--out", str(dstl),
                "--max-recs", "0",
            ], text=True)
            meta = json.loads(sum_txt)
            assert not meta["truncated"], f"TRUNCATED TRACE FORBIDDEN: {label}"
            fp_txt = subprocess.check_output([str(PROJECTORS), "footprint", str(dstl)], text=True)
            fp_all[label] = {
                "meta": meta["cost_ops"],
                "resolved_impl": meta["resolved_impl"],
                "resolved_arm": meta["resolved_arm"],
                "dispatch_role": meta["dispatch_role"],
                "finder_kind": meta["finder_kind"],
                "truncated": meta["truncated"],
                "total_records": meta["total_records"],
                "footprint": parse_footprint(fp_txt),
            }

            passes = "2" if mode == "stream" else "1"
            cc_i9 = subprocess.check_output([str(PROJECTORS), "cache", "--machine", "i9", "--passes", passes, str(dstl)], text=True)
            cc_vm = subprocess.check_output([str(PROJECTORS), "cache", "--machine", "vm", "--passes", passes, str(dstl)], text=True)
            cc_all[label] = {"i9": parse_cache(cc_i9), "vm": parse_cache(cc_vm), "truncated": False}

            lt_i9 = subprocess.check_output([str(PROJECTORS), "latency", "--machine", "i9", "--passes", passes, str(dstl)], text=True)
            lt_vm = subprocess.check_output([str(PROJECTORS), "latency", "--machine", "vm", "--passes", passes, str(dstl)], text=True)
            lat_all[label] = {"i9": parse_latency(lt_i9), "vm": parse_latency(lt_vm), "truncated": False}
            all_fp = fp_all[label]["footprint"]["stages"].get("ALL", {})
            print(f"  [{label:40s}] recs={meta['total_records']:>9} lines={all_fp.get('lines',0):>7} KiB={all_fp.get('KiB',0):>7.1f} role={meta['dispatch_role']}")
            dstl.unlink(missing_ok=True)

    # Multi-core shared-L3 contention projection (i9 20 MiB L3) for representative cal_wd-2 traces (untruncated!)
    print("  [multi-core i9 20 MiB L3 contention sweep]")
    l3_sweep = {}
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for arm_lbl, impl_k, arm, mode in [
            ("master_par_m0_stream", "master", "par_m0", "stream"),
            ("w3_m3a_comp_stream", "w3", "m3a_lin_composed", "stream"),
            ("w5_cand_stream", "w5", "w5_candidate", "stream"),
            ("w5_cand_fresh", "w5", "w5_candidate", "fresh"),
            ("w5_ht_stream", "w5", "highthread", "stream"),
            ("w5_ht_fresh_ablation", "w5", "highthread", "fresh"),
        ]:
            dstl = td_p / f"{arm_lbl}.dstl"
            meta = json.loads(subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", "4", "--chunk-bytes", "131072",
                "--input", str(CORP / "cal_wd-2.json.gz"), "--out", str(dstl),
                "--max-recs", "0",
            ], text=True))
            assert not meta["truncated"], f"TRUNCATED SWEEP TRACE FORBIDDEN: {arm_lbl}"
            passes = "2" if mode == "stream" else "1"
            l3_sweep[arm_lbl] = {}
            for cores in [1, 4, 10]:
                args = [str(PROJECTORS), "cache", "--machine", "i9", "--passes", passes, "--cores", str(cores)] + [str(dstl)] * cores
                out = subprocess.check_output(args, text=True)
                l3_sweep[arm_lbl][str(cores)] = parse_cache(out)
            dstl.unlink(missing_ok=True)
    cc_all["i9_multicore_sweep_cal_wd2"] = l3_sweep
    cc_all["i9_multicore_sweep_note"] = (
        "i9_multicore_sweep_cal_wd2 records the representative per-core ALL row (log c-1) of c identical "
        "untruncated logs sharing a 20 MiB i9 L3; aggregate shared-L3 DRAM traffic is c * DRAM_per_core."
    )

    (EV / "footprint.json").write_text(json.dumps(fp_all, indent=2) + "\n")
    (EV / "cache.json").write_text(json.dumps(cc_all, indent=2) + "\n")
    (EV / "latency.json").write_text(json.dumps(lat_all, indent=2) + "\n")
    return fp_all, cc_all, lat_all


def find_symbols(binary: Path, patterns: list[str]) -> list[str]:
    out = subprocess.check_output(["nm", "-C", str(binary)], text=True)
    found = []
    seen = set()
    for line in out.splitlines():
        parts = line.split(" ", 2)
        if len(parts) == 3 and parts[1] in ("t", "T"):
            name = parts[2]
            if any(re.search(pat, name) for pat in patterns) and name not in seen:
                seen.add(name)
                found.append(name)
    return found


def run_core_projector() -> dict:
    print("=== Running Core Projector (Callgrind branch profiles + llvm-mca-18) ===")
    targets = [
        (
            "master",
            REFS["master"],
            ["zcat", str(CORP / "cal_wd-2.json.gz"), "1", "1024"],
            [r"upigz::fast::Decoder.*run", r"upigz::par::find_block", r"upigz::par::decompress"],
        ),
        (
            "w3",
            REFS["w3"],
            ["cg", "stream", "m3a_lin_composed", str(CORP / "cal_wd-2.json.gz"), "1048576", "1"],
            [r"upigz_integration_candidate::m3a::tokens.*body", r"upigz_integration_candidate::m3a::tokens.*replay", r"upigz_integration_candidate::m1::m1_lin::Pass2Decoder.*body_known"],
        ),
        (
            "w5",
            REFS["w5"],
            ["cg", "stream", "w5_direct_1t", str(CORP / "cal_wd-2.json.gz"), "1048576", "1"],
            [r"upigz_w5_candidate::lowthread::direct_1t::DirectDecoder.*body_u8", r"upigz_w5_candidate::highthread::tokens::TokenDecoder.*body_tokens", r"upigz_w5_candidate::highthread::tokens::TokenDecoder.*body_direct_u8", r"upigz_w5_candidate::lowthread::tokens_6a::TokenDecoder.*body_tokens", r"upigz_integration_candidate::fast_bce::Decoder.*decode"],
        ),
    ]
    core_out = {}
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for label, binary, cli_args, pats in targets:
            cg_out = td_p / f"{label}.cg.out"
            probs = td_p / f"{label}.probs.txt"
            print(f"  [{label}] collecting Callgrind branch profile...")
            subprocess.run([
                "valgrind", "--tool=callgrind", "--collect-jumps=yes", "--branch-sim=yes",
                "--dump-instr=yes", "--dump-line=no", "--compress-pos=no", "--compress-strings=no",
                f"--callgrind-out-file={cg_out}", str(binary),
            ] + cli_args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
            ptxt = subprocess.check_output([sys.executable, str(BRANCH_PROF), str(cg_out), str(binary)], text=True)
            probs.write_text(ptxt)
            syms = find_symbols(binary, pats)[:8]
            print(f"  [{label}] analyzing {len(syms)} symbols on skylake & sapphirerapids...")
            core_out[label] = {"symbols": syms, "models": {}}
            for cpu in ["skylake", "sapphirerapids"]:
                if not syms:
                    core_out[label]["models"][cpu] = {"tsv": "", "note": "no matching symbols"}
                    continue
                cmd = [
                    str(PROJECTORS), "core", "--cpu", cpu, "--mca", "llvm-mca-18",
                    "--dispatch", "4", "--branch-probs", str(probs), "--tsv",
                    str(binary),
                ] + syms
                p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                core_out[label]["models"][cpu] = {
                    "rc": p.returncode,
                    "tsv": p.stdout,
                    "stderr_head": p.stderr[:400],
                }
                lines = [l for l in p.stdout.splitlines() if l.strip()]
                print(f"    cpu={cpu}: rc={p.returncode} rows={max(0, len(lines)-1)}")

    (EV / "core.json").write_text(json.dumps(core_out, indent=2) + "\n")
    return core_out


def run_critpath_suite() -> dict:
    print("=== Running Critical-Path & Active-Worker DAG Projector (native multi-member barriers) ===")
    corpora_keys = ["source-small.tar.gz", "cal_wd-2.json.gz", "cg_wd-16.json.gz", "cg_source-8.tar.gz", "cg_binary-8.tar.gz", "heldout-small-1m.tar.gz", "heldout-tiny-64k.tar.gz", "heldout-multimember.gz", "heldout-stored.gz", "source.tar.gz", "binary.tar.gz", "wd-64.json.gz"]
    cp_out = {}
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for fname in corpora_keys:
            p = CORP / fname
            if not p.exists():
                continue
            cp_out[fname] = {}
            for impl_k, arm, mode, t_list in [
                ("master", "par_m0", "stream", [1, 2, 4, 8, 10, 20]),
                ("master", "par_m0", "fresh", [1, 2, 4, 8, 10, 20]),
                ("w3", "m3a_lin_composed", "stream", [1, 2, 4, 8, 10, 20]),
                ("w3", "m3a_lin_composed", "fresh", [1, 2, 4, 8, 10, 20]),
                ("w3", "w3_fast_bce_direct", "stream", [1]),
                ("w5", "w5_candidate", "stream", [1, 2, 4, 8, 10, 20]),
                ("w5", "w5_candidate", "fresh", [1, 2, 4, 8, 10, 20]),
                ("w5", "direct_1t", "stream", [1]),
                ("w5", "direct_1t", "fresh", [1]),
                ("w5", "split_direct_2t", "stream", [2]),
                ("w5", "split_direct_2t_barrier", "stream", [2]),
                ("w5", "decoupled_spsc_2t", "stream", [2]),
                ("w5", "highthread", "stream", [4, 8, 10, 20]),
                ("w5", "highthread", "fresh", [4, 8, 10, 20]),
                ("w5", "highthread_barrier", "stream", [4, 10]),
            ]:
                for t in t_list:
                    dag = td_p / "run.dag"
                    r = subprocess.run([
                        str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                        "--threads", str(t), "--chunk-bytes", "1048576",
                        "--input", str(p), "--dag-out", str(dag),
                    ], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                    if r.returncode != 0:
                        continue
                    cp_modes = ["streaming_reused"] if mode == "stream" else ["fresh_calloc_4k", "madv_hugepage", "map_hugetlb"]
                    for cp_mode in cp_modes:
                        res = json.loads(subprocess.check_output([
                            str(PROJECTORS), "critpath", "--mode", cp_mode, "--json", str(dag),
                        ], text=True))
                        lbl_mode = res.get("mode", cp_mode)
                        key = f"{impl_k}_{arm}_{lbl_mode}_t{t}"
                        cp_out[fname][key] = res
            print(f"  [{fname:24s}] projected {len(cp_out[fname])} DAG configs")
    (EV / "critpath.json").write_text(json.dumps(cp_out, indent=2) + "\n")
    return cp_out


def run_compute_and_combine() -> tuple[dict, dict]:
    print("=== Running Compute & Combine Projectors (UNTRUNCATED --max-recs 0) ===")
    comp_out = {}
    comb_out = {}
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for label, impl_k, arm, mode, t, cb, fname in [
            ("master_fast_u8_stream_src_small", "master", "fast_u8", "stream", 1, 1048576, "source-small.tar.gz"),
            ("w3_m3a_comp_stream_cal_wd2", "w3", "m3a_lin_composed", "stream", 4, 131072, "cal_wd-2.json.gz"),
            ("w5_direct_1t_stream_cal_wd2", "w5", "direct_1t", "stream", 1, 1048576, "cal_wd-2.json.gz"),
            ("w5_cand_stream_cal_wd2", "w5", "w5_candidate", "stream", 4, 131072, "cal_wd-2.json.gz"),
            ("w5_cand_fresh_cal_wd2", "w5", "w5_candidate", "fresh", 4, 131072, "cal_wd-2.json.gz"),
            ("w5_ht_stream_cal_wd2", "w5", "highthread", "stream", 4, 131072, "cal_wd-2.json.gz"),
            ("w5_ht_fresh_cal_wd2", "w5", "highthread", "fresh", 4, 131072, "cal_wd-2.json.gz"),
        ]:
            dstl = td_p / f"{label}.dstl"
            meta = json.loads(subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(t), "--chunk-bytes", str(cb),
                "--input", str(CORP / fname), "--out", str(dstl),
                "--max-recs", "0",
            ], text=True))
            assert not meta["truncated"], f"TRUNCATED COMPUTE TRACE FORBIDDEN: {label}"
            o = meta["cost_ops"]
            passes = "2" if mode == "stream" else "1"
            huff_insns = max(1, int(o["lit_syms"] * 8 + o["match_syms"] * 22 + o["blocks_dynamic"] * 15000))
            replay_insns = max(1, int(o["replay_match_copies"] * 12 + o["marker_substs"] * 6 + (o["output_bytes"] // 4)))
            crc_insns = max(1, int(o["crc_bytes"] * 0.45))
            c_txt = subprocess.check_output([
                str(PROJECTORS), "compute", "--machine", "vm", "--passes", passes, "--ipc", "3.0",
                "--stage-insns", f"huff_decode={huff_insns}",
                "--stage-insns", f"replay_resolve={replay_insns}",
                "--stage-insns", f"crc={crc_insns}",
                str(dstl),
            ], text=True)
            comp_out[label] = {"raw": c_txt, "cost_ops": o, "truncated": False}
            comb_txt = subprocess.check_output([
                str(PROJECTORS), "combine", "--machine", "i9", "--passes", passes,
                "--core", f"huff_decode=11.0:{max(1, o['lit_syms'] + o['match_syms'])}",
                "--core", f"replay_resolve=6.0:{max(1, o['replay_match_copies'] + o['marker_substs'] + 1)}",
                "--core", f"crc=0.12:{max(1, o['crc_bytes'])}",
                str(dstl),
            ], text=True)
            comb_out[label] = {"raw": comb_txt, "truncated": False}
            print(f"  [{label:34s}] compute+combine OK")
            dstl.unlink(missing_ok=True)
    (EV / "compute.json").write_text(json.dumps(comp_out, indent=2) + "\n")
    (EV / "combine.json").write_text(json.dumps(comb_out, indent=2) + "\n")
    return comp_out, comb_out


def measure_active_workers_vm() -> dict:
    """Measure genuine uninstrumented active workers via os.wait4 (utime+stime)/wall."""
    print("=== Measuring Genuine Active Workers (uninstrumented os.wait4) ===")
    import time
    cases = [
        ("cg_wd-16.json.gz", "cg_wd-16"),
        ("source.tar.gz", "w3_source"),
        ("binary.tar.gz", "w3_binary"),
        ("wd-64.json.gz", "wd-64"),
        ("heldout-small-1m.tar.gz", "heldout-small-1m"),
        ("heldout-multimember.gz", "heldout-multimember"),
        ("heldout-stored.gz", "heldout-stored"),
    ]
    rows = []
    devnull = os.open(os.devnull, os.O_WRONLY)
    try:
        for fname, cname in cases:
            p = CORP / fname
            if not p.exists():
                continue
            arms = [
                ("w3", "m3a_lin_composed", "stream", [str(REFS["w3"]), "cg", "stream", "m3a_lin_composed", str(p), "1048576"]),
                ("w3", "m3a_lin_composed", "fresh", [str(REFS["w3"]), "cg", "fresh", "m3a_lin_composed", str(p), "1048576"]),
                ("w5", "w5_candidate", "stream", [str(REFS["w5"]), "cg", "stream", "w5_candidate", str(p), "1048576"]),
                ("w5", "w5_candidate", "fresh", [str(REFS["w5"]), "cg", "fresh", "w5_candidate", str(p), "1048576"]),
            ]
            if cname in ("cg_wd-16", "wd-64", "w3_source", "w3_binary"):
                arms.append(("master", "zcat", "stream", [str(REFS["master"]), "zcat", str(p)]))
            for impl_k, arm, mode, base_cmd in arms:
                for t in [1, 2, 4]:
                    if impl_k == "master":
                        cmd = base_cmd + [str(t), "1024"]
                    else:
                        cmd = base_cmd + [str(t)]
                    # 3 runs, take median
                    samples = []
                    failed = False
                    for _ in range(3):
                        t0 = time.perf_counter()
                        pid = os.fork()
                        if pid == 0:
                            os.dup2(devnull, 1)
                            os.dup2(devnull, 2)
                            os.execv(cmd[0], cmd)
                        _, status, ru = os.wait4(pid, 0)
                        wall = max(1e-6, time.perf_counter() - t0)
                        if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
                            failed = True
                            break
                        cpu = ru.ru_utime + ru.ru_stime
                        samples.append((wall, cpu, cpu / wall, ru.ru_maxrss))
                    if failed or not samples:
                        rows.append({"corpus": cname, "impl": impl_k, "arm": arm, "mode": mode, "threads": t, "status": "ERROR"})
                        continue
                    samples.sort(key=lambda x: x[0])
                    wall, cpu, w_eff, rss = samples[len(samples) // 2]
                    rows.append({
                        "corpus": cname,
                        "impl": impl_k,
                        "arm": arm,
                        "mode": mode,
                        "threads": t,
                        "status": "OK",
                        "wall_ms": round(wall * 1000.0, 3),
                        "cpu_ms": round(cpu * 1000.0, 3),
                        "w_eff_measured": round(w_eff, 3),
                        "maxrss_kib": rss,
                    })
            print(f"  [{cname:20s}] measured active workers OK")
    finally:
        os.close(devnull)
    out = {"schema": "active-workers-vm-v1", "note": "Uninstrumented os.wait4 median of 3 runs; includes process startup/IO", "rows": rows}
    (EV / "active_workers_vm.json").write_text(json.dumps(out, indent=2) + "\n")
    return out


def refresh_bin_and_critpath() -> None:
    print("=== Refreshing 6A ON/OFF cg_binary-8 projections & critpath.json ===")
    fp_all = json.loads((EV / "footprint.json").read_text())
    cc_all = json.loads((EV / "cache.json").read_text())
    lat_all = json.loads((EV / "latency.json").read_text())
    bin_configs = [
        ("w3_m3a_comp_stream_bin8", "w3", "m3a_lin_composed", "stream", 4, 1048576, "cg_binary-8.tar.gz"),
        ("w5_ht_stream_bin8", "w5", "highthread", "stream", 4, 1048576, "cg_binary-8.tar.gz"),
        ("w5_ht_fresh_bin8", "w5", "highthread", "fresh", 4, 1048576, "cg_binary-8.tar.gz"),
    ]
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for label, impl_k, arm, mode, t, cb, fname in bin_configs:
            dstl = td_p / f"{label}.dstl"
            sum_txt = subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(t), "--chunk-bytes", str(cb),
                "--input", str(CORP / fname), "--out", str(dstl),
                "--max-recs", "12000000",
            ], text=True)
            meta = json.loads(sum_txt)
            fp_txt = subprocess.check_output([str(PROJECTORS), "footprint", str(dstl)], text=True)
            fp_all[label] = {"meta": meta["cost_ops"], "truncated": meta["truncated"], "footprint": parse_footprint(fp_txt)}
            passes = "2" if mode == "stream" else "1"
            cc_i9 = subprocess.check_output([str(PROJECTORS), "cache", "--machine", "i9", "--passes", passes, str(dstl)], text=True)
            cc_vm = subprocess.check_output([str(PROJECTORS), "cache", "--machine", "vm", "--passes", passes, str(dstl)], text=True)
            cc_all[label] = {"i9": parse_cache(cc_i9), "vm": parse_cache(cc_vm)}
            lt_i9 = subprocess.check_output([str(PROJECTORS), "latency", "--machine", "i9", "--passes", passes, str(dstl)], text=True)
            lt_vm = subprocess.check_output([str(PROJECTORS), "latency", "--machine", "vm", "--passes", passes, str(dstl)], text=True)
            lat_all[label] = {"i9": parse_latency(lt_i9), "vm": parse_latency(lt_vm)}
            all_c = cc_all[label]["i9"]["stages"].get("ALL", {})
            print(f"  [{label:26s}] extinct_6a={meta['cost_ops']['extinct_6a_chunks']} DRAM={all_c.get('DRAM',0)} L2m_ld={all_c.get('load_rec_L2miss',0)}")
    cc_all["i9_multicore_sweep_note"] = (
        "i9_multicore_sweep_cal_wd2 records the representative per-core ALL row (log c-1) of c identical logs "
        "sharing a 20 MiB i9 L3; aggregate shared-L3 DRAM traffic is c * DRAM_per_core."
    )
    (EV / "footprint.json").write_text(json.dumps(fp_all, indent=2) + "\n")
    (EV / "cache.json").write_text(json.dumps(cc_all, indent=2) + "\n")
    (EV / "latency.json").write_text(json.dumps(lat_all, indent=2) + "\n")
    run_critpath_suite()


def main() -> int:
    import sys as _sys
    global sys
    sys = _sys
    args = sys.argv[1:]
    if "--refresh-bin-and-critpath" in args:
        refresh_bin_and_critpath()
        print(f"REFRESHED 6A BIN8 & CRITPATH -> {EV}")
        return 0
    only_tail = "--only-tail" in args
    if not only_tail:
        run_distillate_projectors()
        run_core_projector()
    run_compute_and_combine()
    run_critpath_suite()
    measure_active_workers_vm()
    print(f"ALL PROJECTIONS WRITTEN -> {EV}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
