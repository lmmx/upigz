#!/usr/bin/env python3
"""Reconcile W3 and W5 (`cc8d2643`) i9-10900K forecasts under identical CFAR boundaries.

Reads:
  - research/perf_interface/corpus_split.json (5 calibration + 12 v1 validation corpora)
  - research/perf_interface/evidence/frozen_primitive_prices_v2.json (0 hardcoded shared primitives)
  - research/perf_interface/evidence/projections/{footprint,cache,latency,core,compute,combine,critpath,active_workers_vm}.json
  - research/perf_interface/evidence/w3_i9_oos_readout.json (SEPARATELY LABELLED OOS readout of 832366c2 vs CP4 63f6fc5a; NO REFIT!)
  - Historical W3 baseline: /home/antigravity/wt/ref-synthesis/research/cost_model/baseline_predictions.json (5cd0cf17)
  - Historical W5 CP3b baseline: /home/antigravity/wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json (449f26f8)
  - Closed W5 CP4/CP5 reconciliation: /home/antigravity/wt/ref-w5-pricing-closed/research/w5_pricing/data/cp4_i9_reconciliation.json (822fc917 / 9252e8d9)

Produces:
  - research/perf_interface/evidence/reconciliation.json
  - research/perf_interface/RECONCILIATION.md
  - research/perf_interface/i9_calibration/predictions_frozen.json (schema upigz-i9-cal-frozen-predictions-v2)
  - research/perf_interface/i9_calibration/predictions_frozen.tsv

CRITICAL DISCIPLINE:
  - I9_PARAMS is NOT refitted on the 832366c2 overnight W3 i9 receipt.
  - `w5_candidate` fresh `t>=3` (`C >= 2*cb`) retains W3 `m3a_lin_composed` (`dispatch_role="selected"`).
  - `w5_highthread` fresh is priced strictly as an explicit `dispatch_role="ablation"`.
  - Five boundaries remain strictly separated: `streaming`, `fresh_4k_call`, `fresh_4k_drop`,
    `fresh_thp_call`, and `fresh_thp_drop`.
"""
from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

from price_model import predict_ir, resolve_w5_candidate_family

ROOT = Path(__file__).resolve().parent
EV = ROOT / "evidence"
PROJ = EV / "projections"
CAL_DIR = ROOT / "i9_calibration"
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
CORP = Path("/home/antigravity/upigz-perf-corpora")

W3_BASELINE_JSON = Path("/home/antigravity/wt/ref-synthesis/research/cost_model/baseline_predictions.json")
W5_BASELINE_JSON = Path("/home/antigravity/wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json")
W5_CLOSED_RECON_JSON = Path("/home/antigravity/wt/ref-w5-pricing-closed/research/w5_pricing/data/cp4_i9_reconciliation.json")
W3_I9_OOS_JSON = EV / "w3_i9_oos_readout.json"
PRICES_V2_JSON = EV / "frozen_primitive_prices_v2.json"

PROVISIONAL_LABEL = "PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2)"
RESOLUTION_BAND = 0.085  # ±8.5% branch-alignment resolution floor (mibz2 / latency.rs)


# Identical UNREFIT hardware boundary parameters (verbatim from CP4 63f6fc5a).
# [low_perf, central, high_perf] tuples propagate uncertainty from the 7 unidentified i9 params.
I9_PARAMS = {
    "cpu_name": "Intel Core i9-10900K (Comet Lake-S, 10C/20T, 20 MiB L3, DDR4-3200)",
    "physical_cores": 10,
    "logical_threads": 20,
    "ghz_1core": 5.2,
    "ghz_all_core": 4.9,
    "smt_gain": 1.22,
    "dram_rw_gbs": {"low": 32.0, "central": 35.0, "high": 38.0},
    "l1_hit_cyc": 4.0,
    "l2_hit_cyc": 12.0,
    "l3_hit_cyc": 55.0,
    "dram_lat_cyc": 200.0,
    "dram_exposed": {"low": 1.00, "central": 0.45, "high": 0.131},
    "coherence_ns": {"low": 80.0, "central": 40.0, "high": 25.0},
    "pf_4k_lock_ns": {"opt": 100.0, "mid": 300.0, "pess": 600.0},
    "thp_ns_per_b": {"low": 0.045, "central": 0.015, "high": 0.008},
    "hugetlb_ns_per_b": {"low": 0.015, "central": 0.008, "high": 0.005},
    "munmap_ns_per_b": {"low": 0.070, "central": 0.045, "high": 0.025},
    "spawn_us_per_worker": 20.0,
    "lock_us_per_chunk": 1.5,
}


def parse_core_summary(core_json: dict) -> dict:
    """Extract per-implementation representative llvm-mca-18 loop metrics for skylake & sapphirerapids."""
    out = {}
    for impl_k, info in core_json.items():
        out[impl_k] = {}
        for cpu in ("skylake", "sapphirerapids"):
            tsv = info["models"].get(cpu, {}).get("tsv", "")
            rows = []
            lines = [l for l in tsv.splitlines() if l.strip()]
            if len(lines) >= 2:
                hdr = lines[0].split("\t")
                for line in lines[1:]:
                    parts = line.split("\t")
                    if len(parts) < 12:
                        continue
                    row = {hdr[i]: parts[i] for i in range(min(len(hdr), len(parts)))}
                    try:
                        row["insns_per_iter_f"] = float(row.get("insns_per_iter", "0"))
                        row["estimate_f"] = float(row.get("estimate", "0"))
                        row["mca_cycles_f"] = float(row.get("mca_cycles", "0"))
                    except ValueError:
                        continue
                    rows.append(row)
            prefixes = {
                "master": ("<upigz::fast::Decoder>", "upigz::par::"),
                "w3": ("upigz_integration_candidate::", "<upigz_integration_candidate::"),
                "w5": ("upigz_w5_candidate::", "<upigz_w5_candidate::"),
            }
            want_pfx = prefixes.get(impl_k, ())
            dec_rows = [r for r in rows if any(r.get("function", "").startswith(p) for p in want_pfx)]
            cand_rows = dec_rows if dec_rows else rows
            primary = max(cand_rows, key=lambda r: r.get("insns_per_iter_f", 0.0)) if cand_rows else None
            eff_ipc = round(primary["insns_per_iter_f"] / primary["estimate_f"], 3) if (primary and primary.get("estimate_f", 0.0) > 0) else None
            ht_ipc = eff_ipc
            if impl_k == "w5":
                tok_rows = [r for r in rows if "TokenDecoder" in r.get("function", "") and "body_tokens" in r.get("function", "")]
                if tok_rows:
                    tp = max(tok_rows, key=lambda r: r.get("insns_per_iter_f", 0.0))
                    if tp.get("estimate_f", 0.0) > 0:
                        ht_ipc = round(tp["insns_per_iter_f"] / tp["estimate_f"], 3)
            fast_u8_ipc = eff_ipc
            if impl_k == "master":
                u8_rows = [r for r in rows if "run::<u8>" in r.get("function", "")]
                if u8_rows:
                    up = max(u8_rows, key=lambda r: r.get("insns_per_iter_f", 0.0))
                    if up.get("estimate_f", 0.0) > 0:
                        fast_u8_ipc = round(up["insns_per_iter_f"] / up["estimate_f"], 3)
            out[impl_k][cpu] = {
                "rows": len(rows),
                "primary_function": primary.get("function", "") if primary else "",
                "insns_per_iter": primary.get("insns_per_iter_f") if primary else None,
                "mca_cycles": primary.get("mca_cycles_f") if primary else None,
                "estimate_cycles": primary.get("estimate_f") if primary else None,
                "effective_ipc": eff_ipc,
                "highthread_ipc": ht_ipc,
                "fast_u8_ipc": fast_u8_ipc,
                "bottleneck": primary.get("bottleneck", "") if primary else "",
            }
    return out


