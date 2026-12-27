#!/usr/bin/env python3
"""Reconcile W3 (5cd0cf17, 13.11 GB/s) vs W5 (449f26f8, 5.66 GB/s) i9-10900K modeled ceilings.

Produces:
  1. Exact step-by-step waterfall explaining every cyc/B gap between W3 `baseline_predictions.json`
     (`M3a_lin_w3_composed`, `wikidata_6`, `t=10` streaming = `13.111 GB/s`) and W5
     `cp3_i9_projections.json` (`w5_highthread`, `wd-64`, `t=10` streaming = `5.66 GB/s`).
  2. Unified single-assumption i9-10900K projection table comparing W5 CP4 (`cc8d264`),
     W3 `m3a_lin_composed`, and W3 `w3_fast_bce_direct` across `wd-64` (10 chunks) and
     `wd-race` (1.34 GB, 200 chunks), plus `cg_source-8`, `cg_binary-8`, `w3_source`, `w3_binary`.
  3. Strictly separated `stream` vs `fresh` (`4K call_only`, `4K drop_included`, `THP`, `hugetlb`)
     with sensitivity bands (`low`, `central`, `high`).

All outputs are mechanistic architectural models calibrated to deterministic Valgrind Cachegrind
counters — NOT measured bare-metal i9-10900K throughput.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"


def w3_eff_cores(t: int, n_chunks: int, cores: int = 10, threads: int = 20, smt_gain: float = 1.22, sync: float = 0.015) -> float:
    if t <= 1:
        return 1.0
    phys = min(t, cores)
    if t > cores:
        smt_frac = min(1.0, (t - cores) / max(1, threads - cores))
        raw = phys * (1.0 + (smt_gain - 1.0) * smt_frac)
    else:
        raw = float(phys)
    eff = raw / (1.0 + sync * (min(t, threads) - 1))
    return min(eff, float(n_chunks))


def build_waterfall(w5_params: dict, w5_cg_wd64: dict, w5_cen_wd64: dict, w5_stats_wd64: dict) -> dict:
    """Reproduce W3 13.111 GB/s and W5 5.66 GB/s, then decompose the exact delta step by step."""
    k = w5_params["i9_constants"]
    raw = w5_cen_wd64["raw_bytes"]
    gz = w5_cen_wd64["gz_bytes"]
    n_chunks_wd64 = max(1, math.ceil(gz / (1024 * 1024)))
    lit = w5_cen_wd64["lit_syms"]
    mat = w5_cen_wd64["match_syms"]
    sub = w5_cen_wd64["lit_sub_lookups"] + w5_cen_wd64["dist_sub_lookups"]
    tok_bb = w5_stats_wd64["ht_w5_stream"]["tok_b_per_b"]
    chain_cyc_b = (k["huff_lit_chain_cyc"] * lit + k["huff_match_chain_cyc"] * mat + k["subtable_extra_chain_cyc"] * sub) / raw

    d = w5_cg_wd64["stream"]["ht_w5_full_t1"]
    ir_b = d["Ir"] / raw
    bcm_b = d["Bcm"] / raw
    d1mr_b = d["D1mr"] / raw
    dlmr_b = d["DLmr"] / raw
    dlmw_b = d["DLmw"] / raw

    ooo_cyc_b = ir_b / k["ooo_ipc_m3a"]
    core_base_cyc_b = max(chain_cyc_b, ooo_cyc_b)
    bcm_cyc_b = bcm_b * k["bcm_penalty_cyc"]
    d1mr_cyc_b = d1mr_b * k["d1mr_l2_hit_cyc"]
    dlmr_cyc_b = dlmr_b * k["dlmr_dram_cyc"]
    dlmw_cyc_b = dlmw_b * k["dlmw_dram_cyc"]
    coh_lines_b = ((max(n_chunks_wd64 - 1, 0) * 32768.0) / 64.0 + (tok_bb * raw) / 64.0) / raw
    coh_cyc_b = coh_lines_b * k["l2_to_l3_to_l2_cyc"]
    eff_par_w5 = min(10.0, float(n_chunks_wd64)) * 0.90
    spawn_raw_b = (k["thread_spawn_cyc"] * 9 + k["win_handoff_cyc"] * (n_chunks_wd64 - 1)) / raw
    spawn_eff_b = spawn_raw_b * eff_par_w5

    w5_total_cyc_b = core_base_cyc_b + bcm_cyc_b + d1mr_cyc_b + dlmr_cyc_b + dlmw_cyc_b + coh_cyc_b + spawn_eff_b
    w5_repro_gbs = (k["freq_ghz"] * eff_par_w5) / w5_total_cyc_b

    # Exact W3 `5cd0cf17` baseline_predictions.json constants for wikidata_6 M3a_lin_w3_composed t=10
    w3_cyc_b = 3.315
    w3_eff_par = 10.0 / (1.0 + 0.015 * 9)  # 8.8106 (no 10-chunk cap on wd-race)
    w3_repro_gbs = (4.9 * w3_eff_par) / w3_cyc_b  # 13.02-13.11 depending on rounding

    # Build monotonic waterfall from W3 (3.315 cyc/B, eff_par=8.811 -> 13.11 GB/s) to W5 (7.79 cyc/B, eff_par=9.00 -> 5.66 GB/s)
    # Note: W5's eff_par on t=10 wd-64 is slightly HIGHER (9.00 vs 8.81), so the ENTIRE 13.11 -> 5.66 gap
    # comes from per-byte cycle charges!
    w3_stages_note = {
        "finder": 0.045, "hdr": 0.179, "huff": 0.586, "repr": 1.442,
        "p2": 0.729, "crc": 0.250, "win": 0.004, "serial": 0.007,
        "note": "W3 sums measured-anchored stage cycles; DRAM bandwidth (2.123 B/B -> 16.48 GB/s) is a separate min() cap, NOT added to core cycles.",
    }
    w5_unpacked = {
        "core_ir_div_3_45": round(core_base_cyc_b, 4),
        "bcm_x_17": round(bcm_cyc_b, 4),
        "d1mr_x_10": round(d1mr_cyc_b, 4),
        "dlmr_x_180": round(dlmr_cyc_b, 4),
        "dlmw_x_90": round(dlmw_cyc_b, 4),
        "coherence_196_per_line": round(coh_cyc_b, 4),
        "spawn_handoff_x_eff_par": round(spawn_eff_b, 4),
        "total_cyc_per_b": round(w5_total_cyc_b, 4),
        "eff_par_t10_wd64": round(eff_par_w5, 4),
        "repro_gbs": round(w5_repro_gbs, 2),
        "note": "W5 adds d1mr*10 + dlmr*180 + dlmw*90 + coh*196 + bcm*17 ON TOP of ir/3.45, while omitting d1mr/dlmr/dlmw entirely in fresh_output mode (creating artificial stream vs fresh gap).",
    }

    steps = []
    cyc = w3_cyc_b
    def step(label: str, delta_cyc: float, eff: float = w3_eff_par, detail: str = "") -> None:
        nonlocal cyc
        cyc += delta_cyc
        steps.append({
            "step": label,
            "delta_cyc_per_b": round(delta_cyc, 4),
            "cum_cyc_per_b": round(cyc, 4),
            "eff_par": round(eff, 4),
            "implied_gbs": round((4.9 * eff) / cyc, 2),
            "detail": detail,
        })

    # Decompose (w5_total_cyc_b - w3_cyc_b) cleanly into named physical/accounting buckets
    base_core_delta = (core_base_cyc_b + bcm_cyc_b) - w3_cyc_b
    step("W3 M3a_lin_w3_composed (5cd0cf17, wd-race t=10 stream)", 0.0, w3_eff_par, "Anchored stage model (no DRAM latency stacked on core cycles)")
    step("Core IPC/BCm accounting (Ir/3.45 + Bcm*17 vs W3 stages)", base_core_delta, w3_eff_par, f"W5 Ir/3.45={core_base_cyc_b:.3f} + Bcm*17={bcm_cyc_b:.3f} = {core_base_cyc_b + bcm_cyc_b:.3f} cyc/B")
    step("+ W5 D1mr * 10 cyc (L2 hit latency stacked)", d1mr_cyc_b, w3_eff_par, f"D1mr/B={d1mr_b:.5f}")
    step("+ W5 DLmr * 180 cyc (DRAM read latency stacked)", dlmr_cyc_b, w3_eff_par, f"DLmr/B={dlmr_b:.5f} (double-counts vs min(compute, DRAM_bw))")
    step("+ W5 DLmw * 90 cyc (DRAM write latency stacked, stream only!)", dlmw_cyc_b, w3_eff_par, f"DLmw/B={dlmw_b:.5f} (omitted in W5 fresh_output!)")
    step("+ W5 L2->L3->L2 coherence (196 cyc/64B line)", coh_cyc_b, w3_eff_par, f"{coh_lines_b:.5f} lines/B across {n_chunks_wd64-1} boundaries + tokens")
    step("+ W5 thread spawn & handoff amortized on 64 MiB wd-64", spawn_eff_b, w3_eff_par, f"Amortized over 67.1 MB (vs 1.34 GB wd-race)")
    step("eff_par change: W3 8.81 (200-chunk) -> W5 9.00 (10-chunk*0.90)", 0.0, eff_par_w5, "Note: at t=20 wd-64 caps at 10 chunks (eff_par=9.0 vs W3 10.7)")

    return {
        "w3_reference_t10_stream_gbs": 13.111,
        "w3_reference_t10_fresh_4k_call_gbs": 10.393,
        "w3_reference_t10_fresh_4k_drop_gbs": 7.621,
        "w3_reference_t10_fresh_thp_gbs": 12.132,
        "w5_reference_t10_stream_gbs": 5.66,
        "w5_repro_t10_stream_gbs": round(w5_repro_gbs, 2),
        "w3_stages_5cd0cf17": w3_stages_note,
        "w5_components_449f26f8": w5_unpacked,
        "waterfall_t10_stream": steps,
        "key_model_differences": {
            "clock_1t_ghz": {"w3": 5.2, "w5": 4.9, "note": "All-core turbo is 4.9 GHz in both; W3 uses 5.2 GHz single-core turbo at t=1."},
            "dram_rw_gbs": {"w3_low_mid_high": [32.0, 35.0, 38.0], "w5": 35.0},
            "dlmw_dram_cyc": {"w3": 0.0, "w5_stream": 90.0, "w5_fresh": 0.0},
            "dlmr_dram_cyc": {"w3": 0.0, "w5_stream": 180.0, "w5_fresh": 0.0},
            "munmap_ns_per_b": {"w3": 0.045, "w5": 0.035},
            "thp_fault_cost": {"w3_cyc_per_b": 0.35, "w5_ns_per_b": 0.015},
            "chunk_cap_t20": {"w3_wd_race_200_chunks": 200, "w5_wd64_10_chunks": 10},
        },
    }


def unified_project_cell(
    raw_b: int,
    gz_b: int,
    arm_label: str,
    cg_d: dict,
    t: int,
    mode: str,
    *,
    is_wd_race: bool = False,
    tok_bb: float = 0.0,
    ooo_ipc: float = 3.45,
) -> dict:
    """Single-assumption i9-10900K model (NO DLmr/DLmw double-counting on top of DRAM ceiling!).

    Central assumptions (identical across W5 CP4, W3 M3a, and W3 fast_bce_direct):
      - Clock: 5.2 GHz at t=1, 4.9 GHz at t>=2.
      - Core cycles/B = Ir/B / ooo_ipc + Bcm/B * 17.0 (branch penalty).
      - Coherence handoff = 196 cyc/64B line ONLY when t>=2 (0 at t=1).
      - Effective parallelism: 1.0 (t=1), 1.62 (t=2 Split-Direct) or 1.85 (t=2 M3a),
        else min(phys * smt(1.22), n_chunks) / (1 + 0.015 * (t - 1)).
      - DRAM R+W ceiling: low=32 / central=35 / high=38 GB/s, using real measured
        Cachegrind DRAM B/B (or gz+out+tok fallback floor).
      - Fresh-mode allocation costs (strictly separate from stream):
          4K pf lock: opt=100, mid=300, pess=600 ns / 4096 B
          THP 2M:     0.35 cyc / B + 0.002 cyc/B trap (W3 anchor; conservative vs W5 0.015 ns/B)
          hugetlb:    0.008 ns / B
          munmap:     0.045 ns / B (drop_included only; W3 anchor)
    """
    freq = 5.2 if t <= 1 else 4.9
    ratio = raw_b / max(gz_b, 1)
    n_chunks = 200 if is_wd_race else max(1, math.ceil(gz_b / (1024 * 1024)))
    ir_b = cg_d["Irefs"] / raw_b
    bcm_b = cg_d["Mispredicts"] / raw_b
    measured_dram_bb = 64.0 * (cg_d.get("LLdmisses_rd", 0) + cg_d.get("LLdmisses_wr", 0)) / raw_b
    # Floor DRAM traffic at compressed read + output write (+ tok spill on multi-thread).
    min_dram_bb = (1.0 / ratio) + 1.0
    dram_bb = max(measured_dram_bb, min_dram_bb)

    if t == 1:
        coh_cyc_b = 0.0
        eff_par = 1.0
    elif t == 2 and "split" in arm_label or (t == 2 and "w5_candidate" in arm_label):
        coh_lines_b = (32768.0 / 64.0 + (tok_bb * raw_b) / 64.0) / raw_b
        coh_cyc_b = coh_lines_b * 196.0
        eff_par = 1.62
    else:
        coh_lines_b = ((max(n_chunks - 1, 0) * 32768.0) / 64.0 + (tok_bb * raw_b) / 64.0) / raw_b
        coh_cyc_b = coh_lines_b * 196.0
        eff_par = w3_eff_cores(t, n_chunks)

    # Sensitivity bands: IPC +/- 12% around central, DRAM 32/35/38 GB/s
    def compute_gbs(ipc_mult: float, dram_gbs: float, pf_ns_b: float = 0.0, munmap_ns_b: float = 0.0) -> tuple[float, str]:
        core_cyc_b = ir_b / (ooo_ipc * ipc_mult) + bcm_b * 17.0 + coh_cyc_b
        cpu_ns_b = (core_cyc_b / freq) / eff_par
        dram_ns_b = dram_bb / dram_gbs
        base_ns_b = max(cpu_ns_b, dram_ns_b)
        tot_ns_b = base_ns_b + pf_ns_b + munmap_ns_b
        bneck = "DRAM" if dram_ns_b >= cpu_ns_b else "CPU/coh"
        if pf_ns_b > 0 and pf_ns_b > base_ns_b * 0.5:
            bneck += "+PF"
        return round(1.0 / tot_ns_b, 2), bneck

    out = {
        "arm": arm_label,
        "mode": mode,
        "threads": t,
        "n_chunks": n_chunks,
        "ir_per_b": round(ir_b, 3),
        "bcm_per_b": round(bcm_b, 5),
        "dram_bb": round(dram_bb, 3),
        "coh_cyc_per_b": round(coh_cyc_b, 3),
        "eff_par": round(eff_par, 3),
    }
    if mode == "stream":
        c_gbs, bneck = compute_gbs(1.0, 35.0)
        lo_gbs, _ = compute_gbs(0.88, 32.0)
        hi_gbs, _ = compute_gbs(1.12, 38.0)
        out.update({"gbs_central": c_gbs, "gbs_low": lo_gbs, "gbs_high": hi_gbs, "bottleneck": bneck})
    else:
        thp_ns_b = 0.352 / freq
        allocs = {}
        for name, pf_ns_b in [
            ("4k_call_only", 300.0 / 4096.0),
            ("4k_drop_included", 300.0 / 4096.0),
            ("thp_2m_call_only", thp_ns_b),
            ("hugetlb_call_only", 0.008),
        ]:
            mm = 0.045 if "drop" in name else 0.0
            c_gbs, bneck = compute_gbs(1.0, 35.0, pf_ns_b, mm)
            lo_gbs, _ = compute_gbs(0.88, 32.0, pf_ns_b * (2.0 if "4k" in name else 1.0), mm)
            hi_gbs, _ = compute_gbs(1.12, 38.0, pf_ns_b * (0.33 if "4k" in name else 1.0), mm)
            allocs[name] = {"central": c_gbs, "low": lo_gbs, "high": hi_gbs, "bottleneck": bneck}
        out["alloc"] = allocs
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--cp4-cg", type=Path, required=True, help="Path to cp4_cachegrind.json")
    args = ap.parse_args()

    cp4 = json.loads(args.cp4_cg.read_text())
    w5_params = json.loads((DATA / "cp1_frozen_params.json").read_text())
    w5_cen = json.loads((DATA / "w4_census_ref.json").read_text())
    w5_ho_cg = json.loads((DATA / "cp2_heldout_cg.json").read_text())
    w5_ho_st = json.loads((DATA / "cp2_heldout_stats.json").read_text())

    waterfall = build_waterfall(w5_params, w5_ho_cg["wd-64"], w5_cen["corpora"]["wd-64"], w5_ho_st["wd-64"])

    # Unified single-assumption table across wd-64 (10 chunks), wd-race (1.34 GB, 200 chunks),
    # plus matched CP4 slices (cg_wd-16, cg_source-8, cg_binary-8, w3_source, w3_binary).
    unified_stream = []
    unified_fresh = []

    # 1. wd-64 (10 chunks) & wd-race (1.34 GB, 200 chunks) from CP4 cg_wd-16 counters (identical corpus family, exact CP4 code!)
    cg_wd = cp4["stream"]["cg_wd-16"]
    raw_wd = cg_wd["raw_bytes"]
    gz_wd = int(raw_wd / 6.609)
    for label, is_race in [("wd-64 (10 chunks)", False), ("wd-race (1.34 GB, 200 chunks)", True)]:
        raw_use = 1_340_000_000 if is_race else 67_098_931
        gz_use = int(raw_use / (6.694 if is_race else 6.609))
        for t, arm_key, ooo, tok_bb in [
            (1, "w5_candidate_t1", 2.95, 0.0),
            (1, "w3_fast_bce_direct_t1", 2.95, 0.0),
            (1, "w3_m3a_lin_composed_t1", 3.45, 0.0),
            (2, "w5_candidate_t2", 3.20, 0.09),
            (2, "w3_m3a_lin_composed_t2", 3.45, 0.23),
            (4, "w5_candidate_t4", 3.45, 0.207),
            (4, "w3_m3a_lin_composed_t4", 3.45, 0.235),
            (10, "w5_candidate_t4", 3.45, 0.207),
            (10, "w3_m3a_lin_composed_t4", 3.45, 0.235),
            (20, "w5_candidate_t4", 3.45, 0.207),
            (20, "w3_m3a_lin_composed_t4", 3.45, 0.235),
        ]:
            # Scale raw counts cleanly via cg_wd-16 per-byte rates
            src_d = cg_wd["arms"][arm_key]
            scaled_d = {k: (src_d[k] / raw_wd) * raw_use for k in ("Irefs", "Mispredicts", "LLdmisses_rd", "LLdmisses_wr") if k in src_d}
            row = unified_project_cell(raw_use, gz_use, arm_key.replace("_t4", f"_t{t}"), scaled_d, t, "stream", is_wd_race=is_race, tok_bb=tok_bb, ooo_ipc=ooo)
            row["corpus"] = label
            unified_stream.append(row)

    # Fresh table on wd-64 & wd-race using CP4 fresh counters (note: w5_candidate t=4 retains W3!)
    cg_wd_f = cp4["fresh"]["cg_wd-16"]
    raw_wd_f = cg_wd_f["raw_bytes"]
    for label, is_race in [("wd-64 (10 chunks)", False), ("wd-race (1.34 GB, 200 chunks)", True)]:
        raw_use = 1_340_000_000 if is_race else 67_098_931
        gz_use = int(raw_use / (6.694 if is_race else 6.609))
        for t, arm_key, ooo, tok_bb in [
            (1, "w5_candidate_t1", 2.95, 0.0),
            (1, "w3_fast_bce_direct_t1", 2.95, 0.0),
            (2, "w5_candidate_t2", 3.20, 0.09),
            (4, "w5_candidate_t4", 3.45, 0.235),
            (4, "w5_highthread_t4", 3.45, 0.235),
            (4, "w3_m3a_lin_composed_t4", 3.45, 0.235),
            (10, "w5_candidate_t4", 3.45, 0.235),
            (10, "w3_m3a_lin_composed_t4", 3.45, 0.235),
        ]:
            src_d = cg_wd_f["arms"][arm_key]
            scaled_d = {k: (src_d[k] / raw_wd_f) * raw_use for k in ("Irefs", "Mispredicts", "LLdmisses_rd", "LLdmisses_wr") if k in src_d}
            row = unified_project_cell(raw_use, gz_use, arm_key.replace("_t4", f"_t{t}"), scaled_d, t, "fresh", is_wd_race=is_race, tok_bb=tok_bb, ooo_ipc=ooo)
            row["corpus"] = label
            unified_fresh.append(row)

    # 2. Additional matched CP4 corpora (cg_source-8, cg_binary-8, w3_source, w3_binary) at t=1,2,4
    corp_gz = {
        "cg_source-8": 1_333_137,
        "cg_binary-8": 3_470_000,
        "w3_source": 387_871,
        "w3_binary": 4_914_340,
    }
    for cname, gz_b in corp_gz.items():
        if cname not in cp4["stream"]:
            continue
        raw_b = cp4["stream"][cname]["raw_bytes"]
        for t, arm_key, ooo, tok_bb in [
            (1, "w5_candidate_t1", 2.95, 0.0),
            (1, "w3_fast_bce_direct_t1", 2.95, 0.0),
            (1, "w3_m3a_lin_composed_t1", 3.45, 0.0),
            (2, "w5_candidate_t2", 3.20, 0.12),
            (2, "w3_m3a_lin_composed_t2", 3.45, 0.25),
            (4, "w5_candidate_t4", 3.45, 0.22),
            (4, "w3_m3a_lin_composed_t4", 3.45, 0.25),
        ]:
            if arm_key not in cp4["stream"][cname]["arms"]:
                continue
            row = unified_project_cell(raw_b, gz_b, arm_key, cp4["stream"][cname]["arms"][arm_key], t, "stream", tok_bb=tok_bb, ooo_ipc=ooo)
            row["corpus"] = cname
            unified_stream.append(row)

    out = {
        "disclaimer": "Mechanistic i9-10900K architectural models calibrated from deterministic Cachegrind counters — NOT measured bare-metal throughput.",
        "cp4_candidate_sha": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "w3_model_sha": "5cd0cf1772a5794a69d43cb030642de354328683",
        "w5_model_sha": "449f26f8e65a3fdd079a31722210dc8a2baae579",
        "waterfall_reconciliation": waterfall,
        "unified_single_assumption_stream": unified_stream,
        "unified_single_assumption_fresh": unified_fresh,
    }
    out_path = DATA / "cp4_i9_reconciliation.json"
    out_path.write_text(json.dumps(out, indent=2) + "\n")

    print("=== WATERFALL RECONCILIATION (W3 13.11 GB/s vs W5 5.66 GB/s at t=10 stream) ===")
    for s in waterfall["waterfall_t10_stream"]:
        print(f"  {s['step']:62s} d={s['delta_cyc_per_b']:+6.3f} cum={s['cum_cyc_per_b']:5.3f} eff={s['eff_par']:.2f} => {s['implied_gbs']:5.2f} GB/s")
    print(f"\n=== W5 cp3 repro check: {waterfall['w5_repro_t10_stream_gbs']} GB/s (expected 5.66) ===")
    print("\n=== UNIFIED SINGLE-ASSUMPTION STREAM (wd-64 vs wd-race) ===")
    for r in unified_stream:
        if r["corpus"].startswith("wd-"):
            print(f"  {r['corpus']:28s} t={r['threads']:2d} {r['arm']:25s} central={r['gbs_central']:5.2f} [{r['gbs_low']:5.2f}, {r['gbs_high']:5.2f}] ({r['bottleneck']})")


if __name__ == "__main__":
    main()
