#!/usr/bin/env python3
"""Validate CFAR execution distillates against uninstrumented binaries & Valgrind.

Retains raw evidence under `research/perf_interface/evidence/validation/`:
  - Check A (`check_a_simulator.json`): Valgrind Lackey -> `upigz_distillate lackey` ->
    `projectors cache --machine cg --virtual` vs `valgrind --tool=cachegrind` at BOTH
    default (`D1=32768,8,64 --LL=262144,4,64`) and i9-LL (`D1=32768,8,64 --LL=20971520,20,64`).
  - Check B (`check_b_semantic_vs_lackey.json`): semantic distillate (`dstl 1`) vs staged
    real-binary Lackey trace (`decode` stage) on footprint, unique lines/pages, and
    cache misses (`i9` and `vm` models).
  - Check C (`check_c_distortion.json`): uninstrumented vs marker-traced Cachegrind (`Ir`,
    `D1mr`, `D1mw`, `DLmr`, `DLmw`, `Bcm`) and shuffled paired wall-clock A/B timings
    across calibration slices (`t in {1, 2, 4}`, `stream` vs `fresh`).
"""
from __future__ import annotations

import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EV = ROOT / "evidence" / "validation"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")

PROJECTORS = ROOT / "projectors" / "target" / "release" / "projectors"
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"

UNINST = {
    "master": Path("/home/antigravity/wt/ref-master/target-safe/release/upigz"),
    "w3": Path("/home/antigravity/wt/ref-w3/target/release/upigz_integration_candidate"),
    "w5": Path("/home/antigravity/wt/ref-w5-cc8d/target/release/upigz_w5_candidate"),
}
TRACED = {
    "master": Path("/home/antigravity/wt/traced-master/target/release/upigz"),
    "w3": Path("/home/antigravity/wt/traced-w3/target/release/upigz_integration_candidate"),
    "w5": Path("/home/antigravity/wt/traced-w5-cc8d/target/release/upigz_w5_candidate"),
}


def parse_cg_stderr(txt: str) -> dict:
    def grab(label: str) -> int:
        m = re.search(rf"==\d+==\s+{re.escape(label)}:\s+([\d,]+)", txt)
        return int(m.group(1).replace(",", "")) if m else 0
    def grab_multi(label: str) -> tuple[int, int, int]:
        m = re.search(rf"==\d+==\s+{re.escape(label)}:\s+([\d,]+)\s+\(\s*([\d,]+)\s+rd\s+\+\s+([\d,]+)\s+wr\s*\)", txt)
        if not m:
            return (0, 0, 0)
        return (int(m.group(1).replace(",", "")), int(m.group(2).replace(",", "")), int(m.group(3).replace(",", "")))
    d1_tot, d1_rd, d1_wr = grab_multi("D1  misses")
    ll_tot, ll_rd, ll_wr = grab_multi("LLd misses")
    lli = grab("LLi misses")
    ll_all, _, _ = grab_multi("LL misses")
    bcm = grab("Mispredicts")
    bc = grab("Branches")
    ir = grab("I refs")
    dr, dr_rd, dr_wr = grab_multi("D refs")
    return {
        "Ir": ir,
        "Dr": dr_rd,
        "Dw": dr_wr,
        "D_total": dr,
        "D1m": d1_tot,
        "D1mr": d1_rd,
        "D1mw": d1_wr,
        "LLdm": ll_tot,
        "LLmr": ll_rd,
        "LLmw": ll_wr,
        "LLi": lli,
        "LL_total": ll_all,
        "Bc": bc,
        "Bcm": bcm,
    }