def extract_cost_ops_all(split_data: dict) -> dict:
    """Collect exact distillate CostOps for all 17 corpora across master, w3, and w5 (cc8d2643)."""
    out = {}
    configs = [
        ("master", "fast_u8", "stream", 1),
        ("master", "par_m0", "stream", 4),
        ("w3", "w3_fast_bce_direct", "stream", 1),
        ("w3", "m3a_lin_composed", "stream", 4),
        ("w3", "m3a_lin_composed", "fresh", 4),
        ("w5", "direct_1t", "stream", 1),
        ("w5", "direct_1t", "fresh", 1),
        ("w5", "split_direct_2t", "stream", 2),
        ("w5", "split_direct_2t", "fresh", 2),
        ("w5", "highthread", "stream", 4),
        ("w5", "highthread", "fresh", 4),
    ]
    with tempfile.TemporaryDirectory() as td:
        dag_p = Path(td) / "x.dag"
        for cname, meta in split_data["corpora"].items():
            path = CORP / meta["filename"]
            out[cname] = {"meta": meta, "arms": {}}
            for impl_k, arm, mode, t in configs:
                key = f"{impl_k}_{arm}_{mode}"
                cmd = [
                    str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                    "--threads", str(t), "--chunk-bytes", "1048576",
                    "--input", str(path), "--dag-out", str(dag_p),
                ]
                r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                if r.returncode != 0:
                    out[cname]["arms"][key] = {"status": "REJECTED", "reason": r.stderr.strip()[:200]}
                    continue
                d = json.loads(r.stdout)
                chunks = d.get("chunks", [])
                out[cname]["arms"][key] = {
                    "status": "OK",
                    "cost_ops": d["cost_ops"],
                    "finder_kind": d.get("finder_kind", "none"),
                    "dispatch_role": d.get("dispatch_role", "control"),
                    "resolved_impl": d.get("resolved_impl", impl_k),
                    "resolved_arm": d.get("resolved_arm", arm),
                    "n_chunks": len(chunks),
                    "win_coh_lines": sum(c["win_coh_lines"] for c in chunks),
                    "tok_coh_lines": sum(c["tok_coh_lines"] for c in chunks),
                    "extinct_6a_chunks": d["cost_ops"]["extinct_6a_chunks"],
                    "exact_verified": d["exact_verified"],
                }
    return out


def arm_family_for(impl_k: str, arm: str) -> str:
    m = {
        ("master", "fast_u8"): "master_fast_u8",
        ("master", "par_m0"): "w3_m0_master",
        ("w3", "w3_fast_bce_direct"): "w3_fast_bce_direct",
        ("w3", "m3a_lin_composed"): "w3_m3a_lin_composed",
        ("w5", "direct_1t"): "w5_direct_1t",
        ("w5", "split_direct_2t"): "w5_split_direct_2t",
        ("w5", "highthread"): "w5_highthread",
    }
    return m[(impl_k, arm)]


def effective_ipc_for(impl_k: str, arm: str, core_summary: dict, cpu: str) -> float:
    cs = core_summary.get(impl_k, {}).get(cpu, {})
    if impl_k == "master" and arm == "fast_u8":
        ipc_raw = cs.get("fast_u8_ipc")
    elif impl_k == "w5" and arm in ("highthread", "split_direct_2t", "decoupled_spsc_2t"):
        ipc_raw = cs.get("highthread_ipc")
    else:
        ipc_raw = cs.get("effective_ipc")
    if ipc_raw is None or ipc_raw <= 0:
        return 2.0
    return round(max(1.2, min(3.5, ipc_raw)), 3)


def cache_miss_rates_per_byte(cache_json: dict, cname: str, impl_k: str, arm: str, mode: str) -> dict:
    raw_by_key = {
        "master_fast_u8_stream_src_small": 860160.0,
        "w3_m3a_comp_stream_src_small": 860160.0,
        "w3_fast_bce_direct_stream_src_small": 860160.0,
        "w5_direct_1t_stream_src_small": 860160.0,
        "w3_m3a_comp_stream_bin8": 8388608.0,
        "w5_ht_stream_bin8": 8388608.0,
        "w5_ht_fresh_bin8": 8388608.0,
        "w5_cand_fresh_bin8": 8388608.0,
        "w5_ht_stream_stored": 4194304.0,
        "w5_ht_stream_multimember": 2097154.0,
    }
    key = None
    if cname == "source-small":
        if impl_k == "master" and arm == "fast_u8":
            key = "master_fast_u8_stream_src_small"
        elif impl_k == "w3" and arm == "w3_fast_bce_direct":
            key = "w3_fast_bce_direct_stream_src_small"
        elif impl_k == "w3":
            key = "w3_m3a_comp_stream_src_small"
        elif arm == "direct_1t":
            key = "w5_direct_1t_stream_src_small"
    elif cname == "cg_binary-8":
        if impl_k == "w3" and mode == "stream":
            key = "w3_m3a_comp_stream_bin8"
        elif impl_k == "w5" and arm == "highthread":
            key = "w5_ht_fresh_bin8" if mode == "fresh" else "w5_ht_stream_bin8"
    elif cname == "heldout-stored" and impl_k == "w5" and arm == "highthread" and mode == "stream":
        key = "w5_ht_stream_stored"
    elif cname == "heldout-multimember" and impl_k == "w5" and arm == "highthread" and mode == "stream":
        key = "w5_ht_stream_multimember"

    if key is None or key not in cache_json:
        if impl_k == "master" and arm == "fast_u8":
            key = "master_fast_u8_stream_cal_wd2"
        elif impl_k == "master":
            key = "master_par_m0_fresh_t4_cb128k_cal_wd2" if mode == "fresh" else "master_par_m0_stream_t4_cb128k_cal_wd2"
        elif impl_k == "w3" and arm == "w3_fast_bce_direct":
            key = "w3_fast_bce_direct_stream_cal_wd2"
        elif impl_k == "w3":
            key = "w3_m3a_comp_fresh_t4_cb128k_cal_wd2" if mode == "fresh" else "w3_m3a_comp_stream_t4_cb128k_cal_wd2"
        elif arm == "direct_1t":
            key = "w5_direct_1t_fresh_cal_wd2" if mode == "fresh" else "w5_direct_1t_stream_cal_wd2"
        elif arm == "split_direct_2t":
            key = "w5_split_2t_stream_cal_wd2"
        else:
            key = "w5_ht_fresh_t4_cb128k_cal_wd2" if mode == "fresh" else "w5_ht_stream_t4_cb128k_cal_wd2"

    raw = raw_by_key.get(key, 1958817.0)
    entry = cache_json.get(key, {}).get("i9", {}).get("stages", {}).get("ALL", {})
    l1m = entry.get("load_rec_L1miss", 0) / raw
    l2m = entry.get("load_rec_L2miss", 0) / raw
    l3m = entry.get("load_L3miss", 0) / raw
    dram_lines = entry.get("DRAM", 0) / raw
    if mode == "fresh":
        s_key = key.replace("_fresh_", "_stream_")
        s_entry = cache_json.get(s_key, {}).get("i9", {}).get("stages", {}).get("ALL", {})
        s_raw = raw_by_key.get(s_key, 1958817.0)
        dram_lines = max(dram_lines, s_entry.get("DRAM", 0) / s_raw, 1.0 / 64.0)
        l3m = max(l3m, s_entry.get("load_L3miss", 0) / s_raw, 0.002)
    return {
        "source_key": key,
        "l1_miss_per_b": round(l1m, 6),
        "l2_miss_per_b": round(l2m, 6),
        "l3_miss_per_b": round(l3m, 6),
        "dram_lines_per_b": round(dram_lines, 6),
    }


