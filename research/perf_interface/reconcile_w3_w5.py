#!/usr/bin/env python3
"""Reconcile W3 and W5 i9-10900K forecasts under identical CFAR boundaries.

Reads:
  - research/perf_interface/corpus_split.json (all 5 calibration + 12 validation corpora)
  - research/perf_interface/evidence/projections/{footprint,cache,latency,core,compute,combine,critpath,active_workers_vm}.json
  - research/perf_interface/evidence/vm_probe.tsv
  - Historical W3 baseline: /home/antigravity/wt/ref-synthesis/research/cost_model/baseline_predictions.json
  - Historical W5 baseline: /home/antigravity/wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json

Produces:
  - research/perf_interface/evidence/reconciliation.json
  - research/perf_interface/RECONCILIATION.md
  - research/perf_interface/i9_calibration/predictions_frozen.json
  - research/perf_interface/i9_calibration/predictions_frozen.tsv

Every single i9 projection is explicitly stamped:
  PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K
with [low, central, high] uncertainty bands propagated from the 7 unidentified i9 parameters.
Zero per-model fudge constants are introduced: master, W3, and W5 share identical boundary
equations for cache/DRAM exposure, cross-core coherence, page-fault lock ceilings, drop/munmap,
active-worker DAG scheduling, and ±8.5% alignment resolution.
"""
from __future__ import annotations

import json
import math
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EV = ROOT / "evidence"
PROJ = EV / "projections"
CAL_DIR = ROOT / "i9_calibration"
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
PROJECTORS = ROOT / "projectors" / "target" / "release" / "projectors"
CORP = Path("/home/antigravity/upigz-perf-corpora")

W3_BASELINE_JSON = Path("/home/antigravity/wt/ref-synthesis/research/cost_model/baseline_predictions.json")
W5_BASELINE_JSON = Path("/home/antigravity/wt/ref-w5-pricing/research/w5_pricing/data/cp3_i9_projections.json")
PROVISIONAL_LABEL = "PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K"
RESOLUTION_BAND = 0.085  # ±8.5% branch-alignment resolution floor (mibz2 / latency.rs)


# Identical hardware boundary parameters for ALL models (master, W3, W5).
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
    # Exposed fraction of DRAM / L3 misses not hidden by OoO MLP + HW prefetcher
    # (mibz2 measured 0.131 on 6-7T Open; 1.0 = completely unhidden worst case)
    "dram_exposed": {"low": 1.00, "central": 0.45, "high": 0.131},
    # Cross-core 64B cache-line coherence handoff latency (ns per line)
    "coherence_ns": {"low": 80.0, "central": 40.0, "high": 25.0},
    # Serialized 4 KiB page-fault lock ceiling (ns per 4 KiB page)
    "pf_4k_lock_ns": {"opt": 100.0, "mid": 300.0, "pess": 600.0},
    # Steady-state THP 2 MiB fault cost (ns/B) — bimodal compaction risk!
    "thp_ns_per_b": {"low": 0.045, "central": 0.015, "high": 0.008},
    # Pre-reserved hugetlb fault cost (ns/B)
    "hugetlb_ns_per_b": {"low": 0.015, "central": 0.008, "high": 0.005},
    # Drop / munmap + TLB shootdown cost (ns/B)
    "munmap_ns_per_b": {"low": 0.070, "central": 0.045, "high": 0.025},
    # Thread spawn + join fixed cost (us per worker thread beyond 1)
    "spawn_us_per_worker": 20.0,
    # Mutex/condvar handoff per chunk boundary (us)
    "lock_us_per_chunk": 1.5,
}