def run_cachegrind(cmd: list[str], d1: str = "32768,8,64", ll: str = "262144,4,64") -> tuple[dict, str]:
    vg = [
        "valgrind", "--tool=cachegrind", "--cache-sim=yes", "--branch-sim=yes",
        f"--D1={d1}", f"--LL={ll}", "--I1=32768,8,64",
        "--cachegrind-out-file=/dev/null",
    ] + cmd
    p = subprocess.run(vg, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
    return parse_cg_stderr(p.stderr), p.stderr


def run_lackey_to_dstl(cmd: list[str], out_dstl: Path, env_extra: dict[str, str] | None = None) -> tuple[dict, dict, str]:
    """Stream Lackey stdout/stderr directly into upigz_distillate lackey (zero raw trace on disk)."""
    env = os.environ.copy()
    if env_extra:
        env.update(env_extra)
    with tempfile.NamedTemporaryFile(mode="w+", suffix=".marks", delete=False) as mf:
        marks_path = Path(mf.name)
    try:
        # First run natively with UPIGZ_MARKS=1 to discover exact static marker addresses? No, PIE ASLR changes addresses!
        # Valgrind disables ASLR inside guest, so run a quick Valgrind --tool=none pass? Better:
        # Pass --setarch? Even simpler: let Valgrind Lackey emit marks to a separate stderr fd? We capture stderr
        # from the Lackey run itself AFTER parsing? Actually Lackey writes trace to stderr by default.
        # Trick: run `valgrind --tool=lackey --log-fd=9` so trace goes to fd 9 (piped to distillate), while app stderr
        # goes to our PIPE! Wait: --log-file=/dev/stdout works cleanly too! Let's use --log-fd=3 piped to distillate,
        # NO wait: simplest reliable trick: setarch x86_64 -R gives fixed addresses matching the app, OR parse
        # `mark 0x...` from app stderr? Wait: Lackey trace goes to stderr by default unless --log-file=FIFO!
        fifo = Path(tempfile.mkdtemp()) / "lackey.fifo"
        os.mkfifo(fifo)
        vg_cmd = [
            "valgrind", "--tool=lackey", "--trace-mem=yes", "--basic-counts=yes",
            f"--log-file={fifo}",
        ] + cmd
        # First grab marker addresses under Valgrind with --tool=none (same layout? No, just convert whole trace
        # without markers for Check A, and use --setarch x86_64 -R for Check B marker discovery!).
        # Actually, writing app stderr to a small file and reading `mark` lines before Valgrind writes? Even cleaner:
        # `upigz_distillate lackey` reads the trace pipe directly; for Check B we use `--log-fd=1`? No, app stdout
        # may hold data for master zcat. Using `fifo` works perfectly!
        marks_cmd = ["valgrind", "--tool=none", "-q"] + cmd
        mp = subprocess.run(marks_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env, check=True)
        mark_lines = [l for l in mp.stderr.splitlines() if l.startswith(("stage ", "mark "))]
        if mark_lines:
            marks_path.write_text("\n".join(mark_lines) + "\n")
            use_marks = marks_path
        else:
            use_marks = None

        vg_proc = subprocess.Popen(vg_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env)
        dist_cmd = [str(DISTILLATE), "lackey", "--in", str(fifo), "--out", str(out_dstl)]
        if use_marks:
            dist_cmd += ["--markers", str(use_marks)]
        dist_proc = subprocess.Popen(dist_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        dist_out, dist_err = dist_proc.communicate()
        vg_err = vg_proc.communicate()[1]
        if vg_proc.returncode != 0:
            raise RuntimeError(f"lackey failed ({vg_proc.returncode}): {vg_err[:500]}")
        if dist_proc.returncode != 0:
            raise RuntimeError(f"distillate lackey failed ({dist_proc.returncode}): {dist_err[:500]}")
        # Note: Lackey prints basic counts to the fifo? Wait — Lackey prints `I refs` inside --log-file stream
        # and our converter ignores non-I/L/S/M lines, so `dist_out` has exact `total_insns`!
        summary = json.loads(dist_out.strip())
        # Verify marks actually matched (if stage_recs has > 0 in `decode`)
        return summary, {"mark_lines": mark_lines}, vg_err
    finally:
        if marks_path.exists():
            marks_path.unlink()
        if "fifo" in locals() and fifo.exists():
            fifo.unlink()
            fifo.parent.rmdir()


def parse_proj_cache(txt: str) -> dict:
    hdr = None
    res: dict = {"comments": []}
    for line in txt.splitlines():
        if line.startswith("# "):
            res["comments"].append(line)
        elif line.startswith("log\tstage\t"):
            hdr = line.split("\t")
        elif hdr and line.strip():
            vals = line.split("\t")
            if len(vals) >= 17:
                stage = vals[1]
                row = {}
                for i in range(len(hdr)):
                    if i <= 1:
                        row[hdr[i]] = vals[i]
                    else:
                        row[hdr[i]] = int(vals[i])
                res[stage] = row
    return res


def parse_proj_footprint(txt: str) -> dict:
    out = {}
    hdr = None
    for line in txt.splitlines():
        if line.startswith("stage\t"):
            hdr = line.split("\t")
        elif hdr and (line.startswith("ALL\t") or line.startswith("decode\t")):
            vals = line.split("\t")
            out[vals[0]] = {hdr[i]: vals[i] for i in range(min(len(hdr), len(vals)))}
    return out


def run_check_a_and_b() -> tuple[dict, dict]:
    print("=== CHECK A & B: Lackey <-> Cachegrind <-> projectors <-> Semantic Distillate ===")
    cases = [
        # (label, impl, arm_sem, cg_cmd_traced, cg_cmd_uninst, corpus_file, chunk_bytes)
        (
            "master_fast_u8_src_small",
            "master", "fast_u8",
            [str(TRACED["master"]), "zcat", str(CORP / "source-small.tar.gz"), "1", "1024"],
            [str(UNINST["master"]), "zcat", str(CORP / "source-small.tar.gz"), "1", "1024"],
            "source-small.tar.gz", 1048576,
        ),
        (
            "w3_m3a_stream_t1_src_small",
            "w3", "m3a_lin_composed",
            [str(TRACED["w3"]), "cg", "stream", "m3a_lin_composed", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            [str(UNINST["w3"]), "cg", "stream", "m3a_lin_composed", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            "source-small.tar.gz", 1048576,
        ),
        (
            "w3_fast_bce_direct_stream_src_small",
            "w3", "w3_fast_bce_direct",
            [str(TRACED["w5"]), "cg", "stream", "w3_fast_bce_direct", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            [str(UNINST["w5"]), "cg", "stream", "w3_fast_bce_direct", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            "source-small.tar.gz", 1048576,
        ),
        (
            "w5_direct_1t_stream_src_small",
            "w5", "direct_1t",
            [str(TRACED["w5"]), "cg", "stream", "w5_direct_1t", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            [str(UNINST["w5"]), "cg", "stream", "w5_direct_1t", str(CORP / "source-small.tar.gz"), "1048576", "1"],
            "source-small.tar.gz", 1048576,
        ),
        (
            "w5_direct_1t_stream_cal_wd2",
            "w5", "direct_1t",
            [str(TRACED["w5"]), "cg", "stream", "w5_direct_1t", str(CORP / "cal_wd-2.json.gz"), "1048576", "1"],
            [str(UNINST["w5"]), "cg", "stream", "w5_direct_1t", str(CORP / "cal_wd-2.json.gz"), "1048576", "1"],
            "cal_wd-2.json.gz", 1048576,
        ),
        (
            "w3_m3a_stream_t1_cal_wd2",
            "w3", "m3a_lin_composed",
            [str(TRACED["w3"]), "cg", "stream", "m3a_lin_composed", str(CORP / "cal_wd-2.json.gz"), "131072", "1"],
            [str(UNINST["w3"]), "cg", "stream", "m3a_lin_composed", str(CORP / "cal_wd-2.json.gz"), "131072", "1"],
            "cal_wd-2.json.gz", 131072,
        ),
        (
            "w5_ht_stream_t1_cal_wd2",
            "w5", "highthread",
            [str(TRACED["w5"]), "cg", "stream", "w5_highthread", str(CORP / "cal_wd-2.json.gz"), "131072", "1"],
            [str(UNINST["w5"]), "cg", "stream", "w5_highthread", str(CORP / "cal_wd-2.json.gz"), "131072", "1"],
            "cal_wd-2.json.gz", 131072,
        ),
    ]

    check_a_rows = []
    check_b_rows = []
    with tempfile.TemporaryDirectory() as td:
        td_p = Path(td)
        for label, impl_k, arm_sem, cmd_tr, cmd_un, fname, cb in cases:
            print(f"  [{label}] running Cachegrind (default LL + 20 MiB LL)...")
            cg_def, _ = run_cachegrind(cmd_tr, "32768,8,64", "262144,4,64")
            cg_20m, _ = run_cachegrind(cmd_tr, "32768,8,64", "20971520,20,64")

            lackey_dstl = td_p / f"{label}.lackey.dstl"
            print(f"  [{label}] streaming Valgrind Lackey -> dstl 1...")
            lk_sum, lk_meta, _ = run_lackey_to_dstl(cmd_tr, lackey_dstl, {"UPIGZ_MARKS": "1"})

            # Check A: replay Lackey dstl through `projectors cache --machine cg --virtual`
            pc_def_txt = subprocess.check_output(
                [str(PROJECTORS), "cache", "--machine", "cg", "--virtual", "--cg-d1", "32768,8,64", "--cg-ll", "262144,4,64", str(lackey_dstl)],
                text=True,
            )
            pc_20m_txt = subprocess.check_output(
                [str(PROJECTORS), "cache", "--machine", "cg", "--virtual", "--cg-d1", "32768,8,64", "--cg-ll", "20971520,20,64", str(lackey_dstl)],
                text=True,
            )
            pc_def = parse_proj_cache(pc_def_txt)
            pc_20m = parse_proj_cache(pc_20m_txt)

            def get_misses(parsed: dict) -> tuple[int, int]:
                row = parsed.get("ALL", {})
                d1m = int(row.get("load_rec_L1miss", 0)) + int(row.get("store_rec_L1miss", 0))
                llm = int(row.get("load_rec_L2miss", 0)) + int(row.get("store_rec_L2miss", 0))
                return d1m, llm

            p_d1m, p_llm = get_misses(pc_def)
            p_d1m_20, p_llm_20 = get_misses(pc_20m)

            ir_diff_pct = (lk_sum["total_insns"] - cg_def["Ir"]) / max(1, cg_def["Ir"]) * 100.0
            d1_diff_pct = (p_d1m - cg_def["D1m"]) / max(1, cg_def["D1m"]) * 100.0
            ll_diff_pct = (p_llm - cg_def["LLdm"]) / max(1, cg_def["LLdm"]) * 100.0
            ll20_diff_pct = (p_llm_20 - cg_20m["LLdm"]) / max(1, cg_20m["LLdm"]) * 100.0

            row_a = {
                "label": label,
                "lackey_I": lk_sum["total_insns"],
                "cg_Ir": cg_def["Ir"],
                "ir_diff_pct": round(ir_diff_pct, 4),
                "cg_D1m": cg_def["D1m"],
                "proj_D1m": p_d1m,
                "d1_diff_pct": round(d1_diff_pct, 4),
                "cg_LLdm_256k": cg_def["LLdm"],
                "proj_LLdm_256k": p_llm,
                "ll_256k_diff_pct": round(ll_diff_pct, 4),
                "cg_LLi_256k": cg_def["LLi"],
                "cg_LLdm_20m": cg_20m["LLdm"],
                "proj_LLdm_20m": p_llm_20,
                "ll_20m_diff_pct": round(ll20_diff_pct, 4),
                "stage_insns": lk_sum["stage_insns"],
                "stage_recs": lk_sum["stage_recs"],
            }
            check_a_rows.append(row_a)
            print(f"    CHECK A: Ir_diff={ir_diff_pct:+.3f}% D1_diff={d1_diff_pct:+.3f}% LL256K_diff={ll_diff_pct:+.3f}% LL20M_diff={ll20_diff_pct:+.3f}%")

            # Check B: semantic distillate vs real binary Lackey `decode` stage (untruncated, matched chunk_bytes)
            sem_dstl = td_p / f"{label}.sem.dstl"
            sem_sum = json.loads(subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm_sem,
                "--mode", "stream", "--threads", "1", "--chunk-bytes", str(cb),
                "--input", str(CORP / fname), "--out", str(sem_dstl),
                "--max-recs", "0",
            ], text=True))
            assert not sem_sum["truncated"], f"Check B trace truncated: {label}"
            fp_sem = parse_proj_footprint(subprocess.check_output([str(PROJECTORS), "footprint", str(sem_dstl)], text=True))
            use_stage_opt = ["--only", "decode"] if lk_sum["stage_recs"].get("decode", 0) > 1000 else []
            fp_lk = parse_proj_footprint(subprocess.check_output([str(PROJECTORS), "footprint"] + use_stage_opt + [str(lackey_dstl)], text=True))
            cc_sem_i9 = parse_proj_cache(subprocess.check_output([str(PROJECTORS), "cache", "--machine", "i9", str(sem_dstl)], text=True))
            cc_lk_i9 = parse_proj_cache(subprocess.check_output([str(PROJECTORS), "cache", "--machine", "i9"] + use_stage_opt + [str(lackey_dstl)], text=True))
            cc_sem_vm = parse_proj_cache(subprocess.check_output([str(PROJECTORS), "cache", "--machine", "vm", str(sem_dstl)], text=True))
            cc_lk_vm = parse_proj_cache(subprocess.check_output([str(PROJECTORS), "cache", "--machine", "vm"] + use_stage_opt + [str(lackey_dstl)], text=True))

            sem_all = fp_sem.get("ALL", {})
            lk_all = fp_lk.get("ALL", {})
            sem_lines = int(sem_all.get("lines", "0"))
            lk_lines = int(lk_all.get("lines", "0"))
            line_diff_pct = (sem_lines - lk_lines) / max(1, lk_lines) * 100.0
            row_b = {
                "label": label,
                "chunk_bytes": cb,
                "truncated": sem_sum["truncated"],
                "lackey_stage_isolated": bool(use_stage_opt),
                "sem_lines": sem_lines,
                "lk_lines": lk_lines,
                "line_diff_pct": round(line_diff_pct, 2),
                "sem_pages": int(sem_all.get("pages", "0")),
                "lk_pages": int(lk_all.get("pages", "0")),
                "sem_line_acc": int(sem_all.get("line_acc", "0")),
                "lk_line_acc": int(lk_all.get("line_acc", "0")),
                "sem_cold": int(sem_all.get("cold", "0")),
                "lk_cold": int(lk_all.get("cold", "0")),
                "sem_i9": cc_sem_i9.get("ALL", {}),
                "lk_i9": cc_lk_i9.get("ALL", {}),
                "sem_vm": cc_sem_vm.get("ALL", {}),
                "lk_vm": cc_lk_vm.get("ALL", {}),
                "sem_cost_ops": sem_sum["cost_ops"],
            }
            check_b_rows.append(row_b)
            print(f"    CHECK B: lines sem={sem_lines} lk={lk_lines} ({line_diff_pct:+.2f}%) (iso={row_b['lackey_stage_isolated']}) | acc sem={row_b['sem_line_acc']} lk={row_b['lk_line_acc']}")

    out_a = {"schema": "check-a-simulator-v2", "w5_commit": "cc8d2643", "rows": check_a_rows}
    out_b = {"schema": "check-b-semantic-vs-lackey-v2", "w5_commit": "cc8d2643", "rows": check_b_rows}
    (EV / "check_a_simulator.json").write_text(json.dumps(out_a, indent=2) + "\n")
    (EV / "check_b_semantic_vs_lackey.json").write_text(json.dumps(out_b, indent=2) + "\n")
    return out_a, out_b


def run_check_c() -> dict:
    print("=== CHECK C: Instrumentation Distortion (Uninstrumented vs Traced, w5=cc8d2643) ===")
    cg_cases = [
        ("w3_m3a_stream_t1_wd16", "w3", ["cg", "stream", "m3a_lin_composed", str(CORP / "cg_wd-16.json.gz"), "1048576", "1"]),
        ("w3_m3a_fresh_t1_wd16", "w3", ["cg", "fresh", "m3a_lin_composed", str(CORP / "cg_wd-16.json.gz"), "1048576", "1"]),
        ("w5_direct_1t_stream_wd16", "w5", ["cg", "stream", "w5_direct_1t", str(CORP / "cg_wd-16.json.gz"), "1048576", "1"]),
        ("w5_cand_stream_t4_wd16", "w5", ["cg", "stream", "w5_candidate", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
        ("w5_cand_fresh_t4_wd16", "w5", ["cg", "fresh", "w5_candidate", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
        ("w5_ht_stream_t4_wd16", "w5", ["cg", "stream", "w5_highthread", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
        ("w5_direct_1t_stream_src8", "w5", ["cg", "stream", "w5_direct_1t", str(CORP / "cg_source-8.tar.gz"), "1048576", "1"]),
        ("w5_direct_1t_stream_bin8", "w5", ["cg", "stream", "w5_direct_1t", str(CORP / "cg_binary-8.tar.gz"), "1048576", "1"]),
    ]
    cg_rows = []
    for label, key, args in cg_cases:
        u_cg, _ = run_cachegrind([str(UNINST[key])] + args)
        t_cg, _ = run_cachegrind([str(TRACED[key])] + args)
        d_ir_pct = (t_cg["Ir"] - u_cg["Ir"]) / max(1, u_cg["Ir"]) * 100.0
        d_d1_pct = (t_cg["D1m"] - u_cg["D1m"]) / max(1, u_cg["D1m"]) * 100.0
        d_ll_pct = (t_cg["LLdm"] - u_cg["LLdm"]) / max(1, u_cg["LLdm"]) * 100.0
        cg_rows.append({
            "label": label,
            "uninst": u_cg,
            "traced": t_cg,
            "ir_delta_pct": round(d_ir_pct, 4),
            "d1_delta_pct": round(d_d1_pct, 4),
            "ll_delta_pct": round(d_ll_pct, 4),
        })
        print(f"  CG [{label}]: Ir_delta={d_ir_pct:+.4f}% D1_delta={d_d1_pct:+.4f}% LL_delta={d_ll_pct:+.4f}%")

    # Shuffled paired wall-clock A/B (7 rounds, drop round 0)
    wall_cases = [
        ("w3_m3a_stream_t1_wd16", "w3", ["cg", "stream", "m3a_lin_composed", str(CORP / "cg_wd-16.json.gz"), "1048576", "1"]),
        ("w3_m3a_stream_t4_wd16", "w3", ["cg", "stream", "m3a_lin_composed", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
        ("w5_direct_1t_stream_wd16", "w5", ["cg", "stream", "w5_direct_1t", str(CORP / "cg_wd-16.json.gz"), "1048576", "1"]),
        ("w5_split_2t_stream_wd16", "w5", ["cg", "stream", "w5_split_direct_2t", str(CORP / "cg_wd-16.json.gz"), "1048576", "2"]),
        ("w5_ht_stream_t4_wd16", "w5", ["cg", "stream", "w5_highthread", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
        ("w5_ht_fresh_t4_wd16", "w5", ["cg", "fresh", "w5_highthread", str(CORP / "cg_wd-16.json.gz"), "1048576", "4"]),
    ]
    wall_rows = []
    env_ev = os.environ.copy()
    env_ev["UPIGZ_EVENTS"] = "1"
    for label, key, args in wall_cases:
        u_ms, t_ms, call_us, drop_us = [], [], [], []
        for r in range(7):
            order = [("u", UNINST[key], None), ("t", TRACED[key], env_ev)] if r % 2 == 0 else [("t", TRACED[key], env_ev), ("u", UNINST[key], None)]
            for kind, b, env_use in order:
                t0 = time.perf_counter()
                p = subprocess.run([str(b)] + args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env_use, check=True)
                ms = (time.perf_counter() - t0) * 1000.0
                if r == 0:
                    continue
                if kind == "u":
                    u_ms.append(ms)
                else:
                    t_ms.append(ms)
                    for ln in p.stderr.splitlines():
                        if ln.startswith("event "):
                            mc = re.search(r"call_us=([\d.]+)", ln)
                            md = re.search(r"drop_us=([\d.]+)", ln)
                            if mc:
                                call_us.append(float(mc.group(1)))
                            if md:
                                drop_us.append(float(md.group(1)))
        u_med = statistics.median(u_ms)
        t_med = statistics.median(t_ms)
        ratio = t_med / max(1e-9, u_med)
        wall_rows.append({
            "label": label,
            "uninst_med_ms": round(u_med, 3),
            "traced_med_ms": round(t_med, 3),
            "ratio_traced_over_uninst": round(ratio, 4),
            "event_call_med_us": round(statistics.median(call_us), 2) if call_us else None,
            "event_drop_med_us": round(statistics.median(drop_us), 2) if drop_us else None,
            "uninst_ms": [round(x, 3) for x in u_ms],
            "traced_ms": [round(x, 3) for x in t_ms],
        })
        print(f"  WALL [{label}]: uninst={u_med:.2f}ms traced={t_med:.2f}ms ratio={ratio:.4f}x call={wall_rows[-1]['event_call_med_us']}us drop={wall_rows[-1]['event_drop_med_us']}us")

    out = {"schema": "check-c-distortion-v1", "cachegrind": cg_rows, "wall_ab": wall_rows}
    (EV / "check_c_distortion.json").write_text(json.dumps(out, indent=2) + "\n")
    return out


def main() -> int:
    run_check_a_and_b()
    if "--skip-c" not in sys.argv:
        run_check_c()
    print(f"ALL VALIDATION EVIDENCE WRITTEN -> {EV}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