def dag_eff_workers(cname: str, impl_k: str, arm: str, mode: str, t: int, n_chunks: int, n_members: int, critpath_json: dict) -> tuple[float, str]:
    """Return active worker count natively from critpath.json (incl. native multi-member barriers)."""
    if n_chunks <= 1 or t <= 1:
        return 1.0, "single_chunk_or_1t"
    cp_mode = "streaming_reused" if mode == "stream" else "fresh_calloc_4k"
    fname_map = {
        "w3_source": "source.tar.gz",
        "w3_binary": "binary.tar.gz",
        "wd-64": "wd-64.json.gz",
        "cg_wd-16": "cg_wd-16.json.gz",
        "cg_source-8": "cg_source-8.tar.gz",
        "cg_binary-8": "cg_binary-8.tar.gz",
        "source-small": "source-small.tar.gz",
        "cal_wd-2": "cal_wd-2.json.gz",
        "heldout-small-1m": "heldout-small-1m.tar.gz",
        "heldout-tiny-64k": "heldout-tiny-64k.tar.gz",
        "heldout-multimember": "heldout-multimember.gz",
        "heldout-stored": "heldout-stored.gz",
    }
    fn = fname_map.get(cname)
    if fn and fn in critpath_json:
        key = f"{impl_k}_{arm}_{cp_mode}_t{t}"
        if key in critpath_json[fn]:
            w = float(critpath_json[fn][key]["mean_active_workers"])
            return max(1.0, min(float(t), w)), f"critpath:{fn}:{key}"
        pfx = f"{impl_k}_{arm}_{cp_mode}_t"
        avail = []
        for k, v in critpath_json[fn].items():
            if k.startswith(pfx):
                try:
                    avail.append((int(k[len(pfx):]), float(v["mean_active_workers"])))
                except ValueError:
                    pass
        if avail:
            avail.sort()
            lo = [p for p in avail if p[0] < t]
            hi = [p for p in avail if p[0] > t]
            if lo and hi:
                t0, w0 = lo[-1]
                t1, w1 = hi[0]
                frac = (t - t0) / (t1 - t0)
                w_interp = w0 + frac * (w1 - w0)
                return round(max(1.0, min(float(t), w_interp)), 3), f"critpath_interp:{fn}:{t0}-{t1}"
            if lo:
                return round(max(1.0, min(float(t), lo[-1][1])), 3), f"critpath_clamp:{fn}:{lo[-1][0]}"
    # Fallback strictly for corpora absent from critpath.json (e.g. wd-256, heldout-wd-tail)
    if n_members > 1:
        return 1.0, "fallback_multimember_serial"
    phys = min(t, I9_PARAMS["physical_cores"])
    smt = 1.0 + (I9_PARAMS["smt_gain"] - 1.0) * max(0.0, (t - phys) / 10.0) if t > I9_PARAMS["physical_cores"] else 1.0
    eff_cap = phys * smt
    barrier_factor = n_chunks / (n_chunks + 5.5) if n_chunks >= 4 else 0.72
    return round(max(1.0, min(eff_cap, float(n_chunks)) * barrier_factor), 3), f"dag_scaling_curve:n_chunks={n_chunks}"