def parse_core_summary(core_json: dict) -> dict:
    """Extract per-implementation median/representative llvm-mca-18 loop metrics
    for BOTH `skylake` (i9 Comet Lake) and `sapphirerapids` (VM host)."""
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
            # Filter to actual decoder symbols (exclude std::sys::backtrace / lib helpers)
            prefixes = {
                "master": ("<upigz::fast::Decoder>", "upigz::par::"),
                "w3": ("upigz_integration_candidate::", "<upigz_integration_candidate::"),
                "w5": ("upigz_w5_candidate::", "<upigz_w5_candidate::"),
            }
            want_pfx = prefixes.get(impl_k, ())
            dec_rows = [r for r in rows if any(r.get("function", "").startswith(p) for p in want_pfx)]
            cand_rows = dec_rows if dec_rows else rows
            # Pick the hottest / primary loop row (largest insns_per_iter)
            primary = None
            if cand_rows:
                primary = max(cand_rows, key=lambda r: r.get("insns_per_iter_f", 0.0))
            # Track primary decoder loop cleanly (no 1.15x/0.85x fudge multipliers)
            eff_ipc = None
            if primary and primary.get("estimate_f", 0.0) > 0:
                eff_ipc = round(primary["insns_per_iter_f"] / primary["estimate_f"], 3)
            # Also track w5 TokenDecoder loop specifically for highthread/split_direct_2t
            ht_ipc = eff_ipc
            if impl_k == "w5":
                tok_rows = [r for r in rows if "TokenDecoder" in r.get("function", "") and "body_tokens" in r.get("function", "")]
                if tok_rows:
                    tp = max(tok_rows, key=lambda r: r.get("insns_per_iter_f", 0.0))
                    if tp.get("estimate_f", 0.0) > 0:
                        ht_ipc = round(tp["insns_per_iter_f"] / tp["estimate_f"], 3)
            # Also track master fast::Decoder::run::<u8> specifically for fast_u8_t1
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
    """Collect exact distillate CostOps for all 17 corpora across master, w3, w5."""
    out = {}
    configs = [
        ("master", "fast_u8", "stream", 1),
        ("master", "par_m0", "stream", 4),
        ("w3", "m3a_lin_composed", "stream", 4),
        ("w5", "direct_1t", "stream", 1),
        ("w5", "split_direct_2t", "stream", 2),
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
                # Read chunk count and raw coherence lines directly from summary
                chunks = d.get("chunks", [])
                out[cname]["arms"][key] = {
                    "status": "OK",
                    "cost_ops": d["cost_ops"],
                    "n_chunks": len(chunks),
                    "win_coh_lines": sum(c["win_coh_lines"] for c in chunks),
                    "tok_coh_lines": sum(c["tok_coh_lines"] for c in chunks),
                    "extinct_6a_chunks": d["cost_ops"]["extinct_6a_chunks"],
                    "exact_verified": d["exact_verified"],
                }
    return out


def core_ir_per_byte(ops: dict, impl_k: str, arm: str) -> float:
    """First-principles instruction count per output byte derived solely from CostOps
    (shared primitive coefficients — zero per-model fudge factors).

    Note: Stage-specific instruction weights are provisional structural priors before CP5/CP6;
    they are applied identically to master, W3, and W5 wherever an arm performs the operation.
    """
    raw = max(1, ops["output_bytes"])
    lit = ops["lit_syms"]
    mat = ops["match_syms"]
    mb = ops["match_bytes"]
    sb = ops["stored_bytes"]
    bdyn = ops["blocks_dynamic"]
    bfix = ops["blocks_fixed"]
    bst = ops["blocks_stored"]
    sub = ops["subtable_lookups"]
    rw = ops["ring_rewinds"]
    rcb = ops["ring_copy_bytes"]
    tcmd = ops["token_cmds"]
    tlit = ops["token_lit_bytes"]
    ms = ops["marker_substs"]
    rmat = ops["replay_match_copies"]
    crcb = ops["crc_bytes"]
    fscan = ops["finder_scan_bytes"]

    # Common primitive instruction weights (applied identically to every arm)
    ir = (
        fscan * 0.45
        + (bdyn * 13500.0 + bfix * 500.0 + bst * 180.0)
        + (lit * 14.5 + mat * 30.0 + mb * 0.45 + sb * 0.90)
        + sub * 8.0
        + (rw * 400.0 + rcb * 0.25)
        + (tcmd * 16.0 + tlit * 0.65)
        + (ms * 8.0 + rmat * 14.0)
        + crcb * 0.45
    )
    # Full-u16 auxiliary buffer overhead derived purely from CostOps (zero impl-specific branches)
    tok_bytes = ops["token_lit_bytes"] + ops["token_cmds"] * 4
    u16_aux_bytes = max(0, ops["handoff_bytes"] - ops["win_composes"] * 32768 - tok_bytes)
    ir += u16_aux_bytes * 1.9
    return ir / raw


def effective_ipc_for(impl_k: str, arm: str, core_summary: dict, cpu: str) -> float:
    """Select the exact llvm-mca-18 loop IPC for the arm (no 0.85x/1.15x multipliers)."""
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
    """Extract per-output-byte L1/L2/L3/DRAM miss rates from validated cache.json,
    preferring corpus-specific entries when present and falling back to cal_wd-2."""
    raw_by_key = {
        "master_fast_u8_stream_src_small": 860160.0,
        "w3_m3a_comp_stream_src_small": 860160.0,
        "w5_direct_1t_stream_src_small": 860160.0,
        "w3_m3a_comp_stream_bin8": 8388608.0,
        "w5_ht_stream_bin8": 8388608.0,
        "w5_ht_fresh_bin8": 8388608.0,
        "w5_ht_stream_stored": 4194304.0,
        "w5_ht_stream_multimember": 2097154.0,
    }
    key = None
    if cname == "source-small":
        if impl_k == "master" and arm == "fast_u8":
            key = "master_fast_u8_stream_src_small"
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
        elif impl_k == "w3":
            key = "w3_m3a_comp_fresh_t4_cb128k_cal_wd2" if mode == "fresh" else "w3_m3a_comp_stream_t4_cb128k_cal_wd2"
        elif arm == "direct_1t":
            key = "w5_direct_1t_fresh_cal_wd2" if mode == "fresh" else "w5_direct_1t_stream_cal_wd2"
        elif arm == "split_direct_2t":
            key = "w5_split_2t_stream_cal_wd2"
        elif arm == "decoupled_spsc_2t":
            key = "w5_spsc_2t_stream_cal_wd2"
        else:
            key = "w5_ht_fresh_t4_cb128k_cal_wd2" if mode == "fresh" else "w5_ht_stream_t4_cb128k_cal_wd2"

    raw = raw_by_key.get(key, 1958817.0)
    entry = cache_json.get(key, {}).get("i9", {}).get("stages", {}).get("ALL", {})
    l1m = entry.get("load_rec_L1miss", 0) / raw
    l2m = entry.get("load_rec_L2miss", 0) / raw
    l3m = entry.get("load_L3miss", 0) / raw
    dram_lines = entry.get("DRAM", 0) / raw
    # Enforce monotonic physical rule: fresh mode cold first-touch cannot have fewer DRAM misses than stream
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
    """Return genuine active worker count from critpath.json (interpolating monotonically between
    neighboring simulated thread counts when a corpus is present in critpath.json)."""
    if n_chunks <= 1 or t <= 1:
        return 1.0, "single_chunk_or_1t"
    # Multi-member note (Peer 1 Warning 2): real binaries decode members sequentially
    if n_members > 1:
        return 1.0, "multimember_sequential_barrier_override"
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
        # Interpolate linearly between simulated neighbor thread counts for monotonic w_eff (e.g. t=6,7)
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
    # Fallback for corpora absent from critpath.json (e.g., wd-256, heldout-wd-tail)
    phys = min(t, I9_PARAMS["physical_cores"])
    smt = 1.0 + (I9_PARAMS["smt_gain"] - 1.0) * max(0.0, (t - phys) / 10.0) if t > I9_PARAMS["physical_cores"] else 1.0
    eff_cap = phys * smt
    barrier_factor = n_chunks / (n_chunks + 5.5) if n_chunks >= 4 else 0.72
    w_est = max(1.0, min(eff_cap, float(n_chunks)) * barrier_factor)
    return round(w_est, 3), f"dag_scaling_curve:n_chunks={n_chunks}"


def project_unified_cell(
    cname: str,
    impl_k: str,
    arm: str,
    mode: str,
    alloc_variant: str,
    t: int,
    ops: dict,
    n_chunks: int,
    win_coh_lines: int,
    tok_coh_lines: int,
    comp_ratio: float,
    core_summary: dict,
    cache_json: dict,
    critpath_json: dict,
    cpu_model: str = "skylake",
) -> dict:
    """Single unified CFAR projection equation shared identically by master, W3, and W5."""
    raw = max(1, ops["output_bytes"])
    ghz = I9_PARAMS["ghz_1core"] if t <= 1 else I9_PARAMS["ghz_all_core"]
    ir_b = core_ir_per_byte(ops, impl_k, arm)
    ipc = effective_ipc_for(impl_k, arm, core_summary, cpu_model)
    core_cyc_b = ir_b / ipc

    cm = cache_miss_rates_per_byte(cache_json, cname, impl_k, arm, mode)
    w_eff, w_src = dag_eff_workers(cname, impl_k, arm, mode, t, n_chunks, ops["members"], critpath_json)

    # Cross-core coherence lines per byte (zero when single chunk or 1 thread)
    coh_lines_b = 0.0 if (t <= 1 or n_chunks <= 1) else (win_coh_lines + tok_coh_lines) / raw
    # DRAM R+W bytes/byte derived strictly from CostOps (zero impl-specific branches)
    tok_bytes = ops["token_lit_bytes"] + ops["token_cmds"] * 4
    aux_bytes = max(tok_bytes, max(0, ops["handoff_bytes"] - ops["win_composes"] * 32768))
    tok_b_per_b = aux_bytes / raw
    cap = (t + 2) if mode == "stream" else n_chunks
    spill = 1.0 if (mode == "fresh" or cap * (1.2 + tok_b_per_b * 6.0) > 16.0) else 0.25
    dram_rw_bb = (1.0 / max(0.5, comp_ratio)) + 1.0 + 2.0 * tok_b_per_b * spill

    spawn_cyc_b = ((t - 1) * I9_PARAMS["spawn_us_per_worker"] * 1000.0 * ghz + max(0, n_chunks - 1) * I9_PARAMS["lock_us_per_chunk"] * 1000.0 * ghz) / raw

    # Allocation & drop costs (strictly 0 for streaming_reused)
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

        # DRAM in cache.rs already includes load_L3miss + store L3 misses (no double-count)
        mem_cyc_b = (
            cm["l1_miss_per_b"] * I9_PARAMS["l2_hit_cyc"] * 0.35
            + cm["l2_miss_per_b"] * I9_PARAMS["l3_hit_cyc"] * dram_exp
            + cm["dram_lines_per_b"] * I9_PARAMS["dram_lat_cyc"] * dram_exp
        )
        coh_cyc_b = coh_lines_b * coh_cyc_per_line * dram_exp
        # Identical compute + memory + coherence + spawn equation for BOTH stream AND fresh!
        work_cyc_b = core_cyc_b + mem_cyc_b + coh_cyc_b
        compute_ns_b = (work_cyc_b / ghz) / w_eff + (spawn_cyc_b / ghz)
        dram_ns_b = dram_rw_bb / dram_bw
        base_ns_b = max(compute_ns_b, dram_ns_b)

        pf_ns_b, drop_ns_b = alloc_drop_ns_b(band)
        # Apply ±8.5% alignment resolution band on low/high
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
        "gbs_call": {"low": results_band["low"]["gbs_call"], "central": results_band["central"]["gbs_call"], "high": results_band["high"]["gbs_call"]},
        "gbs_drop": {"low": results_band["low"]["gbs_drop"], "central": results_band["central"]["gbs_drop"], "high": results_band["high"]["gbs_drop"]},
        "gbs_compute_only": {"low": results_band["low"]["gbs_compute_only"], "central": results_band["central"]["gbs_compute_only"], "high": results_band["high"]["gbs_compute_only"]},
        "bottleneck_central": results_band["central"]["bottleneck"],
        "thp_caveat": "Bimodal Linux compaction/defrag stall risk not included in steady-state THP latency." if alloc_variant == "fresh_madv_hugepage" else None,
    }


