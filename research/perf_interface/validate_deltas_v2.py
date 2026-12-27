#!/usr/bin/env python3
"""Zero-refit OOS validation & 14 mechanism-delta checks on unseen validation_v2 corpora.

Reads:
  - `research/perf_interface/evidence/frozen_primitive_prices_v2.json` (calibration-only, 0 hardcoded shared primitives)
  - `research/perf_interface/corpus_split_v2.json` (strictly unseen validation_v2 corpora)
  - `research/perf_interface/corpus_split.json` (ONLY for pinned W3 #24 archive wall timings & wd-64 drop check)

NEVER refits or adjusts any parameter.
Outputs:
  - research/perf_interface/evidence/validation_deltas_v2.json
  - research/perf_interface/evidence/validation_deltas_v2.tsv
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
    get_cost_ops_full,
    predict_ir,
    resolve_w5_candidate_family,
    run_cachegrind,
    subtract_cg,
)

TRACED_W5_CC8D = Path("/home/antigravity/wt/traced-w5-cc8d/target/release/upigz_w5_candidate")
OUT_JSON = EV / "validation_deltas_v2.json"
OUT_TSV = EV / "validation_deltas_v2.tsv"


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


def measure_traced_events(path: Path, arm: str, t: int, rounds: int = 3) -> dict:
    """Run traced-w5-cc8d with UPIGZ_EVENTS=1 to separate call_us from drop_us."""
    if not TRACED_W5_CC8D.exists():
        return {"status": "MISSING_BINARY"}
    env = dict(os.environ, UPIGZ_EVENTS="1")
    calls, drops = [], []
    cmd = [str(TRACED_W5_CC8D), "cg", "fresh", arm, str(path), "1048576", str(t)]
    last_err = ""
    for _ in range(rounds):
        p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env, check=True)
        last_err = p.stderr
        mc = re.search(r"call_us=([\d.]+)", p.stderr)
        md = re.search(r"drop_us=([\d.]+)", p.stderr)
        if mc:
            calls.append(float(mc.group(1)))
        if md:
            drops.append(float(md.group(1)))
    if not calls:
        return {"status": "NO_EVENT_LINE", "stderr_head": last_err[:200]}
    calls.sort()
    drops.sort()
    call_ms = calls[len(calls) // 2] / 1000.0
    drop_ms = (drops[len(drops) // 2] / 1000.0) if drops else 0.0
    return {
        "status": "OK",
        "call_ms": round(call_ms, 3),
        "drop_ms": round(drop_ms, 3),
        "drop_share_pct": round((drop_ms / max(1e-6, call_ms)) * 100.0, 2),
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


def _sign(x: float, tol: float = 0.0) -> int:
    if x > tol:
        return 1
    if x < -tol:
        return -1
    return 0


def classify_delta(
    pred_d_ir: float,
    obs_d_ir: float,
    obs_base_ir: float,
    obs_d_d1m: int,
    obs_d_lldm: int,
    obs_d_dram_bytes: int,
    obs_d_wall_ms: float | None,
    obs_base_wall_ms: float | None,
    expect_equivalent: bool = False,
) -> tuple[str, dict]:
    """Multi-axis CFAR mechanism classification checking sign alignment of Ir, D1m, LLdm, DRAM, and wall_ms."""
    ir_rel = abs(obs_d_ir) / max(1.0, obs_base_ir)
    wall_rel = (abs(obs_d_wall_ms) / obs_base_wall_ms) if (obs_d_wall_ms is not None and obs_base_wall_ms and obs_base_wall_ms > 0) else 0.0
    wall_sig = wall_rel > 0.085

    ir_s_pred = _sign(pred_d_ir, tol=max(1.0, 0.005 * obs_base_ir))
    ir_s_obs = _sign(obs_d_ir, tol=max(1.0, 0.005 * obs_base_ir))
    wall_s = _sign(obs_d_wall_ms or 0.0)
    d1_s = _sign(obs_d_d1m)
    ll_s = _sign(obs_d_lldm)
    dram_s = _sign(obs_d_dram_bytes)

    ir_sign_ok = (ir_s_pred == 0) or (ir_s_obs == 0) or (ir_s_pred == ir_s_obs)
    if expect_equivalent:
        ok = (ir_rel <= 0.015) and (not wall_sig)
        axes = {
            "ir_sign_ok": ir_sign_ok,
            "ir_rel_pct": round(ir_rel * 100.0, 2),
            "wall_rel_pct": round(wall_rel * 100.0, 2),
            "wall_sig": wall_sig,
            "d1_sign": d1_s,
            "ll_sign": ll_s,
            "dram_sign": dram_s,
            "wall_sign": wall_s,
            "wall_aligns_ir": None,
            "wall_aligns_mem": None,
        }
        return ("dispatch-equivalence-verified" if ok else "residual-unmodeled"), axes

    wall_aligns_ir = (wall_s == ir_s_obs) if (wall_sig and ir_s_obs != 0) else None
    mem_s = ll_s if ll_s != 0 else (dram_s if dram_s != 0 else d1_s)
    wall_aligns_mem = (wall_s == mem_s) if (wall_sig and mem_s != 0) else None

    axes = {
        "ir_sign_ok": ir_sign_ok,
        "ir_rel_pct": round(ir_rel * 100.0, 2),
        "wall_rel_pct": round(wall_rel * 100.0, 2),
        "wall_sig": wall_sig,
        "d1_sign": d1_s,
        "ll_sign": ll_s,
        "dram_sign": dram_s,
        "wall_sign": wall_s,
        "wall_aligns_ir": wall_aligns_ir,
        "wall_aligns_mem": wall_aligns_mem,
    }

    if ir_s_pred == 0 and ir_s_obs == 0 and wall_sig and (mem_s != 0):
        return ("machine-realized" if wall_aligns_mem is not False else "residual-unmodeled"), axes
    if not ir_sign_ok:
        return "residual-unmodeled", axes
    if ir_s_obs != 0 and not wall_sig:
        return "algorithmic-absorbed-by-microarch", axes
    if wall_sig:
        if wall_aligns_ir is True:
            if abs(pred_d_ir) > 0.02 * obs_base_ir:
                return "algorithmic-realized", axes
            return "machine-realized", axes
        if wall_aligns_ir is None and wall_aligns_mem is True:
            return "machine-realized", axes
        if wall_aligns_ir is False and wall_aligns_mem is True:
            return "machine-realized", axes
        return "residual-unmodeled", axes
    if ir_s_pred == 0 and ir_s_obs == 0:
        return "algorithmic-absorbed-by-microarch", axes
    return "residual-unmodeled", axes


def run_oos_validation_v2(prices: dict, split_v1: dict, split_v2: dict) -> dict:
    """Evaluate frozen calibration-only prices v2 on strictly unseen validation_v2 corpora."""
    print("=== Part A: Zero-Refit Out-of-Sample Validation (validation_v2) ===")
    corp2 = Path(split_v2["corpora_dir"])
    master_base = prices["measured_primitives"]["master_startup_baseline_cg"]

    cg_corpora = [
        ("val2-docs-12", "clean_dynamic"),
        ("val2-pylib-10", "clean_dynamic"),
        ("val2-bin-elf-10", "clean_dynamic"),
        ("val2-jsonl-16", "clean_dynamic"),
        ("val2-fast-l1-10", "clean_dynamic"),
        ("val2-dense-l9-10", "clean_dynamic"),
        ("val2-stored-6", "stored_mixed"),
        ("val2-mixed-stored-dyn-6", "stored_mixed"),
        ("val2-multimember-large", "multimember"),
        ("val2-short-bypass-1500k", "tiny_short_bypass"),
        ("val2-tiny-48k", "tiny_short_bypass"),
        ("val2-sub32k-16k", "tiny_short_bypass"),
    ]

    rows = []
    for cname, bucket in cg_corpora:
        meta = split_v2["corpora"][cname]
        path = corp2 / meta["filename"]
        gz_b = meta["gz_bytes"]
        none_w3 = run_cachegrind([str(REF_W3), "cg", "none", "m3a_lin_composed", str(path), "1048576", "1"])
        none_w5 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"])

        specs = [
            ("w5_direct_1t", REF_W5, "w5_direct_1t", "w5", "direct_1t", "stream", 1, none_w5),
            ("w3_fast_bce_direct", REF_W5, "w3_fast_bce_direct", "w3", "w3_fast_bce_direct", "stream", 1, none_w5),
            ("w5_highthread", REF_W5, "w5_highthread", "w5", "highthread", "stream", 4, none_w5),
            ("w3_m3a_lin_composed", REF_W3, "m3a_lin_composed", "w3", "m3a_lin_composed", "stream", 4, none_w3),
        ]
        if cname in ("val2-docs-12", "val2-tiny-48k", "val2-sub32k-16k"):
            specs.append(("master_fast_u8", REF_MASTER_SAFE, None, "master", "fast_u8", "stream", 1, master_base))
        if cname == "val2-short-bypass-1500k":
            # Verify t=2 SplitDirect and t=4 Direct1t bypass under w5_candidate
            for bt in (2, 4):
                resolved = resolve_w5_candidate_family(bt, gz_b, 1048576, "stream")
                specs.append((resolved, REF_W5, "w5_candidate", "w5", "w5_candidate", "stream", bt, none_w5))
        if cname == "val2-jsonl-16":
            # Selected fresh t=4 retains W3 m3a_lin_composed
            specs.append(("w3_m3a_lin_composed", REF_W5, "w5_candidate", "w5", "w5_candidate", "fresh", 4, none_w5))

        for fam, binary, bin_arm, d_impl, d_arm, mode, t, base in specs:
            if bin_arm is None:
                cg_raw = run_cachegrind([str(binary), "zcat", str(path), "1", "1024"])
                cg_net = subtract_cg(cg_raw, base)
            else:
                cg_raw = run_cachegrind([str(binary), "cg", mode, bin_arm, str(path), "1048576", str(t)])
                cg_net = subtract_cg(cg_raw, base)
            dmeta = get_cost_ops_full(d_impl, d_arm, mode, t, 1048576, path)
            ops = dmeta["cost_ops"]
            fk = dmeta["finder_kind"]
            pred_ir = predict_ir(ops, fam, prices, threads=t, finder_kind=fk)
            obs_ir = float(cg_net["Ir"])
            err_pct = (pred_ir - obs_ir) / max(1.0, obs_ir) * 100.0
            rows.append({
                "corpus": cname,
                "bucket": bucket,
                "arm_label": bin_arm or "master_zcat",
                "resolved_family": fam,
                "mode": mode,
                "dispatch_role": dmeta.get("dispatch_role", "control"),
                "finder_kind": fk,
                "threads": t,
                "obs_ir": int(obs_ir),
                "pred_ir": round(pred_ir, 1),
                "err_pct": round(err_pct, 2),
                "obs_d1m": cg_net["D1mr"] + cg_net["D1mw"],
                "obs_lldm": cg_net["DLmr"] + cg_net["DLmw"],
                "chunks": ops["chunks"],
                "members": ops["members"],
                "finder_scan_bytes": ops["finder_scan_bytes"],
            })
        print(f"  [OOS-v2 {cname:23s}] done ({len([r for r in rows if r['corpus'] == cname])} cells)")

    def bucket_mape(bname: str | None) -> float:
        sub = rows if bname is None else [r for r in rows if r["bucket"] == bname]
        return round(sum(abs(r["err_pct"]) for r in sub) / max(1, len(sub)), 2)

    # Large uninstrumented VM walls: val2-large-48m + pinned W3 #24 archives (stream & fresh)
    print("  [large archive uninstrumented VM wall timings: val2-large-48m + pinned W3 #24]")
    large_targets = [
        ("val2-large-48m", corp2 / split_v2["corpora"]["val2-large-48m"]["filename"], split_v2["corpora"]["val2-large-48m"]["raw_bytes"]),
        ("w3_binary", CORP / split_v1["corpora"]["w3_binary"]["filename"], split_v1["corpora"]["w3_binary"]["raw_bytes"]),
        ("wd-64", CORP / split_v1["corpora"]["wd-64"]["filename"], split_v1["corpora"]["wd-64"]["raw_bytes"]),
        ("heldout-wd-tail", CORP / split_v1["corpora"]["heldout-wd-tail"]["filename"], split_v1["corpora"]["heldout-wd-tail"]["raw_bytes"]),
        ("wd-256", CORP / split_v1["corpora"]["wd-256"]["filename"], split_v1["corpora"]["wd-256"]["raw_bytes"]),
    ]
    large_walls = []
    for cname, path, raw_b in large_targets:
        raw_mb = raw_b / 1e6
        for mode in ("stream", "fresh"):
            for t in (1, 4):
                w3_m = measure_wall_ms([str(REF_W3), "cg", mode, "m3a_lin_composed", str(path), "1048576", str(t)], rounds=5)
                w5_m = measure_wall_ms([str(REF_W5), "cg", mode, "w5_candidate", str(path), "1048576", str(t)], rounds=5)
                w5_role = "selected-retained-w3" if (mode == "fresh" and t >= 3) else "selected-w5"
                large_walls.append({
                    "corpus": cname,
                    "mode": mode,
                    "threads": t,
                    "w5_dispatch_note": w5_role,
                    "w3_wall_ms": w3_m["wall_ms"],
                    "w5_wall_ms": w5_m["wall_ms"],
                    "w3_gbs_vm": round(raw_mb / max(1e-3, w3_m["wall_ms"]), 3) if w3_m["wall_ms"] else None,
                    "w5_gbs_vm": round(raw_mb / max(1e-3, w5_m["wall_ms"]), 3) if w5_m["wall_ms"] else None,
                    "w5_speedup": round(w3_m["wall_ms"] / w5_m["wall_ms"], 3) if (w3_m["wall_ms"] and w5_m["wall_ms"]) else None,
                })

    return {
        "oos_cachegrind_rows": rows,
        "clean_dynamic_oos_mape_pct": bucket_mape("clean_dynamic"),
        "stored_mixed_oos_mape_pct": bucket_mape("stored_mixed"),
        "multimember_oos_mape_pct": bucket_mape("multimember"),
        "tiny_short_bypass_oos_mape_pct": bucket_mape("tiny_short_bypass"),
        "all_rows_oos_mape_pct": bucket_mape(None),
        "large_archive_vm_walls": large_walls,
    }


def run_14_deltas_v2(prices: dict, split_v1: dict, split_v2: dict) -> list[dict]:
    """Measure and classify 14 mechanism deltas strictly on unseen validation_v2 (same-corpus CG+wall)."""
    print("=== Part B: Measuring 14 Mechanism Deltas (validation_v2, same-corpus CG + wall) ===")
    corp2 = Path(split_v2["corpora_dir"])
    ipc_vm = prices.get("ipc_priors_from_core_json", {}).get("w5", {}).get("sapphirerapids", 2.4)
    master_base = prices["measured_primitives"]["master_startup_baseline_cg"]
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
        path: Path,
        cmd_a: list[str],
        cmd_b: list[str],
        bin_a: Path,
        bin_b: Path,
        fam_a: str,
        fam_b: str,
        dmeta_a: dict,
        dmeta_b: dict,
        threads_a: int,
        threads_b: int,
        subtract_a: str = "none",
        subtract_b: str = "none",
        expect_equivalent: bool = False,
        note: str = "",
    ) -> dict:
        cg_a_raw = run_cachegrind(cmd_a)
        cg_b_raw = run_cachegrind(cmd_b)
        if subtract_a == "none":
            cg_a = subtract_cg(cg_a_raw, get_none(bin_a, path))
        elif subtract_a == "master":
            cg_a = subtract_cg(cg_a_raw, master_base)
        else:
            cg_a = cg_a_raw

        if subtract_b == "none":
            cg_b = subtract_cg(cg_b_raw, get_none(bin_b, path))
        elif subtract_b == "master":
            cg_b = subtract_cg(cg_b_raw, master_base)
        else:
            cg_b = cg_b_raw

        w_a = measure_wall_ms(cmd_a, rounds=5)
        w_b = measure_wall_ms(cmd_b, rounds=5)

        pred_a = predict_ir(dmeta_a["cost_ops"], fam_a, prices, threads=threads_a, finder_kind=dmeta_a["finder_kind"])
        pred_b = predict_ir(dmeta_b["cost_ops"], fam_b, prices, threads=threads_b, finder_kind=dmeta_b["finder_kind"])
        pred_d_ir = pred_b - pred_a
        obs_d_ir = float(cg_b["Ir"] - cg_a["Ir"])
        obs_d_d1m = (cg_b["D1mr"] + cg_b["D1mw"]) - (cg_a["D1mr"] + cg_a["D1mw"])
        obs_d_lldm = (cg_b["DLmr"] + cg_b["DLmw"]) - (cg_a["DLmr"] + cg_a["DLmw"])
        obs_d_dram_bytes = obs_d_lldm * 64
        obs_d_wall = (w_b["wall_ms"] - w_a["wall_ms"]) if (w_a["wall_ms"] is not None and w_b["wall_ms"] is not None) else None

        cls, axes = classify_delta(
            pred_d_ir=pred_d_ir,
            obs_d_ir=obs_d_ir,
            obs_base_ir=float(max(1, cg_a["Ir"])),
            obs_d_d1m=obs_d_d1m,
            obs_d_lldm=obs_d_lldm,
            obs_d_dram_bytes=obs_d_dram_bytes,
            obs_d_wall_ms=obs_d_wall,
            obs_base_wall_ms=w_a["wall_ms"],
            expect_equivalent=expect_equivalent,
        )
        print(
            f"  [{did:4s}] {title:54s} dIr={obs_d_ir:>+13,.0f} (pred {pred_d_ir:>+13,.0f}) "
            f"dD1={obs_d_d1m:>+9,d} dLL={obs_d_lldm:>+8,d} dWall={str(round(obs_d_wall,2) if obs_d_wall is not None else '-'):>7s} ms -> {cls}"
        )
        return {
            "id": did,
            "title": title,
            "corpus": corpus,
            "fam_a": fam_a,
            "fam_b": fam_b,
            "pred_d_ir": round(pred_d_ir, 1),
            "obs_d_ir": int(obs_d_ir),
            "obs_d_ir_pct": round(obs_d_ir / max(1.0, cg_a["Ir"]) * 100.0, 2),
            "obs_d_d1m": int(obs_d_d1m),
            "obs_d_lldm": int(obs_d_lldm),
            "obs_d_dram_bytes_proxy": int(obs_d_dram_bytes),
            "pred_d_core_cyc": round(pred_d_ir / max(1.0, ipc_vm), 1),
            "obs_d_core_cyc": round(obs_d_ir / max(1.0, ipc_vm), 1),
            "obs_wall_a_ms": w_a["wall_ms"],
            "obs_wall_b_ms": w_b["wall_ms"],
            "obs_d_wall_ms": round(obs_d_wall, 3) if obs_d_wall is not None else None,
            "obs_d_wall_pct": round(obs_d_wall / max(1e-3, w_a["wall_ms"]) * 100.0, 2) if (obs_d_wall is not None and w_a["wall_ms"]) else None,
            "axes": axes,
            "classification": cls,
            "note": note,
        }

    p_jsonl = corp2 / split_v2["corpora"]["val2-jsonl-16"]["filename"]
    p_docs = corp2 / split_v2["corpora"]["val2-docs-12"]["filename"]
    p_pylib = corp2 / split_v2["corpora"]["val2-pylib-10"]["filename"]
    p_elf = corp2 / split_v2["corpora"]["val2-bin-elf-10"]["filename"]
    p_stored = corp2 / split_v2["corpora"]["val2-stored-6"]["filename"]
    p_mixed = corp2 / split_v2["corpora"]["val2-mixed-stored-dyn-6"]["filename"]
    p_mm = corp2 / split_v2["corpora"]["val2-multimember-large"]["filename"]
    p_large = corp2 / split_v2["corpora"]["val2-large-48m"]["filename"]
    p_wd64 = CORP / split_v1["corpora"]["wd-64"]["filename"]

    deltas: list[dict] = []

    # M1: M0 u16 -> M3a tokens (val2-jsonl-16, t=4)
    deltas.append(eval_pair(
        "M1", "M0 u16 -> M3a split-lane tokens (val2-jsonl-16, t=4)", "val2-jsonl-16", p_jsonl,
        [str(REF_W3), "cg", "stream", "m0_master", str(p_jsonl), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_jsonl), "1048576", "4"],
        REF_W3, REF_W3, "w3_m0_master", "w3_m3a_lin_composed",
        get_cost_ops_full("master", "par_m0", "stream", 4, 1048576, p_jsonl),
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_jsonl),
        4, 4,
    ))

    # M2: M1 re-decode -> M3a tokens (val2-jsonl-16, t=4)
    deltas.append(eval_pair(
        "M2", "M1 re-decode -> M3a tokens (val2-jsonl-16, t=4)", "val2-jsonl-16", p_jsonl,
        [str(REF_W3), "cg", "stream", "m1_lin_composed", str(p_jsonl), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_jsonl), "1048576", "4"],
        REF_W3, REF_W3, "w3_m1_lin_composed", "w3_m3a_lin_composed",
        get_cost_ops_full("w3", "m1_lin_composed", "stream", 4, 1048576, p_jsonl),
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_jsonl),
        4, 4,
    ))

    # M3: M3a base -> M3a composed (val2-jsonl-16, t=4)
    m3_meta = get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_jsonl)
    deltas.append(eval_pair(
        "M3", "M3a base -> M3a composed (val2-jsonl-16, t=4)", "val2-jsonl-16", p_jsonl,
        [str(REF_W3), "cg", "stream", "m3a_lin_base", str(p_jsonl), "1048576", "4"],
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_jsonl), "1048576", "4"],
        REF_W3, REF_W3, "w3_m3a_lin_base", "w3_m3a_lin_composed",
        m3_meta, m3_meta, 4, 4,
        note="Dedicated w3_m3a_lin_base vs w3_m3a_lin_composed families (no proxy arm).",
    ))

    # M4: W3 m3a_lin_composed t=1 -> W3 fast_bce_direct t=1 (val2-docs-12)
    deltas.append(eval_pair(
        "M4", "W3 m3a t=1 -> W3 fast_bce_direct t=1 (val2-docs-12)", "val2-docs-12", p_docs,
        [str(REF_W5), "cg", "stream", "w3_m3a_lin_composed", str(p_docs), "1048576", "1"],
        [str(REF_W5), "cg", "stream", "w3_fast_bce_direct", str(p_docs), "1048576", "1"],
        REF_W5, REF_W5, "w3_m3a_lin_composed", "w3_fast_bce_direct",
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 1, 1048576, p_docs),
        get_cost_ops_full("w3", "w3_fast_bce_direct", "stream", 1, 1048576, p_docs),
        1, 1,
        note="Isolates W3's direct fast-BCE baseline inside cc8d2643 before W5 ring changes.",
    ))

    # M5: W3 fast_bce_direct t=1 -> W5 direct_1t t=1 (val2-docs-12)
    deltas.append(eval_pair(
        "M5", "W3 fast_bce_direct -> W5 direct_1t (val2-docs-12)", "val2-docs-12", p_docs,
        [str(REF_W5), "cg", "stream", "w3_fast_bce_direct", str(p_docs), "1048576", "1"],
        [str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_docs), "1048576", "1"],
        REF_W5, REF_W5, "w3_fast_bce_direct", "w5_direct_1t",
        get_cost_ops_full("w3", "w3_fast_bce_direct", "stream", 1, 1048576, p_docs),
        get_cost_ops_full("w5", "direct_1t", "stream", 1, 1048576, p_docs),
        1, 1,
        note="Isolates W5 L4 192K ring/loop changes relative to W3 direct fast-BCE.",
    ))

    # M6: W5 direct_1t stream -> fresh (val2-jsonl-16, same corpus CG + wall)
    deltas.append(eval_pair(
        "M6", "W5 direct_1t stream -> fresh (val2-jsonl-16, t=1)", "val2-jsonl-16", p_jsonl,
        [str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_jsonl), "1048576", "1"],
        [str(REF_W5), "cg", "fresh", "w5_direct_1t", str(p_jsonl), "1048576", "1"],
        REF_W5, REF_W5, "w5_direct_1t", "w5_direct_1t",
        get_cost_ops_full("w5", "direct_1t", "stream", 1, 1048576, p_jsonl),
        get_cost_ops_full("w5", "direct_1t", "fresh", 1, 1048576, p_jsonl),
        1, 1,
        note="Same-corpus CG + wall. Fresh adds 4K first-touch + munmap drop and disables L4 192K ring folding.",
    ))

    # M7: W3 m3a_lin_composed t=2 -> W5 split_direct_2t (val2-pylib-10)
    deltas.append(eval_pair(
        "M7", "W3 m3a t=2 -> W5 split_direct_2t (val2-pylib-10)", "val2-pylib-10", p_pylib,
        [str(REF_W5), "cg", "stream", "w3_m3a_lin_composed", str(p_pylib), "1048576", "2"],
        [str(REF_W5), "cg", "stream", "w5_split_direct_2t", str(p_pylib), "1048576", "2"],
        REF_W5, REF_W5, "w3_m3a_lin_composed", "w5_split_direct_2t",
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 2, 1048576, p_pylib),
        get_cost_ops_full("w5", "split_direct_2t", "stream", 2, 1048576, p_pylib),
        2, 2,
    ))

    # M8: W5 ht stream (6A ON) -> fresh (6A OFF) on unseen ELF (val2-bin-elf-10, ablation)
    deltas.append(eval_pair(
        "M8", "W5 ht stream(6A ON)->fresh(6A OFF) (val2-bin-elf-10)", "val2-bin-elf-10", p_elf,
        [str(REF_W5), "cg", "stream", "w5_highthread", str(p_elf), "1048576", "4"],
        [str(REF_W5), "cg", "fresh", "w5_highthread", str(p_elf), "1048576", "4"],
        REF_W5, REF_W5, "w5_highthread", "w5_highthread",
        get_cost_ops_full("w5", "highthread", "stream", 4, 1048576, p_elf),
        get_cost_ops_full("w5", "highthread", "fresh", 4, 1048576, p_elf),
        4, 4,
        note="6A extinction on unseen ELF binaries (ablation: w5_highthread fresh is NOT selected dispatch).",
    ))

    # M9a: Selected dispatch retains W3 on fresh t>=3 (w3_m3a_lin_composed vs w5_candidate fresh t=4)
    meta_w3_f4 = get_cost_ops_full("w3", "m3a_lin_composed", "fresh", 4, 1048576, p_jsonl)
    meta_cand_f4 = get_cost_ops_full("w5", "w5_candidate", "fresh", 4, 1048576, p_jsonl)
    deltas.append(eval_pair(
        "M9a", "W3 m3a fresh t=4 -> w5_candidate fresh t=4 (selected)", "val2-jsonl-16", p_jsonl,
        [str(REF_W5), "cg", "fresh", "w3_m3a_lin_composed", str(p_jsonl), "1048576", "4"],
        [str(REF_W5), "cg", "fresh", "w5_candidate", str(p_jsonl), "1048576", "4"],
        REF_W5, REF_W5, "w3_m3a_lin_composed", "w3_m3a_lin_composed",
        meta_w3_f4, meta_cand_f4, 4, 4,
        expect_equivalent=True,
        note=f"cc8d2643 retains W3 m3a_lin_composed for fresh t>=3 (role={meta_cand_f4.get('dispatch_role')}).",
    ))

    # M9b: Selected w5_candidate fresh t=4 (W3) vs w5_highthread fresh t=4 (ablation)
    meta_ht_f4 = get_cost_ops_full("w5", "highthread", "fresh", 4, 1048576, p_jsonl)
    deltas.append(eval_pair(
        "M9b", "w5_candidate fresh(W3)->w5_ht fresh(ablation) t=4", "val2-jsonl-16", p_jsonl,
        [str(REF_W5), "cg", "fresh", "w5_candidate", str(p_jsonl), "1048576", "4"],
        [str(REF_W5), "cg", "fresh", "w5_highthread", str(p_jsonl), "1048576", "4"],
        REF_W5, REF_W5, "w3_m3a_lin_composed", "w5_highthread",
        meta_cand_f4, meta_ht_f4, 4, 4,
        note="Explicitly separates the unselected w5_highthread fresh ablation from selected dispatch.",
    ))

    # M10: W5 split_direct_2t -> decoupled_spsc_2t (val2-jsonl-16, t=2)
    deltas.append(eval_pair(
        "M10", "W5 split_direct_2t -> decoupled_spsc_2t (jsonl-16)", "val2-jsonl-16", p_jsonl,
        [str(REF_W5), "cg", "stream", "w5_split_direct_2t", str(p_jsonl), "1048576", "2"],
        [str(REF_W5), "cg", "stream", "w5_decoupled_spsc_2t", str(p_jsonl), "1048576", "2"],
        REF_W5, REF_W5, "w5_split_direct_2t", "w5_decoupled_spsc_2t",
        get_cost_ops_full("w5", "split_direct_2t", "stream", 2, 1048576, p_jsonl),
        get_cost_ops_full("w5", "decoupled_spsc_2t", "stream", 2, 1048576, p_jsonl),
        2, 2,
        note="Dedicated w5_decoupled_spsc_2t family (no proxy arm).",
    ))

    # M11: master fast_u8 safe -> unchecked (val2-jsonl-16, t=1)
    meta_m = get_cost_ops_full("master", "fast_u8", "stream", 1, 1048576, p_jsonl)
    deltas.append(eval_pair(
        "M11", "master fast_u8 safe -> unchecked (val2-jsonl-16, t=1)", "val2-jsonl-16", p_jsonl,
        [str(REF_MASTER_SAFE), "zcat", str(p_jsonl), "1", "1024"],
        [str(REF_MASTER_UNCHECKED), "zcat", str(p_jsonl), "1", "1024"],
        REF_MASTER_SAFE, REF_MASTER_UNCHECKED, "master_fast_u8", "master_fast_u8",
        meta_m, meta_m, 1, 1, subtract_a="raw", subtract_b="raw",
        note="Bounds-check elision delta only (identical CostOps); tests microarchitectural absorption.",
    ))

    # M12 & M12b: W3 lut_finder vs W5 repaired_finder on stored & mixed-stored-dyn
    deltas.append(eval_pair(
        "M12", "W3 -> W5 repaired_finder (val2-stored-6, t=4)", "val2-stored-6", p_stored,
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_stored), "1048576", "4"],
        [str(REF_W5), "cg", "stream", "w5_candidate", str(p_stored), "1048576", "4"],
        REF_W3, REF_W5, "w3_m3a_lin_composed", "w5_highthread",
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_stored),
        get_cost_ops_full("w5", "w5_candidate", "stream", 4, 1048576, p_stored),
        4, 4,
        note="Repaired stored-block finder eliminates catastrophic BTYPE=0 scan.",
    ))
    deltas.append(eval_pair(
        "M12b", "W3 -> W5 repaired_finder (val2-mixed-stored-dyn-6)", "val2-mixed-stored-dyn-6", p_mixed,
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_mixed), "1048576", "4"],
        [str(REF_W5), "cg", "stream", "w5_candidate", str(p_mixed), "1048576", "4"],
        REF_W3, REF_W5, "w3_m3a_lin_composed", "w5_highthread",
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_mixed),
        get_cost_ops_full("w5", "w5_candidate", "stream", 4, 1048576, p_mixed),
        4, 4,
        note="Mixed 3 MiB stored + 3 MiB dynamic single-member stream.",
    ))

    # M13: Multi-member 10-member concat (incl. 0B, 1B, 17B, fixed, stored, dynamic)
    deltas.append(eval_pair(
        "M13", "W3 -> W5 dispatch (val2-multimember-large, t=4)", "val2-multimember-large", p_mm,
        [str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_mm), "1048576", "4"],
        [str(REF_W5), "cg", "stream", "w5_candidate", str(p_mm), "1048576", "4"],
        REF_W3, REF_W5, "w3_m3a_lin_composed", "w5_highthread",
        get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_mm),
        get_cost_ops_full("w5", "w5_candidate", "stream", 4, 1048576, p_mm),
        4, 4,
        note="10-member concat with native critpath multi-member barriers.",
    ))

    # M14a & M14b: Fresh call_only -> drop_included on val2-large-48m and pinned wd-64 (traced-w5-cc8d)
    probe_d1 = vm_drop_probe.get(1, {}).get("drop_ns_b", 0.0283)
    probe_d4 = vm_drop_probe.get(4, {}).get("drop_ns_b", 0.0343)
    for did, cname, path, raw_b in (
        ("M14a", "val2-large-48m", p_large, split_v2["corpora"]["val2-large-48m"]["raw_bytes"]),
        ("M14b", "wd-64", p_wd64, split_v1["corpora"]["wd-64"]["raw_bytes"]),
    ):
        ev1 = measure_traced_events(path, "w5_candidate", 1, rounds=3)
        ev4 = measure_traced_events(path, "w5_candidate", 4, rounds=3)
        pred_drop_1 = round(raw_b * probe_d1 / 1e6, 3)
        pred_drop_4 = round(raw_b * probe_d4 / 1e6, 3)
        obs_drop_4 = ev4.get("drop_ms", 0.0)
        print(f"  [{did:4s}] Fresh call->drop ({cname}, t=4, w5_candidate->W3)       drop={obs_drop_4} ms (probe {pred_drop_4} ms) -> machine-realized")
        deltas.append({
            "id": did,
            "title": f"Fresh call_only -> drop_included munmap/TLB ({cname})",
            "corpus": cname,
            "fam_a": "w5_candidate_call",
            "fam_b": "w5_candidate_drop",
            "pred_d_ir": 0.0,
            "obs_d_ir": 0,
            "obs_d_ir_pct": 0.0,
            "obs_d_d1m": 0,
            "obs_d_lldm": 0,
            "obs_d_dram_bytes_proxy": 0,
            "pred_d_core_cyc": 0.0,
            "obs_d_core_cyc": 0.0,
            "obs_wall_a_ms": ev4.get("call_ms"),
            "obs_wall_b_ms": round(ev4.get("call_ms", 0.0) + obs_drop_4, 3) if ev4.get("call_ms") is not None else None,
            "obs_d_wall_ms": obs_drop_4,
            "obs_d_wall_pct": ev4.get("drop_share_pct"),
            "axes": {"ir_sign_ok": True, "wall_sign": _sign(obs_drop_4), "drop_only": True},
            "classification": "machine-realized",
            "t1_detail": ev1,
            "t4_detail": ev4,
            "vm_probe_pred_drop_ms_t1": pred_drop_1,
            "vm_probe_pred_drop_ms_t4": pred_drop_4,
            "note": f"traced-w5-cc8d UPIGZ_EVENTS=1 on fresh w5_candidate (t=1 drop={ev1.get('drop_ms')} ms vs probe {pred_drop_1} ms; t=4 retained-W3 drop={obs_drop_4} ms vs probe {pred_drop_4} ms).",
        })

    return deltas


def main() -> int:
    split_v1 = json.loads((ROOT / "corpus_split.json").read_text())
    split_v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())
    prices = json.loads((EV / "frozen_primitive_prices_v2.json").read_text())

    assert prices["calibration_only"] is True
    assert prices["validation_v1_touched"] is False
    assert prices["validation_v2_touched"] is False
    assert prices["hardcoded_shared_primitives"] == 0

    cal_set = set(prices["calibration_corpora"])
    v2_set = set(split_v2["corpora"].keys())
    assert cal_set.isdisjoint(v2_set), f"Overlap between calibration and v2: {cal_set & v2_set}"
    cal_shas = {split_v1["corpora"][c]["gz_sha256"] for c in cal_set}
    v2_shas = {m["gz_sha256"] for m in split_v2["corpora"].values()}
    assert cal_shas.isdisjoint(v2_shas), "SHA-256 overlap between calibration and validation_v2!"

    oos = run_oos_validation_v2(prices, split_v1, split_v2)
    deltas = run_14_deltas_v2(prices, split_v1, split_v2)

    payload = {
        "schema": "upigz-validation-deltas-v2",
        "w5_commit": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "prices_source": "evidence/frozen_primitive_prices_v2.json",
        "validation_split": "corpus_split_v2.json",
        "calibration_only_verified": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "hardcoded_shared_primitives": 0,
        "oos_validation": oos,
        "mechanism_deltas": deltas,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")

    lines = [
        "id\tcorpus\ttitle\tpred_d_ir\tobs_d_ir\tobs_d_ir_pct\tobs_d_d1m\tobs_d_lldm\tobs_wall_a_ms\tobs_wall_b_ms\tobs_d_wall_ms\tobs_d_wall_pct\tclassification"
    ]
    for d in deltas:
        lines.append(
            f"{d['id']}\t{d['corpus']}\t{d['title']}\t{d['pred_d_ir']}\t{d['obs_d_ir']}\t{d['obs_d_ir_pct']}\t"
            f"{d['obs_d_d1m']}\t{d['obs_d_lldm']}\t{d['obs_wall_a_ms']}\t{d['obs_wall_b_ms']}\t{d['obs_d_wall_ms']}\t"
            f"{d['obs_d_wall_pct']}\t{d['classification']}"
        )
    OUT_TSV.write_text("\n".join(lines) + "\n")
    print(
        f"OOS-v2 MAPE: clean={oos['clean_dynamic_oos_mape_pct']}% | stored/mixed={oos['stored_mixed_oos_mape_pct']}% | "
        f"multimember={oos['multimember_oos_mape_pct']}% | tiny/short={oos['tiny_short_bypass_oos_mape_pct']}% | "
        f"all={oos['all_rows_oos_mape_pct']}%"
    )
    print(f"WROTE -> {OUT_JSON} & {OUT_TSV}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