def project_unified_cell(
    cname: str,
    impl_k: str,
    arm: str,
    mode: str,
    alloc_variant: str,
    t: int,
    arm_entry: dict,
    comp_ratio: float,
    prices_v2: dict,
    core_summary: dict,
    cache_json: dict,
    critpath_json: dict,
    dispatch_role: str = "control",
    actual_resolved_path: str | None = None,
    cpu_model: str = "skylake",
) -> dict:
    """Single unified CFAR projection equation using measured frozen_primitive_prices_v2.json."""
    ops = arm_entry["cost_ops"]
    n_chunks = arm_entry["n_chunks"]
    win_coh_lines = arm_entry["win_coh_lines"]
    tok_coh_lines = arm_entry["tok_coh_lines"]
    fk = arm_entry.get("finder_kind", "none")

    raw = max(1, ops["output_bytes"])
    ghz = I9_PARAMS["ghz_1core"] if t <= 1 else I9_PARAMS["ghz_all_core"]
    fam = arm_family_for(impl_k, arm)
    pred_ir_total = predict_ir(ops, fam, prices_v2, threads=t, finder_kind=fk)
    ir_b = pred_ir_total / raw
    ipc = effective_ipc_for(impl_k, arm, core_summary, cpu_model)
    core_cyc_b = ir_b / ipc

    cm = cache_miss_rates_per_byte(cache_json, cname, impl_k, arm, mode)
    w_eff, w_src = dag_eff_workers(cname, impl_k, arm, mode, t, n_chunks, ops["members"], critpath_json)

    coh_lines_b = 0.0 if (t <= 1 or n_chunks <= 1) else (win_coh_lines + tok_coh_lines) / raw
    tok_bytes = ops["token_lit_bytes"] + ops["token_cmds"] * 4
    aux_bytes = max(tok_bytes, max(0, ops["handoff_bytes"] - ops["win_composes"] * 32768))
    tok_b_per_b = aux_bytes / raw
    cap = (t + 2) if mode == "stream" else n_chunks
    spill = 1.0 if (mode == "fresh" or cap * (1.2 + tok_b_per_b * 6.0) > 16.0) else 0.25
    dram_rw_bb = (1.0 / max(0.5, comp_ratio)) + 1.0 + 2.0 * tok_b_per_b * spill

    spawn_cyc_b = ((t - 1) * I9_PARAMS["spawn_us_per_worker"] * 1000.0 * ghz + max(0, n_chunks - 1) * I9_PARAMS["lock_us_per_chunk"] * 1000.0 * ghz) / raw

    def alloc_drop_ns_b(band: str) -> tuple[float, float]:
        if mode == "stream":
            return 0.0, 0.0
        drop_ns = I9_PARAMS["munmap_ns_per_b"][band]
        if alloc_variant == "fresh_calloc_4k_opt":
            pf_ns = I9_PARAMS["pf_4k_lock_ns"]["opt"] / 4096.0
        elif alloc_variant == "fresh_calloc_4k_mid":
            pf_ns = I9_PARAMS["pf_4k_lock_ns"]["mid"] / 4096.0
        elif alloc_variant == "fresh_calloc_4k_pess":
            pf_ns = I9_PARAMS["pf_4k_lock_ns"]["pess"] / 4096.0
        elif alloc_variant == "fresh_madv_hugepage":
            pf_ns = I9_PARAMS["thp_ns_per_b"][band]
        elif alloc_variant == "fresh_map_hugetlb":
            pf_ns = I9_PARAMS["hugetlb_ns_per_b"][band]
        else:
            pf_ns = I9_PARAMS["pf_4k_lock_ns"]["mid"] / 4096.0
        return pf_ns, drop_ns

    results_band = {}
    for band in ("low", "central", "high"):
        dram_exp = I9_PARAMS["dram_exposed"][band]
        coh_cyc_per_line = I9_PARAMS["coherence_ns"][band] * ghz
        dram_bw = I9_PARAMS["dram_rw_gbs"][band]

        mem_cyc_b = (
            cm["l1_miss_per_b"] * I9_PARAMS["l2_hit_cyc"] * 0.35
            + cm["l2_miss_per_b"] * I9_PARAMS["l3_hit_cyc"] * dram_exp
            + cm["dram_lines_per_b"] * I9_PARAMS["dram_lat_cyc"] * dram_exp
        )
        coh_cyc_b = coh_lines_b * coh_cyc_per_line * dram_exp
        work_cyc_b = core_cyc_b + mem_cyc_b + coh_cyc_b
        compute_ns_b = (work_cyc_b / ghz) / w_eff + (spawn_cyc_b / ghz)
        dram_ns_b = dram_rw_bb / dram_bw
        base_ns_b = max(compute_ns_b, dram_ns_b)

        pf_ns_b, drop_ns_b = alloc_drop_ns_b(band)
        align_mult = (1.0 + RESOLUTION_BAND) if band == "low" else ((1.0 - RESOLUTION_BAND) if band == "high" else 1.0)
        call_ns_b = (base_ns_b + pf_ns_b) * align_mult
        drop_ns_total_b = (base_ns_b + pf_ns_b + drop_ns_b) * align_mult
        results_band[band] = {
            "gbs_call": round(1.0 / call_ns_b, 3),
            "gbs_drop": round(1.0 / drop_ns_total_b, 3),
            "gbs_compute_only": round(1.0 / (base_ns_b * align_mult), 3),
            "bottleneck": "dram_bw" if dram_ns_b >= compute_ns_b else "core_mem_coh_dag",
        }

    return {
        "status": PROVISIONAL_LABEL,
        "corpus": cname,
        "impl": impl_k,
        "arm": arm,
        "actual_resolved_path": actual_resolved_path or f"{impl_k}/{arm}",
        "dispatch_role": dispatch_role,
        "mode": mode,
        "alloc_variant": alloc_variant,
        "threads": t,
        "cpu_model": cpu_model,
        "n_chunks": n_chunks,
        "w_eff": round(w_eff, 3),
        "w_eff_source": w_src,
        "ir_per_b": round(ir_b, 3),
        "ipc": ipc,
        "dram_rw_bb": round(dram_rw_bb, 3),
        "coh_lines_per_b": round(coh_lines_b, 6),
        "cache_src": cm["source_key"],
        "finder_kind": fk,
        "gbs_call": {"low": results_band["low"]["gbs_call"], "central": results_band["central"]["gbs_call"], "high": results_band["high"]["gbs_call"]},
        "gbs_drop": {"low": results_band["low"]["gbs_drop"], "central": results_band["central"]["gbs_drop"], "high": results_band["high"]["gbs_drop"]},
        "gbs_compute_only": {"low": results_band["low"]["gbs_compute_only"], "central": results_band["central"]["gbs_compute_only"], "high": results_band["high"]["gbs_compute_only"]},
        "bottleneck_central": results_band["central"]["bottleneck"],
        "thp_caveat": "Bimodal Linux compaction/defrag stall risk not included in steady-state THP latency." if alloc_variant == "fresh_madv_hugepage" else None,
    }