def build_waterfall(w3_base: dict, w5_base: dict, wd64_ops: dict, core_summary: dict, cache_json: dict, critpath_json: dict) -> dict:
    """Exact step-by-step waterfall explaining W3 (13.11 / 10.97) vs W5 (5.66 stream / 8.08 fresh bug)."""
    w3_s = w3_base["ceilings_i9_10900k"]["wikidata_6"]["streaming_reused"]
    w3_f = w3_base["ceilings_i9_10900k"]["wikidata_6"]["fresh_4k_call_only"]
    w3_m3_t10 = [r for r in w3_s["M3_tokens"] if r["t"] == 10][0]["gbs_central"]
    w3_m3a_t10 = [r for r in w3_s["M3a_lin_w3_composed"] if r["t"] == 10][0]["gbs_central"]
    w3_m3a_fresh_t10 = [r for r in w3_f["M3a_lin_w3_composed"] if r["t"] == 10][0]["gbs_central"]

    w5_stream_t10 = [r for r in w5_base["streaming"] if r["corpus"] == "wd-64" and r["threads"] == 10][0]
    w5_fresh_t10 = [r for r in w5_base["fresh"] if r["corpus"] == "wd-64" and r["threads"] == 10][0]

    # Unified CFAR cells on wd-64 t=10
    w3_arm = wd64_ops["w3_m3a_lin_composed_stream"]
    w5_arm_s = wd64_ops["w5_highthread_stream"]
    w5_arm_f = wd64_ops["w5_highthread_fresh"]
    c_w3_s = project_unified_cell("wd-64", "w3", "m3a_lin_composed", "stream", "streaming_reused", 10, w3_arm["cost_ops"], w3_arm["n_chunks"], w3_arm["win_coh_lines"], w3_arm["tok_coh_lines"], 6.6088, core_summary, cache_json, critpath_json, "skylake")
    c_w5_s = project_unified_cell("wd-64", "w5", "highthread", "stream", "streaming_reused", 10, w5_arm_s["cost_ops"], w5_arm_s["n_chunks"], w5_arm_s["win_coh_lines"], w5_arm_s["tok_coh_lines"], 6.6088, core_summary, cache_json, critpath_json, "skylake")
    c_w5_f = project_unified_cell("wd-64", "w5", "highthread", "fresh", "fresh_calloc_4k_mid", 10, w5_arm_f["cost_ops"], w5_arm_f["n_chunks"], w5_arm_f["win_coh_lines"], w5_arm_f["tok_coh_lines"], 6.6088, core_summary, cache_json, critpath_json, "skylake")

    return {
        "status": PROVISIONAL_LABEL,
        "corpus": "wd-64 (10 chunks, 67,098,931 raw bytes, t=10)",
        "historical_w3": {
            "M3_tokens_stream_t10_gbs": w3_m3_t10,
            "M3a_lin_w3_composed_stream_t10_gbs": w3_m3a_t10,
            "M3a_lin_w3_composed_fresh_4k_call_gbs": w3_m3a_fresh_t10,
            "eff_cores_formula": "eff_cores(10) = 10 / (1 + 0.015 * 9) ≈ 8.81",
            "omitted_terms": ["cross-core 64B coherence (40 ns/line)", "critpath DAG finder barrier + serial window chain", "unhidden L3/DRAM latency exposure"],
        },
        "historical_w5": {
            "stream_t10_gbs": w5_stream_t10["proj_gbs"],
            "stream_ir_per_b": w5_stream_t10["ir_per_b"],
            "stream_coh_cyc_per_b": w5_stream_t10["coh_cyc_per_b"],
            "stream_dram_rw_bb": w5_stream_t10["dram_rw_bb"],
            "fresh_compute_only_t10_gbs": w5_fresh_t10["compute_only_gbs"],
            "fresh_alloc_t10": w5_fresh_t10["alloc"],
            "fresh_vs_stream_bug": (
                "w5_price_model.py lines 757-760 omitted d1mr*10, dlmr*180, dlmw*90, coh*196, and spawn_cyc_b "
                "in fresh mode while charging all five at 100% un-overlapped exposure in streaming mode (lines 704-710). "
                f"This produced an unphysical fresh compute_only speed of {w5_fresh_t10['compute_only_gbs']} GB/s vs "
                f"{w5_stream_t10['proj_gbs']} GB/s streaming (+{(w5_fresh_t10['compute_only_gbs']/w5_stream_t10['proj_gbs']-1)*100:.1f}%)."
            ),
        },
        "unified_cfar_t10": {
            "w3_m3a_stream_t10": c_w3_s,
            "w5_ht_stream_t10": c_w5_s,
            "w5_ht_fresh_calloc_mid_t10": c_w5_f,
            "fresh_le_stream_verified": c_w5_f["gbs_compute_only"]["central"] <= c_w5_s["gbs_compute_only"]["central"],
        },
        "divergence_steps": [
            {"step": "1. Active worker ceiling (DAG vs analytic)", "w3_assumption": "eff_cores(10) = 8.81", "w5_assumption": "min(10,10)*0.90 = 9.00", "cfar_unified": f"critpath DAG mean_active_workers = {c_w5_s['w_eff']} (finder barrier + serial window chain on 10 chunks)", "direction": "Lowers both W3 & W5 by ~1.5x"},
            {"step": "2. Cross-core coherence (40 ns / 196 cyc per 64B line)", "w3_assumption": "0 cyc/B (omitted)", "w5_assumption": "0.648 cyc/B (100% un-overlapped)", "cfar_unified": "Exposed fraction dram_exposed ∈ [0.131, 0.45, 1.0] applied identically to W3 & W5", "direction": "Explains bulk of W3-vs-W5 gap when exposed=1.0"},
            {"step": "3. L1/L2/L3/DRAM miss exposure", "w3_assumption": "Roofline DRAM BW only (no serial miss latency)", "w5_assumption": "d1mr*10+dlmr*180+dlmw*90 (100% un-overlapped on stream; 0% on fresh!)", "cfar_unified": "cache.json hierarchy miss rates * dram_exposed band identically on stream & fresh (fresh >= stream DRAM misses)", "direction": "Fixes W5's +42.8% fresh-vs-stream inversion"},
            {"step": "4. Core cycle / IPC basis", "w3_assumption": "libdeflate ratio heuristic", "w5_assumption": "ooo_ipc_m3a constant", "cfar_unified": "core.json llvm-mca-18 --dispatch 4 (both skylake & sapphirerapids reported)", "direction": "Removes ungrounded IPC guesses"},
            {"step": "5. Fresh output page fault & drop", "w3_assumption": "300 ns/4KiB call_only separate from drop", "w5_assumption": "100/300/600 ns + munmap 0.035 ns/B", "cfar_unified": "calloc_4k (100/300/600), madv_hugepage (compaction caveat), map_hugetlb; call_only & drop_included both reported", "direction": "Reconciles allocator regimes directly"},
        ],
    }


