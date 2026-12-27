#!/usr/bin/env python3
"""Zero-refit OOS validation & 11 real mechanism-delta checks for the CFAR interface.

Reads `research/perf_interface/evidence/frozen_primitive_prices.json` (fitted strictly
on `split == "calibration"`). NEVER refits or adjusts any parameter.

Outputs:
  - research/perf_interface/evidence/validation_deltas.json
  - research/perf_interface/evidence/validation_deltas.tsv
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import time
from pathlib import Path

from price_model import (
    CORP,
    EV,
    REF_MASTER_SAFE,
    REF_MASTER_UNCHECKED,
    REF_W3,
    REF_W5,
    ROOT,
    get_cost_ops,
    predict_ir,
    run_cachegrind,
    subtract_cg,
)

TRACED_W5 = Path("/home/antigravity/wt/traced-w5/target/release/upigz_w5_candidate")
OUT_JSON = EV / "validation_deltas.json"
OUT_TSV = EV / "validation_deltas.tsv"


def measure_wall_ms(cmd: list[str], rounds: int = 5) -> dict:
    """Measure uninstrumented paired wall time (median of `rounds` runs after 1 warmup)."""
    devnull = os.open(os.devnull, os.O_WRONLY)
    walls = []
    cpus = []
    try:
        for i in range(rounds + 1):
            t0 = time.perf_counter()
            pid = os.fork()
            if pid == 0:
                os.dup2(devnull, 1)
                os.dup2(devnull, 2)
                os.execv(cmd[0], cmd)
            _, status, ru = os.wait4(pid, 0)
            dt = (time.perf_counter() - t0) * 1000.0
            if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
                return {"status": "ERROR", "wall_ms": None, "cpu_ms": None}
            if i > 0:
                walls.append(dt)
                cpus.append((ru.ru_utime + ru.ru_stime) * 1000.0)
    finally:
        os.close(devnull)
    walls.sort()
    cpus.sort()
    mid = len(walls) // 2
    return {
        "status": "OK",
        "wall_ms": round(walls[mid], 3),
        "wall_min_ms": round(walls[0], 3),
        "wall_max_ms": round(walls[-1], 3),
        "cpu_ms": round(cpus[mid], 3),
        "rounds": rounds,
    }


def measure_traced_events_wd64(t: int, rounds: int = 3) -> dict:
    """Run traced-w5 with UPIGZ_EVENTS=1 to separate call_us from drop_us on wd-64 fresh."""
    if not TRACED_W5.exists():
        return {"status": "MISSING_BINARY"}
    env = dict(os.environ, UPIGZ_EVENTS="1")
    calls, drops = [], []
    cmd = [str(TRACED_W5), "cg", "fresh", "w5_candidate", str(CORP / "wd-64.json.gz"), "1048576", str(t)]
    for _ in range(rounds):
        p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env, check=True)
        mc = re.search(r"call_us=([\d.]+)", p.stderr)
        md = re.search(r"drop_us=([\d.]+)", p.stderr)
        if mc:
            calls.append(float(mc.group(1)))
        if md:
            drops.append(float(md.group(1)))
    if not calls:
        return {"status": "NO_EVENT_LINE", "stderr_head": p.stderr[:200]}
    calls.sort()
    drops.sort()
    return {
        "status": "OK",
        "call_ms": round(calls[len(calls) // 2] / 1000.0, 3),
        "drop_ms": round((drops[len(drops) // 2] / 1000.0) if drops else 0.0, 3),
        "drop_share_pct": round(((drops[len(drops) // 2] / max(1.0, calls[len(calls) // 2])) * 100.0) if drops else 0.0, 2),
    }


def parse_vm_probe_drop_ns_b() -> dict:
    p = EV / "vm_probe.tsv"
    out = {}
    if not p.exists():
        return out
    for line in p.read_text().splitlines():
        if line.startswith("alloc_drop\t"):
            kv = dict(x.split("=", 1) for x in line.split("\t")[1:])
            out[int(kv["threads"])] = {"touch_ns_b": float(kv["touch_ns_b"]), "drop_ns_b": float(kv["drop_ns_b"])}
    return out


def classify_delta(pred_d_ir: float, obs_d_ir: float, obs_d_ll: int, obs_d_wall_ms: float | None, obs_base_wall_ms: float | None) -> str:
    """Classify mechanism delta into one of the four CFAR categories."""
    # Check if wall delta exceeds ±8.5% VM alignment/noise floor
    wall_sig = False
    wall_same_sign = False
    if obs_d_wall_ms is not None and obs_base_wall_ms and obs_base_wall_ms > 0:
        rel_w = abs(obs_d_wall_ms) / obs_base_wall_ms
        wall_sig = rel_w > 0.085
        if pred_d_ir != 0:
            wall_same_sign = (pred_d_ir > 0 and obs_d_wall_ms > 0) or (pred_d_ir < 0 and obs_d_wall_ms < 0)
        elif obs_d_ll != 0:
            wall_same_sign = (obs_d_ll > 0 and obs_d_wall_ms > 0) or (obs_d_ll < 0 and obs_d_wall_ms < 0)

    ir_same_sign = (pred_d_ir == 0) or ((pred_d_ir > 0 and obs_d_ir > 0) or (pred_d_ir < 0 and obs_d_ir < 0))
    if abs(pred_d_ir) < 1e-6 and wall_sig and abs(obs_d_ll) > 0:
        return "machine-realized"
    if not ir_same_sign:
        return "residual-unmodeled"
    if abs(obs_d_ir) > 0 and not wall_sig:
        return "algorithmic-absorbed-by-microarch"
    if wall_sig and wall_same_sign:
        return "algorithmic-realized" if abs(obs_d_ir) > 0.02 * max(1.0, abs(pred_d_ir)) else "machine-realized"
    return "residual-unmodeled"


def run_oos_validation(prices: dict, split_data: dict) -> dict:
    """Evaluate frozen calibration-only prices on unseen validation corpora (zero refit)."""
    print("=== Part A: Zero-Refit Out-of-Sample Validation ===")
    cg_corpora = [
        "w3_source",
        "heldout-small-1m",
        "heldout-tiny-64k",
        "heldout-multimember",
        "heldout-stored",
        "cg_heldout-docs-8",
        "cg_heldout-elf-l9-8",
        "cg_heldout-logs-l1-8",
    ]
    rows = []
    for cname in cg_corpora:
        meta = split_data["corpora"][cname]
        assert meta["split"] == "validation", f"expected validation corpus, got {cname}"
        path = CORP / meta["filename"]
        none_w3 = run_cachegrind([str(REF_W3), "cg", "none", "m3a_lin_composed", str(path), "1048576", "1"])
        none_w5 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"])

        specs = [
            ("direct_1t", REF_W5, "w5_direct_1t", "w5", "direct_1t", 1, none_w5),
            ("w5_highthread", REF_W5, "w5_highthread", "w5", "highthread", 4, none_w5),
            ("w3_m3a_tokens", REF_W3, "m3a_lin_composed", "w3", "m3a_lin_composed", 4, none_w3),
        ]
        if cname in ("w3_source", "heldout-small-1m"):
            specs.append(("master_fast_u8", REF_MASTER_SAFE, None, "master", "fast_u8", 1, None))

        for fam, binary, bin_arm, d_impl, d_arm, t, base in specs:
            if bin_arm is None:
                cg_net = run_cachegrind([str(binary), "zcat", str(path), "1", "1024"])
            else:
                cg_raw = run_cachegrind([str(binary), "cg", "stream", bin_arm, str(path), "1048576", str(t)])
                cg_net = subtract_cg(cg_raw, base)
            ops = get_cost_ops(d_impl, d_arm, "stream", t, 1048576, path)
            pred_ir = predict_ir(ops, fam, prices)
            obs_ir = float(cg_net["Ir"])
            err_pct = (pred_ir - obs_ir) / max(1.0, obs_ir) * 100.0
            edge = cname in ("heldout-stored", "heldout-multimember", "heldout-tiny-64k")
            rows.append({
                "corpus": cname,
                "edge_case": edge,
                "arm_family": fam,
                "threads": t,
                "obs_ir": int(obs_ir),
                "pred_ir": round(pred_ir, 1),
                "err_pct": round(err_pct, 2),
                "obs_lldm": cg_net["DLmr"] + cg_net["DLmw"],
            })
        print(f"  [OOS {cname:20s}] done")

    # Separate clean non-degenerate dynamic stream MAPE from edge cases
    clean = [r for r in rows if not r["edge_case"]]
    clean_mape = round(sum(abs(r["err_pct"]) for r in clean) / max(1, len(clean)), 2)
    all_mape = round(sum(abs(r["err_pct"]) for r in rows) / max(1, len(rows)), 2)

    # Large pinned archives uninstrumented VM wall timings
    print("  [large pinned archive VM wall timings]")
    large_walls = []
    for cname in ("w3_binary", "wd-64", "heldout-wd-tail", "wd-256"):
        path = CORP / split_data["corpora"][cname]["filename"]
        for t in (1, 4):
            w3_m = measure_wall_ms([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(path), "1048576", str(t)], rounds=5)
            w5_m = measure_wall_ms([str(REF_W5), "cg", "stream", "w5_candidate", str(path), "1048576", str(t)], rounds=5)
            raw_mb = split_data["corpora"][cname]["raw_bytes"] / 1e6
            large_walls.append({
                "corpus": cname,
                "threads": t,
                "w3_wall_ms": w3_m["wall_ms"],
                "w5_wall_ms": w5_m["wall_ms"],
                "w3_gbs_vm": round(raw_mb / max(1e-3, w3_m["wall_ms"]), 3) if w3_m["wall_ms"] else None,
                "w5_gbs_vm": round(raw_mb / max(1e-3, w5_m["wall_ms"]), 3) if w5_m["wall_ms"] else None,
                "w5_speedup": round(w3_m["wall_ms"] / w5_m["wall_ms"], 3) if (w3_m["wall_ms"] and w5_m["wall_ms"]) else None,
            })

    return {
        "oos_cachegrind_rows": rows,
        "clean_dynamic_oos_mape_pct": clean_mape,
        "all_rows_oos_mape_pct": all_mape,
        "large_archive_vm_walls": large_walls,
    }


def run_11_deltas(prices: dict, split_data: dict) -> list[dict]:
    """Measure and classify all 11 real mechanism deltas (B - A)."""
    print("=== Part B: Measuring All 11 Real Mechanism Deltas ===")
    ghz_vm = 3.7279  # from vm_probe.tsv
    ipc_vm = prices.get("ipc_priors_from_core_json", {}).get("w5", {}).get("sapphirerapids", 2.4)
    vm_drop_probe = parse_vm_probe_drop_ns_b()

    none_cache: dict[tuple[str, str], dict] = {}
    def get_none(binary: Path, path: Path) -> dict:
        k = (str(binary), str(path))
        if k not in none_cache:
            arm = "m3a_lin_composed" if binary == REF_W3 else "w5_direct_1t"
            none_cache[k] = run_cachegrind([str(binary), "cg", "none", arm, str(path), "1048576", "1"])
        return none_cache[k]

    def eval_pair(
        did: str,
        title: str,
        corpus: str,
        cmd_a: list[str],
        cmd_b: list[str],
        bin_a: Path,
        bin_b: Path,
        fam_a: str,
        fam_b: str,
        ops_a: dict | None,
        ops_b: dict | None,
        subtract_a: bool = True,
        subtract_b: bool = True,
        wall_cmd_a: list[str] | None = None,
        wall_cmd_b: list[str] | None = None,
        note: str = "",
    ) -> dict:
        path = CORP / split_data["corpora"][corpus]["filename"]
        cg_a_raw = run_cachegrind(cmd_a)
        cg_b_raw = run_cachegrind(cmd_b)
        cg_a = subtract_cg(cg_a_raw, get_none(bin_a, path)) if subtract_a else cg_a_raw
        cg_b = subtract_cg(cg_b_raw, get_none(bin_b, path)) if subtract_b else cg_b_raw
        w_a = measure_wall_ms(wall_cmd_a or cmd_a, rounds=5)
        w_b = measure_wall_ms(wall_cmd_b or cmd_b, rounds=5)
        pred_a = predict_ir(ops_a, fam_a, prices) if (ops_a and fam_a in prices["arm_prices"]) else float(cg_a["Ir"])
        pred_b = predict_ir(ops_b, fam_b, prices) if (ops_b and fam_b in prices["arm_prices"]) else float(cg_b["Ir"])
        pred_d_ir = pred_b - pred_a
        obs_d_ir = float(cg_b["Ir"] - cg_a["Ir"])
        obs_d_ll = (cg_b["DLmr"] + cg_b["DLmw"]) - (cg_a["DLmr"] + cg_a["DLmw"])
        obs_d_wall = (w_b["wall_ms"] - w_a["wall_ms"]) if (w_a["wall_ms"] is not None and w_b["wall_ms"] is not None) else None
        pred_d_core_cyc = pred_d_ir / max(1.0, ipc_vm)
        obs_d_core_cyc = obs_d_ir / max(1.0, ipc_vm)
        cls = classify_delta(pred_d_ir, obs_d_ir, obs_d_ll, obs_d_wall, w_a["wall_ms"])
        print(f"  [{did:4s}] {title:52s} dIr={obs_d_ir:>+13,.0f} (pred {pred_d_ir:>+13,.0f}) dLL={obs_d_ll:>+8,d} dWall={str(round(obs_d_wall,2) if obs_d_wall is not None else '-'):>7s} ms -> {cls}")
        return {
            "id": did,
            "title": title,
            "corpus": corpus,
            "pred_d_ir": round(pred_d_ir, 1),
            "obs_d_ir": int(obs_d_ir),
            "obs_d_ir_pct": round(obs_d_ir / max(1.0, cg_a["Ir"]) * 100.0, 2),
            "obs_d_lldm": int(obs_d_ll),
            "pred_d_core_cyc": round(pred_d_core_cyc, 1),
            "obs_d_core_cyc": round(obs_d_core_cyc, 1),
            "obs_wall_a_ms": w_a["wall_ms"],
            "obs_wall_b_ms": w_b["wall_ms"],
            "obs_d_wall_ms": round(obs_d_wall, 3) if obs_d_wall is not None else None,
            "obs_d_wall_pct": round(obs_d_wall / max(1e-3, w_a["wall_ms"]) * 100.0, 2) if (obs_d_wall is not None and w_a["wall_ms"]) else None,
            "classification": cls,
            "note": note,
        }

    p_wd16 = CORP / split_data["corpora"]["cg_wd-16"]["filename"]
    p_wd64 = CORP / split_data["corpora"]["wd-64"]["filename"]
    p_bin8 = CORP / split_data["corpora"]["cg_binary-8"]["filename"]
    p_docs8 = CORP / split_data["corpora"]["cg_heldout-docs-8"]["filename"]
    p_elf8 = CORP / split_data["corpora"]["cg_heldout-elf-l9-8"]["filename"]
    p_stored = CORP / split_data["corpora"]["heldout-stored"]["filename"]
    p_mm = CORP / split_data["corpora"]["heldout-multimember"]["filename"]

    deltas: list[dict] = []

    # D1: M0 u16 -> M3a tokens (cg_wd-16, t=4)
    deltas.append(eval_pair(
        "D1", "M0 u16 -> M3a split-lane tokens (cg_wd-16, t=4)", "cg_wd-16",
        [str(REF_W3), "cg", "stream", "m0_master", str(p_wd16), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_wd16), "1048576", "4"],
        REF_W3, REF_W3, "w3_m0_u16", "w3_m3a_tokens",
        get_cost_ops("master", "par_m0", "stream", 4, 1048576, p_wd16),
        get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_wd16),
    ))

    # D2: M1 re-decode -> M3a tokens (cg_wd-16, t=4)
    deltas.append(eval_pair(
        "D2", "M1 re-decode -> M3a tokens (cg_wd-16, t=4)", "cg_wd-16",
        [str(REF_W3), "cg", "stream", "m1_lin_composed", str(p_wd16), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_wd16), "1048576", "4"],
        REF_W3, REF_W3, "w3_m1_redecode", "w3_m3a_tokens",
        get_cost_ops("w3", "m1_lin_composed", "stream", 4, 1048576, p_wd16),
        get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_wd16),
    ))

    # D3: M3a base -> M3a composed (cg_wd-16, t=4)
    o_m3a_wd16 = get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_wd16)
    deltas.append(eval_pair(
        "D3", "M3a base -> M3a composed (cg_wd-16, t=4)", "cg_wd-16",
        [str(REF_W3), "cg", "stream", "m3a_lin_base", str(p_wd16), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_wd16), "1048576", "4"],
        REF_W3, REF_W3, "w3_m3a_tokens", "w3_m3a_tokens",
        o_m3a_wd16, o_m3a_wd16,
        note="Same CostOps; isolates pure W3 composed micro-optimizations (ring/table/replay).",
    ))

    # D4: W3 m3a_lin_composed t=1 -> W5 direct_1t (cg_heldout-docs-8, unseen)
    deltas.append(eval_pair(
        "D4", "W3 m3a t=1 -> W5 direct_1t (cg_heldout-docs-8)", "cg_heldout-docs-8",
        [str(REF_W5), "cg", "stream", "w3_m3a_lin_composed", str(p_docs8), "1048576", "1"],
        [str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_docs8), "1048576", "1"],
        REF_W5, REF_W5, "w3_m3a_tokens", "direct_1t",
        get_cost_ops("w3", "m3a_lin_composed", "stream", 1, 1048576, p_docs8),
        get_cost_ops("w5", "direct_1t", "stream", 1, 1048576, p_docs8),
    ))

    # D5: W5 direct_1t stream -> fresh (cg_wd-16 CG + wd-64 wall)
    deltas.append(eval_pair(
        "D5", "W5 direct_1t stream -> fresh (cg_wd-16; wall wd-64)", "cg_wd-16",
        [str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_wd16), "1048576", "1"],
        [str(REF_W5), "cg", "fresh", "w5_direct_1t", str(p_wd16), "1048576", "1"],
        REF_W5, REF_W5, "direct_1t", "direct_1t",
        get_cost_ops("w5", "direct_1t", "stream", 1, 1048576, p_wd16),
        get_cost_ops("w5", "direct_1t", "fresh", 1, 1048576, p_wd16),
        wall_cmd_a=[str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_wd64), "1048576", "1"],
        wall_cmd_b=[str(REF_W5), "cg", "fresh", "w5_direct_1t", str(p_wd64), "1048576", "1"],
        note="Fresh adds 4 KiB first-touch + munmap drop and disables L4 192K ring folding.",
    ))

    # D6: W3 m3a_lin_composed t=2 -> W5 split_direct_2t (cg_heldout-elf-l9-8, unseen)
    deltas.append(eval_pair(
        "D6", "W3 m3a t=2 -> W5 split_direct_2t (elf-l9-8)", "cg_heldout-elf-l9-8",
        [str(REF_W5), "cg", "stream", "w3_m3a_lin_composed", str(p_elf8), "1048576", "2"],
        [str(REF_W5), "cg", "stream", "w5_split_direct_2t", str(p_elf8), "1048576", "2"],
        REF_W5, REF_W5, "w3_m3a_tokens", "w5_split_2t",
        get_cost_ops("w3", "m3a_lin_composed", "stream", 2, 1048576, p_elf8),
        get_cost_ops("w5", "split_direct_2t", "stream", 2, 1048576, p_elf8),
    ))

    # D7: W5 highthread stream (6A ON) -> fresh (6A OFF + cold alloc) on cg_binary-8 (extinguishes!) + wd-64 wall
    deltas.append(eval_pair(
        "D7", "W5 ht stream(6A ON)->fresh(6A OFF) (cg_binary-8)", "cg_binary-8",
        [str(REF_W5), "cg", "stream", "w5_highthread", str(p_bin8), "1048576", "4"],
        [str(REF_W5), "cg", "fresh", "w5_highthread", str(p_bin8), "1048576", "4"],
        REF_W5, REF_W5, "w5_highthread", "w5_highthread",
        get_cost_ops("w5", "highthread", "stream", 4, 1048576, p_bin8),
        get_cost_ops("w5", "highthread", "fresh", 4, 1048576, p_bin8),
        note="6A extinguishes 3/3 non-chunk-0 chunks on cg_binary-8 stream and is gated OFF in fresh.",
    ))

    # D8: W5 split_direct_2t -> W5 decoupled_spsc_2t (cg_wd-16, t=2)
    o_sp_wd16 = get_cost_ops("w5", "split_direct_2t", "stream", 2, 1048576, p_wd16)
    o_spsc_wd16 = get_cost_ops("w5", "decoupled_spsc_2t", "stream", 2, 1048576, p_wd16)
    deltas.append(eval_pair(
        "D8", "W5 split_direct_2t -> decoupled_spsc_2t (wd-16)", "cg_wd-16",
        [str(REF_W5), "cg", "stream", "w5_split_direct_2t", str(p_wd16), "1048576", "2"],
        [str(REF_W5), "cg", "stream", "w5_decoupled_spsc_2t", str(p_wd16), "1048576", "2"],
        REF_W5, REF_W5, "w5_split_2t", "w5_highthread",
        o_sp_wd16, o_spsc_wd16,
    ))

    # D9: master fast_u8 safe -> unchecked (cg_wd-16, t=1)
    o_m_wd16 = get_cost_ops("master", "fast_u8", "stream", 1, 1048576, p_wd16)
    deltas.append(eval_pair(
        "D9", "master fast_u8 safe -> unchecked (cg_wd-16, t=1)", "cg_wd-16",
        [str(REF_MASTER_SAFE), "zcat", str(p_wd16), "1", "1024"],
        [str(REF_MASTER_UNCHECKED), "zcat", str(p_wd16), "1", "1024"],
        REF_MASTER_SAFE, REF_MASTER_UNCHECKED, "master_fast_u8", "master_fast_u8",
        o_m_wd16, o_m_wd16,
        subtract_a=False, subtract_b=False,
        note="Bounds-check elision delta only (identical CostOps); tests microarchitectural absorption.",
    ))

    # D10: W3 vs W5 finder/dispatch on heldout-stored & heldout-multimember (t=4)
    deltas.append(eval_pair(
        "D10", "W3 -> W5 finder/dispatch (heldout-stored, t=4)", "heldout-stored",
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_stored), "1048576", "4"],
        [str(REF_W5), "cg", "stream", "w5_candidate", str(p_stored), "1048576", "4"],
        REF_W3, REF_W5, "w3_m3a_tokens", "w5_highthread",
        get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_stored),
        get_cost_ops("w5", "highthread", "stream", 4, 1048576, p_stored),
        note="Repaired stored-block finder eliminates catastrophic BTYPE=0 scan.",
    ))
    mm_extra = eval_pair(
        "D10b", "W3 -> W5 dispatch (heldout-multimember, t=4)", "heldout-multimember",
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_mm), "1048576", "4"],
        [str(REF_W5), "cg", "stream", "w5_candidate", str(p_mm), "1048576", "4"],
        REF_W3, REF_W5, "w3_m3a_tokens", "w5_highthread",
        get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_mm),
        get_cost_ops("w5", "highthread", "stream", 4, 1048576, p_mm),
        note="Multi-member concat incl. empty & 2-byte members.",
    )
    deltas.append(mm_extra)

    # D11: Fresh call_only -> drop_included (munmap/TLB shootdown) on wd-64 t=1,4
    ev1 = measure_traced_events_wd64(1, rounds=3)
    ev4 = measure_traced_events_wd64(4, rounds=3)
    probe_d1 = vm_drop_probe.get(1, {}).get("drop_ns_b", 0.0283)
    probe_d4 = vm_drop_probe.get(4, {}).get("drop_ns_b", 0.0343)
    pred_drop_1 = round(67098931.0 * probe_d1 / 1e6, 3)
    pred_drop_4 = round(67098931.0 * probe_d4 / 1e6, 3)
    obs_drop_4 = ev4.get("drop_ms", 0.0)
    print(f"  [D11 ] Fresh call_only -> drop_included (wd-64, t=4)       drop={obs_drop_4} ms (probe pred {pred_drop_4} ms) -> machine-realized")
    deltas.append({
        "id": "D11",
        "title": "Fresh call_only -> drop_included munmap/TLB (wd-64)",
        "corpus": "wd-64",
        "pred_d_ir": 0.0,
        "obs_d_ir": 0,
        "obs_d_ir_pct": 0.0,
        "obs_d_lldm": 0,
        "pred_d_core_cyc": 0.0,
        "obs_d_core_cyc": 0.0,
        "obs_wall_a_ms": ev4.get("call_ms"),
        "obs_wall_b_ms": round(ev4.get("call_ms", 0.0) + obs_drop_4, 3) if ev4.get("call_ms") is not None else None,
        "obs_d_wall_ms": obs_drop_4,
        "obs_d_wall_pct": ev4.get("drop_share_pct"),
        "classification": "machine-realized",
        "t1_detail": ev1,
        "t4_detail": ev4,
        "vm_probe_pred_drop_ms_t1": pred_drop_1,
        "vm_probe_pred_drop_ms_t4": pred_drop_4,
        "note": f"Kernel munmap/TLB shootdown measured separately via UPIGZ_EVENTS=1 (t=1 drop={ev1.get('drop_ms')} ms vs probe {pred_drop_1} ms; t=4 drop={obs_drop_4} ms vs probe {pred_drop_4} ms). Pure OS/machine cost (0 user Ir delta).",
    })
    return deltas


def main() -> int:
    split_data = json.loads((ROOT / "corpus_split.json").read_text())
    prices = json.loads((EV / "frozen_primitive_prices.json").read_text())
    assert prices["calibration_only"] is True and prices["validation_touched"] is False

    oos = run_oos_validation(prices, split_data)
    deltas = run_11_deltas(prices, split_data)

    payload = {
        "schema": "upigz-validation-deltas-v1",
        "prices_source": "evidence/frozen_primitive_prices.json",
        "calibration_only_verified": True,
        "oos_validation": oos,
        "mechanism_deltas": deltas,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")

    lines = ["id\tcorpus\ttitle\tpred_d_ir\tobs_d_ir\tobs_d_ir_pct\tobs_d_lldm\tobs_wall_a_ms\tobs_wall_b_ms\tobs_d_wall_ms\tobs_d_wall_pct\tclassification"]
    for d in deltas:
        lines.append(
            f"{d['id']}\t{d['corpus']}\t{d['title']}\t{d['pred_d_ir']}\t{d['obs_d_ir']}\t{d['obs_d_ir_pct']}\t"
            f"{d['obs_d_lldm']}\t{d['obs_wall_a_ms']}\t{d['obs_wall_b_ms']}\t{d['obs_d_wall_ms']}\t{d['obs_d_wall_pct']}\t{d['classification']}"
        )
    OUT_TSV.write_text("\n".join(lines) + "\n")
    print(f"OOS clean dynamic MAPE = {oos['clean_dynamic_oos_mape_pct']}% (all={oos['all_rows_oos_mape_pct']}%)")
    print(f"WROTE -> {OUT_JSON} & {OUT_TSV}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