def build_waterfall(w3_base: dict, w5_base: dict, w5_closed: dict | None, wd64_arms: dict, prices_v2: dict, core_summary: dict, cache_json: dict, critpath_json: dict) -> dict:
    w3_s = w3_base["ceilings_i9_10900k"]["wikidata_6"]["streaming_reused"]
    w3_f = w3_base["ceilings_i9_10900k"]["wikidata_6"]["fresh_4k_call_only"]
    w3_m3_t10 = [r for r in w3_s["M3_tokens"] if r["t"] == 10][0]["gbs_central"]
    w3_m3a_t10 = [r for r in w3_s["M3a_lin_w3_composed"] if r["t"] == 10][0]["gbs_central"]
    w3_m3a_fresh_t10 = [r for r in w3_f["M3a_lin_w3_composed"] if r["t"] == 10][0]["gbs_central"]

    w5_stream_t10 = [r for r in w5_base["streaming"] if r["corpus"] == "wd-64" and r["threads"] == 10][0]
    w5_fresh_t10 = [r for r in w5_base["fresh"] if r["corpus"] == "wd-64" and r["threads"] == 10][0]

    c_w3_s = project_unified_cell("wd-64", "w3", "m3a_lin_composed", "stream", "streaming_reused", 10, wd64_arms["w3_m3a_lin_composed_stream"], 6.6088, prices_v2, core_summary, cache_json, critpath_json, "control", "w3/m3a_lin_composed")
    c_w5_s = project_unified_cell("wd-64", "w5", "highthread", "stream", "streaming_reused", 10, wd64_arms["w5_highthread_stream"], 6.6088, prices_v2, core_summary, cache_json, critpath_json, "selected", "w5/highthread")
    # Selected fresh t=10 in cc8d2643 retains W3 m3a_lin_composed!
    c_w5_cand_f = project_unified_cell("wd-64", "w3", "m3a_lin_composed", "fresh", "fresh_calloc_4k_mid", 10, wd64_arms["w3_m3a_lin_composed_fresh"], 6.6088, prices_v2, core_summary, cache_json, critpath_json, "selected", "w3/m3a_lin_composed")
    # Explicit ablation: w5_highthread fresh
    c_w5_ht_abl_f = project_unified_cell("wd-64", "w5", "highthread", "fresh", "fresh_calloc_4k_mid", 10, wd64_arms["w5_highthread_fresh"], 6.6088, prices_v2, core_summary, cache_json, critpath_json, "ablation", "w5/highthread")

    closed_ref = None
    if w5_closed:
        closed_ref = {
            "cp4_candidate_sha": w5_closed.get("cp4_candidate_sha"),
            "w3_model_sha": w5_closed.get("w3_model_sha"),
            "w5_model_sha": w5_closed.get("w5_model_sha"),
            "w3_reference_t10_stream_gbs": w5_closed.get("waterfall_reconciliation", {}).get("w3_reference_t10_stream_gbs"),
            "w5_reference_t10_stream_gbs": w5_closed.get("waterfall_reconciliation", {}).get("w5_reference_t10_stream_gbs"),
        }

    return {
        "status": PROVISIONAL_LABEL,
        "corpus": "wd-64 (10 chunks, 67,098,931 raw bytes, t=10)",
        "historical_w3_5cd0cf17": {
            "M3_tokens_stream_t10_gbs": w3_m3_t10,
            "M3a_lin_w3_composed_stream_t10_gbs": w3_m3a_t10,
            "M3a_lin_w3_composed_fresh_4k_call_gbs": w3_m3a_fresh_t10,
            "eff_cores_formula": "eff_cores(10) = 10 / (1 + 0.015 * 9) ~= 8.81",
        },
        "historical_w5_cp3b_449f26f8": {
            "stream_t10_gbs": w5_stream_t10["proj_gbs"],
            "stream_ir_per_b": w5_stream_t10["ir_per_b"],
            "stream_coh_cyc_per_b": w5_stream_t10["coh_cyc_per_b"],
            "stream_dram_rw_bb": w5_stream_t10["dram_rw_bb"],
            "fresh_compute_only_t10_gbs": w5_fresh_t10["compute_only_gbs"],
            "fresh_vs_stream_bug": (
                "Historical w5_price_model.py omitted d1mr*10, dlmr*180, dlmw*90, coh*196, and spawn_cyc_b "
                "in fresh mode while charging all five at 100% un-overlapped exposure in streaming mode."
            ),
        },
        "closed_w5_cp5_822fc917_9252e8d9": closed_ref,
        "unified_cfar_t10": {
            "w3_m3a_stream_t10": c_w3_s,
            "w5_ht_stream_t10": c_w5_s,
            "w5_cand_fresh_selected_retained_w3_t10": c_w5_cand_f,
            "w5_ht_fresh_ablation_t10": c_w5_ht_abl_f,
            "fresh_le_stream_verified": c_w5_ht_abl_f["gbs_compute_only"]["central"] <= c_w5_s["gbs_compute_only"]["central"],
        },
        "divergence_steps": [
            {"step": "1. Active worker ceiling (DAG vs analytic)", "w3_assumption": "eff_cores(10) = 8.81", "w5_assumption": "min(10,10)*0.90 = 9.00", "cfar_unified": f"critpath DAG mean_active_workers = {c_w5_s['w_eff']} (native multi-member barriers)", "direction": "Lowers both W3 & W5 by ~1.5x"},
            {"step": "2. Cross-core coherence (40 ns / 196 cyc per 64B line)", "w3_assumption": "0 cyc/B (omitted)", "w5_assumption": "0.648 cyc/B (100% un-overlapped)", "cfar_unified": "dram_exposed in [0.131, 0.45, 1.0] applied identically", "direction": "Reconciles W3-vs-W5 gap"},
            {"step": "3. L1/L2/L3/DRAM miss exposure", "w3_assumption": "Roofline DRAM BW only", "w5_assumption": "100% un-overlapped stream; 0% fresh", "cfar_unified": "cache.json hierarchy miss rates * dram_exposed identically on stream & fresh", "direction": "Fixes +42.8% fresh-vs-stream inversion"},
            {"step": "4. Instruction prices (v2 measured)", "w3_assumption": "libdeflate ratio heuristic", "w5_assumption": "per-arm CG slope", "cfar_unified": "frozen_primitive_prices_v2.json (0 hardcoded shared primitives)", "direction": "Replaces hardcoded CP4 priors"},
            {"step": "5. Selected fresh HT dispatch (cc8d2643)", "w3_assumption": "N/A", "w5_assumption": "CP3b priced w5_ht fresh", "cfar_unified": "w5_candidate fresh t>=3 retains W3 m3a_lin_composed; w5_ht fresh is ablation", "direction": "Matches exact closure binary"},
        ],
    }


def write_frozen_predictions(cells: list[dict], core_summary: dict) -> None:
    """Emit upigz-i9-cal-frozen-predictions-v2 with explicit dispatch_role & actual_resolved_path."""
    wanted = [
        ("master_fast_u8_t1", "wd-64", "master", "fast_u8", "stream", "streaming_reused", 1, "control", "master/fast_u8"),
        ("w3_fast_bce_direct_stream_t1", "wd-64", "w3", "w3_fast_bce_direct", "stream", "streaming_reused", 1, "control", "w3/w3_fast_bce_direct"),
    ]
    for t in (1, 4, 6, 7, 10, 20):
        wanted.append((f"w3_m3a_stream_t{t}", "wd-64", "w3", "m3a_lin_composed", "stream", "streaming_reused", t, "control", "w3/m3a_lin_composed"))
    wanted.append(("w3_m3a_fresh_t10", "wd-64", "w3", "m3a_lin_composed", "fresh", "fresh_calloc_4k_mid", 10, "control", "w3/m3a_lin_composed"))
    for t in (1, 2, 4, 6, 7, 10, 20):
        arm = "direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread")
        wanted.append((f"w5_cand_stream_t{t}", "wd-64", "w5", arm, "stream", "streaming_reused", t, "selected", f"w5/{arm}"))
    wanted.append(("w5_cand_fresh_t1", "wd-64", "w5", "direct_1t", "fresh", "fresh_calloc_4k_mid", 1, "selected", "w5/direct_1t"))
    wanted.append(("w5_cand_fresh_t2", "wd-64", "w5", "split_direct_2t", "fresh", "fresh_calloc_4k_mid", 2, "selected", "w5/split_direct_2t"))
    # Exact cc8d2643 closure rule: selected fresh t=10 retains W3 m3a_lin_composed!
    wanted.append(("w5_cand_fresh_t10", "wd-64", "w3", "m3a_lin_composed", "fresh", "fresh_calloc_4k_mid", 10, "selected", "w3/m3a_lin_composed"))
    # Explicit ablation: unselected w5_highthread fresh path
    wanted.append(("w5_ht_fresh_ablation_t10", "wd-64", "w5", "highthread", "fresh", "fresh_calloc_4k_mid", 10, "ablation", "w5/highthread"))

    idx = {(c["corpus"], c["impl"], c["arm"], c["mode"], c["alloc_variant"], c["threads"]): c for c in cells}
    frozen_cells = []
    for label, corp, impl_k, arm, mode, av, t, role, resolved_path in wanted:
        c = idx.get((corp, impl_k, arm, mode, av, t))
        if not c:
            continue
        frozen_cells.append({
            "cell": label,
            "corpus": corp,
            "impl": impl_k,
            "arm": arm,
            "dispatch_role": role,
            "actual_resolved_path": resolved_path,
            "mode": mode,
            "alloc_variant": av,
            "threads": t,
            "gbs_call_low": c["gbs_call"]["low"],
            "gbs_call_central": c["gbs_call"]["central"],
            "gbs_call_high": c["gbs_call"]["high"],
            "gbs_drop_low": c["gbs_drop"]["low"],
            "gbs_drop_central": c["gbs_drop"]["central"],
            "gbs_drop_high": c["gbs_drop"]["high"],
            "ipc_prior_skylake": c["ipc"],
            "ir_per_b_prior": c["ir_per_b"],
            "w_eff_prior": c["w_eff"],
            "status": PROVISIONAL_LABEL,
        })

    payload = {
        "schema": "upigz-i9-cal-frozen-predictions-v2",
        "w5_commit": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "prices_source": "evidence/frozen_primitive_prices_v2.json",
        "refit_on_832366c2": False,
        "status": PROVISIONAL_LABEL,
        "alignment_resolution_band": RESOLUTION_BAND,
        "hardware_priors": {
            "ghz_1core": I9_PARAMS["ghz_1core"],
            "ghz_all_core": I9_PARAMS["ghz_all_core"],
            "dram_exposed_band": I9_PARAMS["dram_exposed"],
            "coherence_ns_band": I9_PARAMS["coherence_ns"],
            "pf_4k_lock_ns": I9_PARAMS["pf_4k_lock_ns"],
            "munmap_ns_per_b_band": I9_PARAMS["munmap_ns_per_b"],
            "l3_loaded_ns_range": [11.0, 24.6],
        },
        "core_projector_models": core_summary,
        "cells": frozen_cells,
    }
    (CAL_DIR / "predictions_frozen.json").write_text(json.dumps(payload, indent=2) + "\n")

    lines = ["cell\tdispatch_role\tactual_resolved_path\tcorpus\tmode\tthreads\tgbs_call_low\tgbs_call_central\tgbs_call_high\tgbs_drop_low\tgbs_drop_central\tgbs_drop_high\tipc_skl\tw_eff\tstatus"]
    for fc in frozen_cells:
        lines.append(
            f"{fc['cell']}\t{fc['dispatch_role']}\t{fc['actual_resolved_path']}\t{fc['corpus']}\t{fc['mode']}\t{fc['threads']}\t"
            f"{fc['gbs_call_low']}\t{fc['gbs_call_central']}\t{fc['gbs_call_high']}\t"
            f"{fc['gbs_drop_low']}\t{fc['gbs_drop_central']}\t{fc['gbs_drop_high']}\t"
            f"{fc['ipc_prior_skylake']}\t{fc['w_eff_prior']}\t{fc['status']}"
        )
    (CAL_DIR / "predictions_frozen.tsv").write_text("\n".join(lines) + "\n")