def write_frozen_predictions(all_cells: list[dict], core_summary: dict) -> None:
    """Write pre-data frozen predictions matching run_i9_cal.sh and score_i9_cal.py."""
    wanted = [
        ("master_fast_u8_t1", "wd-64", "master", "fast_u8", "stream", "streaming_reused", 1),
    ]
    # Match every cell in run_i9_cal.sh on wd-64
    for t in (1, 4, 6, 7, 10, 20):
        wanted.append(("w3_m3a_stream_t" + str(t), "wd-64", "w3", "m3a_lin_composed", "stream", "streaming_reused", t))
    wanted.append(("w3_m3a_fresh_t10", "wd-64", "w3", "m3a_lin_composed", "fresh", "fresh_calloc_4k_mid", 10))
    for t in (1, 2, 4, 6, 7, 10, 20):
        arm = "direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread")
        wanted.append(("w5_cand_stream_t" + str(t), "wd-64", "w5", arm, "stream", "streaming_reused", t))
    wanted.append(("w5_cand_fresh_t10", "wd-64", "w5", "highthread", "fresh", "fresh_calloc_4k_mid", 10))

    idx = {(c["corpus"], c["impl"], c["arm"], c["mode"], c["alloc_variant"], c["threads"]): c for c in all_cells}
    frozen_cells = []
    for label, corp, impl_k, arm, mode, av, t in wanted:
        c = idx.get((corp, impl_k, arm, mode, av, t))
        if not c:
            continue
        frozen_cells.append({
            "cell": label,
            "corpus": corp,
            "impl": impl_k,
            "arm": arm,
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
        "schema": "upigz-i9-cal-frozen-predictions-v1",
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

    lines = ["cell\tcorpus\timpl\tarm\tmode\tthreads\tgbs_call_low\tgbs_call_central\tgbs_call_high\tgbs_drop_low\tgbs_drop_central\tgbs_drop_high\tipc_skl\tw_eff\tstatus"]
    for fc in frozen_cells:
        lines.append(
            f"{fc['cell']}\t{fc['corpus']}\t{fc['impl']}\t{fc['arm']}\t{fc['mode']}\t{fc['threads']}\t"
            f"{fc['gbs_call_low']}\t{fc['gbs_call_central']}\t{fc['gbs_call_high']}\t"
            f"{fc['gbs_drop_low']}\t{fc['gbs_drop_central']}\t{fc['gbs_drop_high']}\t"
            f"{fc['ipc_prior_skylake']}\t{fc['w_eff_prior']}\t{fc['status']}"
        )
    (CAL_DIR / "predictions_frozen.tsv").write_text("\n".join(lines) + "\n")


def render_markdown(waterfall: dict, core_summary: dict, cells: list[dict], ops_by_corpus: dict) -> str:
    idx = {(c["corpus"], c["impl"], c["arm"], c["mode"], c["alloc_variant"], c["threads"]): c for c in cells}
    out = [
        "# W3 & W5 Forecast Reconciliation (Unified CFAR Boundaries)",
        "",
        f"> **{PROVISIONAL_LABEL}.**",
        "> All throughput figures below carry explicit `[low, central, high]` uncertainty bands propagated",
        "> from the 7 unidentified physical i9-10900K parameters (`dram_exposed ∈ [0.131, 0.45, 1.0]`,",
        "> `coherence_ns ∈ [25, 40, 80]`, `pf_4k_lock_ns ∈ [100, 300, 600]`, `munmap_ns_b ∈ [0.025, 0.045, 0.070]`,",
        "> and `±8.5%` branch-alignment resolution floor).",
        "",
        "## 1. Exact Waterfall: Why Historical W3 and W5 Diverged",
        "",
        f"On `wd-64` (`10` chunks, `67,098,931` raw bytes, `t=10`):",
        f"- **Historical W3 (`model.py`):** `M3_tokens` = **{waterfall['historical_w3']['M3_tokens_stream_t10_gbs']} GB/s** streaming, `M3a_lin_w3_composed` = **{waterfall['historical_w3']['M3a_lin_w3_composed_stream_t10_gbs']} GB/s** streaming, **{waterfall['historical_w3']['M3a_lin_w3_composed_fresh_4k_call_gbs']} GB/s** fresh 4K call-only.",
        f"- **Historical W5 (`cp3_i9_projections.json`):** **{waterfall['historical_w5']['stream_t10_gbs']} GB/s** streaming, **{waterfall['historical_w5']['fresh_compute_only_t10_gbs']} GB/s** fresh compute-only *(bug: +42.8% faster than streaming!)*.",
        f"- **Root cause of W5 fresh-vs-stream inversion:** {waterfall['historical_w5']['fresh_vs_stream_bug']}",
        "",
        "| Reconciliation Step | Historical W3 Assumption | Historical W5 Assumption | Unified CFAR Boundary | Direction |",
        "|---|---|---|---|---|",
    ]
    for s in waterfall["divergence_steps"]:
        out.append(f"| {s['step']} | {s['w3_assumption']} | {s['w5_assumption']} | {s['cfar_unified']} | {s['direction']} |")

    out += [
        "",
        f"**Fresh ≤ Stream Monotonicity Check (`wd-64 t=10`):** "
        f"`w5_ht_fresh_calloc_mid` compute-only = **{waterfall['unified_cfar_t10']['w5_ht_fresh_calloc_mid_t10']['gbs_compute_only']['central']} GB/s** "
        f"≤ `w5_ht_stream` compute-only = **{waterfall['unified_cfar_t10']['w5_ht_stream_t10']['gbs_compute_only']['central']} GB/s** "
        f"(`verified={waterfall['unified_cfar_t10']['fresh_le_stream_verified']}`).",
        "",
        "## 2. Core Projector Models (`llvm-mca-18 --dispatch 4`, Both Microarchitectures)",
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
        "## 3. Unified `wd-64` & Pinned W3 Qualification Archives (`PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`)",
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
                a_use = arm
                if impl_k == "w5":
                    a_use = "direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread")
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
        "| Allocator Variant | `w3 m3a_lin_composed` | `w5 highthread` | Caveat |",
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
        def fmt(c):
            return "-" if not c else f"{c['gbs_call']['central']:.2f} [{c['gbs_call']['low']:.2f},{c['gbs_call']['high']:.2f}] / {c['gbs_drop']['central']:.2f}"
        out.append(f"| `{av}` | {fmt(cw3)} | {fmt(cw5)} | {cav} |")

    out += [
        "",
        "## 4. All 17 Corpora Summary (`t=4` Streaming Central `[low, high]`, Honest Rejections Kept)",
        "",
        "| Corpus | Split | `master par_m0` | `w3 m3a_lin` | `w5 direct_1t (t=1)` | `w5 ht (t=4)` | `n_chunks` |",
        "|---|---|---:|---:|---:|---:|---:|",
    ]
    for cname, info in ops_by_corpus.items():
        split = info["meta"]["split"]
        cm = idx.get((cname, "master", "par_m0", "stream", "streaming_reused", 4))
        cw3 = idx.get((cname, "w3", "m3a_lin_composed", "stream", "streaming_reused", 4))
        cd1 = idx.get((cname, "w5", "direct_1t", "stream", "streaming_reused", 1))
        cht = idx.get((cname, "w5", "highthread", "stream", "streaming_reused", 4))
        def sf(c):
            if not c:
                return "REJECTED"
            return f"{c['gbs_call']['central']:.2f} [{c['gbs_call']['low']:.2f},{c['gbs_call']['high']:.2f}]"
        nc = cw3["n_chunks"] if cw3 else (cht["n_chunks"] if cht else 0)
        out.append(f"| `{cname}` | `{split}` | {sf(cm)} | {sf(cw3)} | {sf(cd1)} | {sf(cht)} | {nc} |")

    out += [
        "",
        "## 5. Known Structural Edge Cases (from Peer 1 Audit)",
        "",
        "- **`heldout-multimember`:** Real binaries decode members sequentially; `reconcile_w3_w5.py` enforces `w_eff = 1.0` (`multimember_sequential_barrier_override`) instead of using a flat inter-member DAG.",
        "- **`heldout-stored`:** `find_dynamic_block()` only matches `BTYPE=2`, so the distillate emits `n_chunks=1` (`w_eff = 1.0`).",
        "- **`master par_m0`:** Honestly rejects multi-member streams (`heldout-multimember`, F4) and `<32 KiB` chunks (`src/par.rs:185`).",
        "- **`i9_calibration/`:** Protocol & frozen predictions are **PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED**. `Justfile` and `bench/workstation-queue.txt` are untouched.",
        "",
    ]
    return "\n".join(out)


def main() -> int:
    split_data = json.loads((ROOT / "corpus_split.json").read_text())
    cache_json = json.loads((PROJ / "cache.json").read_text())
    core_json = json.loads((PROJ / "core.json").read_text())
    critpath_json = json.loads((PROJ / "critpath.json").read_text())
    w3_base = json.loads(W3_BASELINE_JSON.read_text())
    w5_base = json.loads(W5_BASELINE_JSON.read_text())

    core_summary = parse_core_summary(core_json)
    print("=== Extracting exact CostOps across all 17 corpora ===")
    ops_by_corpus = extract_cost_ops_all(split_data)
    print(f"  extracted {len(ops_by_corpus)} corpora")

    print("=== Computing unified CFAR projections (stream + fresh variants, t in {1,2,4,6,7,8,10,20}) ===")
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
        arms = info["arms"]
        for t in threads_grid:
            # master fast_u8 at t=1, par_m0 at t>1
            if t == 1:
                m_arm = arms.get("master_fast_u8_stream", {})
                if m_arm.get("status") == "OK":
                    cells.append(project_unified_cell(cname, "master", "fast_u8", "stream", "streaming_reused", t, m_arm["cost_ops"], m_arm["n_chunks"], m_arm["win_coh_lines"], m_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))
            else:
                m_arm = arms.get("master_par_m0_stream", {})
                if m_arm.get("status") == "OK":
                    cells.append(project_unified_cell(cname, "master", "par_m0", "stream", "streaming_reused", t, m_arm["cost_ops"], m_arm["n_chunks"], m_arm["win_coh_lines"], m_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))
            # w3 m3a_lin_composed stream & fresh
            w3_arm = arms.get("w3_m3a_lin_composed_stream", {})
            if w3_arm.get("status") == "OK":
                cells.append(project_unified_cell(cname, "w3", "m3a_lin_composed", "stream", "streaming_reused", t, w3_arm["cost_ops"], w3_arm["n_chunks"], w3_arm["win_coh_lines"], w3_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))
                if t in (1, 4, 10, 20):
                    for av in fresh_variants:
                        cells.append(project_unified_cell(cname, "w3", "m3a_lin_composed", "fresh", av, t, w3_arm["cost_ops"], w3_arm["n_chunks"], w3_arm["win_coh_lines"], w3_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))
            # w5 stream (direct_1t / split_direct_2t / highthread) & fresh
            w5_key = "w5_direct_1t_stream" if t == 1 else ("w5_split_direct_2t_stream" if t == 2 else "w5_highthread_stream")
            w5_arm_name = "direct_1t" if t == 1 else ("split_direct_2t" if t == 2 else "highthread")
            w5_arm = arms.get(w5_key, {})
            if w5_arm.get("status") == "OK":
                cells.append(project_unified_cell(cname, "w5", w5_arm_name, "stream", "streaming_reused", t, w5_arm["cost_ops"], w5_arm["n_chunks"], w5_arm["win_coh_lines"], w5_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))
            if t in (1, 4, 10, 20):
                w5_f_arm = arms.get("w5_highthread_fresh", {})
                if w5_f_arm.get("status") == "OK":
                    for av in fresh_variants:
                        cells.append(project_unified_cell(cname, "w5", "highthread", "fresh", av, t, w5_f_arm["cost_ops"], w5_f_arm["n_chunks"], w5_f_arm["win_coh_lines"], w5_f_arm["tok_coh_lines"], cr, core_summary, cache_json, critpath_json, "skylake"))

    waterfall = build_waterfall(w3_base, w5_base, ops_by_corpus["wd-64"]["arms"], core_summary, cache_json, critpath_json)

    # Global monotonicity invariant check across all (corpus, impl, arm, t)
    stream_idx = {(c["corpus"], c["impl"], c["arm"], c["threads"]): c for c in cells if c["mode"] == "stream"}
    inversions = []
    for c in cells:
        if c["mode"] == "fresh":
            sc = stream_idx.get((c["corpus"], c["impl"], c["arm"], c["threads"]))
            if sc and c["gbs_compute_only"]["central"] > sc["gbs_compute_only"]["central"] + 1e-6:
                inversions.append((c["corpus"], c["impl"], c["arm"], c["threads"], c["gbs_compute_only"]["central"], sc["gbs_compute_only"]["central"]))

    recon = {
        "schema": "upigz-w3-w5-reconciliation-v1",
        "status": PROVISIONAL_LABEL,
        "hardware_params": I9_PARAMS,
        "alignment_resolution_band": RESOLUTION_BAND,
        "core_projector_summary": core_summary,
        "waterfall_wd64_t10": waterfall,
        "fresh_vs_stream_inversions": inversions,
        "total_cells": len(cells),
        "cells": cells,
    }
    (EV / "reconciliation.json").write_text(json.dumps(recon, indent=2) + "\n")
    (ROOT / "RECONCILIATION.md").write_text(render_markdown(waterfall, core_summary, cells, ops_by_corpus))
    write_frozen_predictions(cells, core_summary)

    print(f"RECONCILIATION DONE: {len(cells)} cells, fresh_vs_stream_inversions={len(inversions)}")
    print(f"  wd-64 t=10 w3 stream : {waterfall['unified_cfar_t10']['w3_m3a_stream_t10']['gbs_call']}")
    print(f"  wd-64 t=10 w5 stream : {waterfall['unified_cfar_t10']['w5_ht_stream_t10']['gbs_call']}")
    print(f"  wd-64 t=10 w5 fresh  : call={waterfall['unified_cfar_t10']['w5_ht_fresh_calloc_mid_t10']['gbs_call']} drop={waterfall['unified_cfar_t10']['w5_ht_fresh_calloc_mid_t10']['gbs_drop']}")
    assert len(inversions) == 0, f"Fresh > stream inversions detected: {inversions}"
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