def render_markdown(waterfall: dict, core_summary: dict, cells: list[dict], ops_by_corpus: dict, oos_readout: dict | None) -> str:
    idx = {(c["corpus"], c["impl"], c["arm"], c["mode"], c["alloc_variant"], c["threads"]): c for c in cells}
    out = [
        "# W3 & W5 (`cc8d2643`) Forecast Reconciliation (Unified CFAR Boundaries)",
        "",
        f"> **{PROVISIONAL_LABEL}.**",
        "> Uses measured `evidence/frozen_primitive_prices_v2.json` (**0 hardcoded shared primitives**).",
        "> `w5_candidate` fresh `t>=3` retains W3 `m3a_lin_composed` (`dispatch_role=selected`); `w5_highthread` fresh is reported strictly as `ablation`.",
        "",
        "## 1. Exact Waterfall: Historical W3 (`5cd0cf17`), W5 CP3b (`449f26f8`), Closed W5 CP5 (`822fc917`/`9252e8d9`)",
        "",
        f"- **Historical W3 (`5cd0cf17`):** `M3_tokens` = **{waterfall['historical_w3_5cd0cf17']['M3_tokens_stream_t10_gbs']} GB/s** streaming, `M3a_lin_w3_composed` = **{waterfall['historical_w3_5cd0cf17']['M3a_lin_w3_composed_stream_t10_gbs']} GB/s** streaming, **{waterfall['historical_w3_5cd0cf17']['M3a_lin_w3_composed_fresh_4k_call_gbs']} GB/s** fresh 4K call-only.",
        f"- **Historical W5 CP3b (`449f26f8`):** **{waterfall['historical_w5_cp3b_449f26f8']['stream_t10_gbs']} GB/s** streaming, **{waterfall['historical_w5_cp3b_449f26f8']['fresh_compute_only_t10_gbs']} GB/s** fresh compute-only *(inversion bug: +42.8% faster than streaming)*.",
        f"- **Closed W5 CP5 (`822fc917` / `9252e8d9`):** candidate SHA `{waterfall['closed_w5_cp5_822fc917_9252e8d9']['cp4_candidate_sha'] if waterfall['closed_w5_cp5_822fc917_9252e8d9'] else 'N/A'}`.",
        "",
        "| Reconciliation Step | Historical W3 | Historical W5 CP3b | Unified CFAR Boundary (v2) | Direction |",
        "|---|---|---|---|---|",
    ]
    for s in waterfall["divergence_steps"]:
        out.append(f"| {s['step']} | {s['w3_assumption']} | {s['w5_assumption']} | {s['cfar_unified']} | {s['direction']} |")

    u = waterfall["unified_cfar_t10"]
    out += [
        "",
        f"**`wd-64 t=10` Unified CFAR (`call_only / drop_included` central `[low, high]` GB/s):**",
        f"- `w3/m3a_lin_composed` (`stream`, `control`): **{u['w3_m3a_stream_t10']['gbs_call']['central']}** [{u['w3_m3a_stream_t10']['gbs_call']['low']}, {u['w3_m3a_stream_t10']['gbs_call']['high']}]",
        f"- `w5/highthread` (`stream`, `selected`): **{u['w5_ht_stream_t10']['gbs_call']['central']}** [{u['w5_ht_stream_t10']['gbs_call']['low']}, {u['w5_ht_stream_t10']['gbs_call']['high']}]",
        f"- `w5_candidate` -> **`w3/m3a_lin_composed`** (`fresh_calloc_4k_mid`, `selected`): **{u['w5_cand_fresh_selected_retained_w3_t10']['gbs_call']['central']}** / drop **{u['w5_cand_fresh_selected_retained_w3_t10']['gbs_drop']['central']}**",
        f"- `w5/highthread` (`fresh_calloc_4k_mid`, **`ablation`**): **{u['w5_ht_fresh_ablation_t10']['gbs_call']['central']}** / drop **{u['w5_ht_fresh_ablation_t10']['gbs_drop']['central']}**",
        f"- **Fresh ≤ Stream monotonicity (`w5_ht_fresh_ablation` compute-only ≤ `w5_ht_stream`):** `{u['fresh_le_stream_verified']}`",
        "",
        "## 2. Separately Labelled Out-of-Sample Physical W3 i9-10900K Readout (`832366c2`, NO REFIT)",
        "",
    ]
    if oos_readout:
        out += [
            f"> **SEPARATELY LABELLED OOS READOUT — NOT USED TO REFIT `I9_PARAMS`.**",
            f"> Receipt: `{oos_readout['receipt_commit']}` (`{oos_readout['receipt_tarball']}`)",
            f"> Scored against **original CP4 frozen predictions** (`{oos_readout['frozen_predictions_commit']}`).",
            f"> Qualification outcome: {oos_readout['qualification_outcome']}",
            f"> Overall `m3a_lin_composed` band coverage: **{oos_readout['total_in_band']}/{oos_readout['total_scored_cells']}**.",
            "",
            "| Boundary | In-Band | Total | Central MAPE (%) |",
            "|---|---:|---:|---:|",
        ]
        for bname in ("streaming", "fresh_4k_call", "fresh_4k_drop", "fresh_thp_call", "fresh_thp_drop"):
            bc = oos_readout["band_coverage_by_boundary"].get(bname, {})
            out.append(f"| `{bname}` | {bc.get('hits')} | {bc.get('total')} | {bc.get('central_mape_pct')} |")

        out += [
            "",
            "### Residual & High-Thread Tail Explanations (`832366c2` `d1-*.perf`, cumulative per command invocation)",
            "",
            "| `d1` Setting | GHz | IPC | `cpus_util` | `cache-misses` | `ctxsw` | `page-faults` |",
            "|---|---:|---:|---:|---:|---:|---:|",
        ]
        for k, v in sorted(oos_readout.get("d1_perf_diagnostics", {}).items()):
            out.append(
                f"| `{k}` | {v.get('ghz')} | {v.get('ipc')} | {v.get('cpus_utilized')} | "
                f"{int(v.get('cache-misses', 0)):,} | {int(v.get('context-switches', 0)):,} | {int(v.get('page-faults', 0)):,} |"
            )
        out += [
            "",
            "- **Streaming overshoot (`4/16` in-band, MAPE `155.31%`):** Real `d1-default-10-stream` IPC is **1.37** vs `2.264` `llvm-mca` prior (`1.65×` overshoot), with `ctxsw = 99,386` (2.58× fresh's `38,556`).",
            "- **High-thread tail (`t=10 → t=20` stream regression):** `d1-default-20-stream` IPC collapses **`1.37 → 0.82`**, `ctxsw` jumps **`99,386 → 237,192`**, and cumulative `cache-misses` rises **`9.06B → 10.86B`**. `wd-64` fresh `26.2%` p95/p50 tail drops to `5.3%` under `one-a-core-10`.",
            "- **Fresh `4k` & `thp` (`49/64` in-band, `77%`):** `wd-256 t=4` lands within `-1.76%` (`fresh_4k_call`), `+0.9%` (`fresh_4k_drop`), and `+1.76%` (`fresh_thp_call`). Fresh `t=10/20` *beat* CP4 central because CP4 over-charged serialized `pf_4k_lock_ns = 300 ns/4K`. Physical `drop_ns_b`: `calloc_4k = 0.049–0.060 ns/B`, `madv_hugepage = 0.0016–0.0019 ns/B`.",
            "",
        ]
    else:
        out += ["_No OOS readout file attached._", ""]

    out += [
        "## 3. Core Projector Models (`llvm-mca-18 --dispatch 4`)",
        "",
        "| Impl | CPU Model | Primary Function | Insns/iter | MCA cyc | Est cyc | Eff IPC | Bottleneck |",
        "|---|---|---|---:|---:|---:|---:|---|",
    ]
    for impl_k in ("master", "w3", "w5"):
        for cpu in ("skylake", "sapphirerapids"):
            m = core_summary[impl_k][cpu]
            out.append(f"| `{impl_k}` | `{cpu}` | `{m['primary_function'][:42]}` | {m['insns_per_iter']} | {m['mca_cycles']} | {m['estimate_cycles']} | {m['effective_ipc']} | {m['bottleneck'][:36]} |")

    out += [
        "",
        "## 4. Pinned W3 Archives & `wd-64` Projections (v2 Prices, NO REFIT)",
        "",
        "### Streaming (`streaming_reused`, `call_only == drop_included`, `[low, central, high]` GB/s)",
        "",
        "| Corpus | Impl / Arm | `t=1` | `t=2` | `t=4` | `t=8` | `t=10` | `t=20` | `w_eff(t=10)` |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for corp in ("w3_source", "w3_binary", "wd-64", "wd-256", "heldout-wd-tail"):
        for impl_k, arm in (("w3", "m3a_lin_composed"), ("w5", "highthread")):
            vals = []
            w10 = "-"
            for t in (1, 2, 4, 8, 10, 20):
                a_use = arm if impl_k != "w5" else ("direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread"))
                c = idx.get((corp, impl_k, a_use, "stream", "streaming_reused", t))
                if not c:
                    vals.append("-")
                else:
                    g = c["gbs_call"]
                    vals.append(f"{g['central']:.2f} [{g['low']:.2f},{g['high']:.2f}]")
                    if t == 10:
                        w10 = f"{c['w_eff']:.2f}"
            out.append(f"| `{corp}` | `{impl_k}/{arm}` | " + " | ".join(vals) + f" | {w10} |")

    out += [
        "",
        "### Fresh Contiguous Output (`wd-64`, `t=10`, `call_only / drop_included` central `[low..high]` GB/s)",
        "",
        "| Allocator Variant | `w3/m3a_lin_composed` (`w5_candidate` selected) | `w5/highthread` (`ablation`) | Caveat |",
        "|---|---:|---:|---|",
    ]
    for av, cav in [
        ("fresh_calloc_4k_opt", "100 ns/4KiB fault lock"),
        ("fresh_calloc_4k_mid", "300 ns/4KiB fault lock"),
        ("fresh_calloc_4k_pess", "600 ns/4KiB fault lock"),
        ("fresh_madv_hugepage", "Steady-state THP only; bimodal compaction/defrag stall risk"),
        ("fresh_map_hugetlb", "Pre-reserved 2 MiB hugetlb pages"),
    ]:
        cw3 = idx.get(("wd-64", "w3", "m3a_lin_composed", "fresh", av, 10))
        cw5 = idx.get(("wd-64", "w5", "highthread", "fresh", av, 10))
        fmt = lambda c: "-" if not c else f"{c['gbs_call']['central']:.2f} [{c['gbs_call']['low']:.2f},{c['gbs_call']['high']:.2f}] / {c['gbs_drop']['central']:.2f}"
        out.append(f"| `{av}` | {fmt(cw3)} | {fmt(cw5)} | {cav} |")

    out += [
        "",
        "## 5. Native `critpath.rs` Edge Cases & Preparation Status",
        "",
        "- **`heldout-multimember`:** Native member-scoped barriers and sequential `CrcCommit` in `critpath.rs` enforce `w_eff <= 1.03` with **no** ad-hoc Python override.",
        "- **`heldout-stored`:** W3 `lut_finder` produces `n_chunks=1` (`w_eff=1.0`); W5 `repaired_finder` produces `n_chunks=5` (`w_eff=3.3964`).",
        "- **`master par_m0`:** Rejects multi-member streams and `<32 KiB` chunks honestly.",
        "- **`i9_calibration/`:** **PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.**",
        "",
    ]
    return "\n".join(out)


def main() -> int:
    split_data = json.loads((ROOT / "corpus_split.json").read_text())
    prices_v2 = json.loads(PRICES_V2_JSON.read_text())
    assert prices_v2["calibration_only"] is True
    assert prices_v2["validation_v1_touched"] is False
    assert prices_v2["validation_v2_touched"] is False
    assert prices_v2["hardcoded_shared_primitives"] == 0

    cache_json = json.loads((PROJ / "cache.json").read_text())
    core_json = json.loads((PROJ / "core.json").read_text())
    critpath_json = json.loads((PROJ / "critpath.json").read_text())
    w3_base = json.loads(W3_BASELINE_JSON.read_text())
    w5_base = json.loads(W5_BASELINE_JSON.read_text())
    w5_closed = json.loads(W5_CLOSED_RECON_JSON.read_text()) if W5_CLOSED_RECON_JSON.exists() else None
    oos_readout = json.loads(W3_I9_OOS_JSON.read_text()) if W3_I9_OOS_JSON.exists() else None

    core_summary = parse_core_summary(core_json)
    print("=== Extracting exact CostOps across all 17 corpora (w5=cc8d2643) ===")
    ops_by_corpus = extract_cost_ops_all(split_data)

    print("=== Computing unified CFAR projections (v2 measured prices, NO refit on 832366c2) ===")
    cells = []
    threads_grid = (1, 2, 4, 6, 7, 8, 10, 20)
    fresh_variants = [
        "fresh_calloc_4k_opt",
        "fresh_calloc_4k_mid",
        "fresh_calloc_4k_pess",
        "fresh_madv_hugepage",
        "fresh_map_hugetlb",
    ]
    for cname, info in ops_by_corpus.items():
        cr = info["meta"].get("comp_ratio", 3.0)
        gz_b = info["meta"]["gz_bytes"]
        arms = info["arms"]
        for t in threads_grid:
            if t == 1:
                m_arm = arms.get("master_fast_u8_stream", {})
                if m_arm.get("status") == "OK":
                    cells.append(project_unified_cell(cname, "master", "fast_u8", "stream", "streaming_reused", t, m_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "control", "master/fast_u8"))
                wd_arm = arms.get("w3_w3_fast_bce_direct_stream", {})
                if wd_arm.get("status") == "OK":
                    cells.append(project_unified_cell(cname, "w3", "w3_fast_bce_direct", "stream", "streaming_reused", t, wd_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "control", "w3/w3_fast_bce_direct"))
            else:
                m_arm = arms.get("master_par_m0_stream", {})
                if m_arm.get("status") == "OK":
                    cells.append(project_unified_cell(cname, "master", "par_m0", "stream", "streaming_reused", t, m_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "control", "master/par_m0"))

            w3_arm = arms.get("w3_m3a_lin_composed_stream", {})
            if w3_arm.get("status") == "OK":
                cells.append(project_unified_cell(cname, "w3", "m3a_lin_composed", "stream", "streaming_reused", t, w3_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "control", "w3/m3a_lin_composed"))
                if t in (1, 4, 10, 20):
                    w3_f_arm = arms.get("w3_m3a_lin_composed_fresh", w3_arm)
                    for av in fresh_variants:
                        # Selected dispatch role noted on wd-64 / high-thread fresh via predictions_frozen
                        cells.append(project_unified_cell(cname, "w3", "m3a_lin_composed", "fresh", av, t, w3_f_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "control", "w3/m3a_lin_composed"))

            w5_key = "w5_direct_1t_stream" if t == 1 else ("w5_split_direct_2t_stream" if t == 2 else "w5_highthread_stream")
            w5_arm_name = "direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread")
            w5_arm = arms.get(w5_key, {})
            if w5_arm.get("status") == "OK":
                cells.append(project_unified_cell(cname, "w5", w5_arm_name, "stream", "streaming_reused", t, w5_arm, cr, prices_v2, core_summary, cache_json, critpath_json, "selected", f"w5/{w5_arm_name}"))

            if t in (1, 2, 4, 10, 20):
                for av in fresh_variants:
                    if t == 1 and arms.get("w5_direct_1t_fresh", {}).get("status") == "OK":
                        cells.append(project_unified_cell(cname, "w5", "direct_1t", "fresh", av, t, arms["w5_direct_1t_fresh"], cr, prices_v2, core_summary, cache_json, critpath_json, "selected", "w5/direct_1t"))
                    elif t == 2 and arms.get("w5_split_direct_2t_fresh", {}).get("status") == "OK":
                        cells.append(project_unified_cell(cname, "w5", "split_direct_2t", "fresh", av, t, arms["w5_split_direct_2t_fresh"], cr, prices_v2, core_summary, cache_json, critpath_json, "selected", "w5/split_direct_2t"))
                    elif t in (4, 10, 20) and arms.get("w5_highthread_fresh", {}).get("status") == "OK":
                        # Explicit ablation (cc8d2643 selected w5_candidate fresh t>=3 retains W3 m3a_lin_composed!)
                        cells.append(project_unified_cell(cname, "w5", "highthread", "fresh", av, t, arms["w5_highthread_fresh"], cr, prices_v2, core_summary, cache_json, critpath_json, "ablation", "w5/highthread"))

    waterfall = build_waterfall(w3_base, w5_base, w5_closed, ops_by_corpus["wd-64"]["arms"], prices_v2, core_summary, cache_json, critpath_json)

    stream_idx = {(c["corpus"], c["impl"], c["arm"], c["threads"]): c for c in cells if c["mode"] == "stream"}
    inversions = []
    for c in cells:
        if c["mode"] == "fresh":
            sc = stream_idx.get((c["corpus"], c["impl"], c["arm"], c["threads"]))
            if sc and c["gbs_compute_only"]["central"] > sc["gbs_compute_only"]["central"] + 1e-6:
                inversions.append((c["corpus"], c["impl"], c["arm"], c["threads"], c["gbs_compute_only"]["central"], sc["gbs_compute_only"]["central"]))

    recon = {
        "schema": "upigz-w3-w5-reconciliation-v2",
        "w5_commit": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "prices_source": "evidence/frozen_primitive_prices_v2.json",
        "hardcoded_shared_primitives": 0,
        "refit_on_832366c2": False,
        "status": PROVISIONAL_LABEL,
        "hardware_params": I9_PARAMS,
        "alignment_resolution_band": RESOLUTION_BAND,
        "core_projector_summary": core_summary,
        "waterfall_wd64_t10": waterfall,
        "w3_i9_oos_readout_summary": {
            "receipt_commit": oos_readout["receipt_commit"],
            "frozen_predictions_commit": oos_readout["frozen_predictions_commit"],
            "refit_performed": oos_readout["refit_performed"],
            "total_in_band": oos_readout["total_in_band"],
            "total_scored_cells": oos_readout["total_scored_cells"],
            "band_coverage_by_boundary": oos_readout["band_coverage_by_boundary"],
        } if oos_readout else None,
        "fresh_vs_stream_inversions": inversions,
        "total_cells": len(cells),
        "cells": cells,
    }
    (EV / "reconciliation.json").write_text(json.dumps(recon, indent=2) + "\n")
    (ROOT / "RECONCILIATION.md").write_text(render_markdown(waterfall, core_summary, cells, ops_by_corpus, oos_readout))
    write_frozen_predictions(cells, core_summary)

    print(f"RECONCILIATION v2 DONE: {len(cells)} cells, fresh_vs_stream_inversions={len(inversions)}")
    print(f"  wd-64 t=10 w3 stream            : {waterfall['unified_cfar_t10']['w3_m3a_stream_t10']['gbs_call']}")
    print(f"  wd-64 t=10 w5 stream (selected) : {waterfall['unified_cfar_t10']['w5_ht_stream_t10']['gbs_call']}")
    print(f"  wd-64 t=10 w5 cand fresh (sel)  : call={waterfall['unified_cfar_t10']['w5_cand_fresh_selected_retained_w3_t10']['gbs_call']} drop={waterfall['unified_cfar_t10']['w5_cand_fresh_selected_retained_w3_t10']['gbs_drop']}")
    print(f"  wd-64 t=10 w5 ht fresh (abl)    : call={waterfall['unified_cfar_t10']['w5_ht_fresh_ablation_t10']['gbs_call']} drop={waterfall['unified_cfar_t10']['w5_ht_fresh_ablation_t10']['gbs_drop']}")
    assert len(inversions) == 0, f"Fresh > stream inversions detected: {inversions}"
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
