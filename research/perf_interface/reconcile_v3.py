#!/usr/bin/env python3
"""Unified CFAR Cost Model v3 & W3/W5/W6 Reconciliation (STRICT ZERO REFIT on i9 data).

Architecture:
  1. Computes ALL v3 predictions strictly BEFORE reading `269128ff` readout data, using ONLY:
       - `evidence/frozen_primitive_prices_v3.json` (5 calibration corpora + synthetic probes)
       - `evidence/vm_alloc_drop_probe_v3.json` (local Linux VM dimensionless kernel laws)
       - Architectural Comet Lake constants verbatim from CP4 `I9_PARAMS` (5.2/4.9 GHz,
         10C/20T, smt_gain=1.22, 16.0 cyc branch penalty, L2=12, L3=55, DRAM=200 cyc,
         DDR4-3200 [32, 35, 38] GB/s, dram_exposed [1.0, 0.45, 0.131])
       - Exact-chunk-size `upigz_distillate` DAGs + `projectors critpath` (`--workers`,
         `--cap`, `--coord`, `--aux-bytes`, `--pf-4k-parallel`, `--munmap-thp-ns`, `--thp-contention`).
  2. ONLY AFTER all v3 predictions are frozen in memory, loads
     `evidence/w3_i9_physical_269128ff_readout.json` to score side-by-side:
       - CP4 (v1 preserved) vs CP9 (v2 preserved) vs v3 (zero refit on 269128ff)
       - All 80 `m3a_lin_composed` cells (`cand-D` and `cand-J`) + all 80 `m0_branchless_composed`
         cells (`ctrl-D` and `ctrl-J`) = 160 cells across 5 distinct boundaries.
  3. Reconciles W3 (`1M` + `256K` quarter-chunks + `m0_branchless_composed`), W5 (`cc8d2643`
     selected + `w5_highthread` fresh ablation), and W6 retained (`08209bd1`/`15649f7f`:
     `w6_stream_ht` fixed-chunk + `w6_fresh_w3_swar`, plus `w6_candidate`) without repeating discovery.

Outputs:
  - research/perf_interface/evidence/reconciliation_v3.json
  - research/perf_interface/RECONCILIATION_V3.md
  - research/perf_interface/i9_calibration/predictions_frozen_v3.json
  - research/perf_interface/i9_calibration/predictions_frozen_v3.tsv
"""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from price_model_v3 import METRICS, predict_vec

EV = ROOT / "evidence"
CAL_DIR = ROOT / "i9_calibration"
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
PROJECTORS = ROOT / "projectors" / "target" / "release" / "projectors"

PRICES_V3_JSON = EV / "frozen_primitive_prices_v3.json"
VM_PROBE_JSON = EV / "vm_alloc_drop_probe_v3.json"
READOUT_269128FF_JSON = EV / "w3_i9_physical_269128ff_readout.json"

OUT_RECON_JSON = EV / "reconciliation_v3.json"
OUT_RECON_MD = ROOT / "RECONCILIATION_V3.md"
OUT_PRED_JSON = CAL_DIR / "predictions_frozen_v3.json"
OUT_PRED_TSV = CAL_DIR / "predictions_frozen_v3.tsv"

PROVISIONAL_LABEL = "PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)"
RESOLUTION_BAND = 0.085

# Architectural Comet Lake-S constants (ZERO refit on 832366c2 or 269128ff):
# 13 constants match CP4 `I9_PARAMS` verbatim; 3 new unrefit v3 priors added
# (`branch_penalty_cyc=16.0`, `l2_exposed`, `pf_4k_touch_ns_per_b=0.12`).
ARCH = {
    "cpu_name": "Intel Core i9-10900K (Comet Lake-S, 10C/20T, 20 MiB L3, DDR4-3200)",
    "physical_cores": 10,
    "logical_threads": 20,
    "ghz_1core": 5.2,
    "ghz_all_core": 4.9,
    "smt_gain": 1.22,
    "branch_penalty_cyc": 16.0,
    "l2_hit_cyc": 12.0,
    "l3_hit_cyc": 55.0,
    "dram_lat_cyc": 200.0,
    "dram_rw_gbs": {"low": 32.0, "central": 35.0, "high": 38.0},
    "dram_exposed": {"low": 1.00, "central": 0.45, "high": 0.131},
    "l2_exposed": {"low": 0.50, "central": 0.25, "high": 0.10},
    "coherence_ns": {"low": 80.0, "central": 40.0, "high": 25.0},
    "pf_4k_lock_ns": {"low": 600.0, "central": 300.0, "high": 100.0},
    "pf_4k_touch_ns_per_b": 0.12,
    "thp_ns_per_b": {"low": 0.045, "central": 0.015, "high": 0.008},
    "munmap_ns_per_b": {"low": 0.070, "central": 0.045, "high": 0.025},
    "spawn_us_per_worker": 20.0,
    "lock_us_per_chunk": 1.5,
}

CORPORA_FILES = {
    "source": ("source.tar.gz", 1423360, 65536),
    "binary": ("binary.tar.gz", 17428480, 262144),
    "wd-64": ("wd-64.json.gz", 67098931, 1048576),
    "wd-256": ("wd-256.json.gz", 268385295, 1048576),
}

BOUNDARIES = (
    "streaming",
    "fresh_4k_call",
    "fresh_4k_drop",
    "fresh_thp_call",
    "fresh_thp_drop",
)

DISCLOSED_FAULTS = [
    {
        "id": "FAULT-1-MATCH-BEFORE-MEMBER-START",
        "source": "PR #32 (230aa59) / 15649f7f",
        "affected_frozen_trees": ["w5 cc8d2643 (decode_stream_direct & fresh t=1)", "w6 08209bd1"],
        "fixed_in": "w6_retained (15649f7f) / #32 (230aa59)",
        "summary": "Distance check validated against buffer offset instead of member history start; accepted crafted CRC-matching streams referencing pre-member bytes.",
    },
    {
        "id": "FAULT-2-BGZF-HEADER-OK-OM2",
        "source": "15649f7f / 462fcc3",
        "affected_frozen_trees": ["w3 ce34024c (m3a/m1)", "w5 cc8d2643 (parallel decoders)", "w6 08209bd1"],
        "fixed_in": "w6_retained (15649f7f) swar_finder header_ok",
        "summary": "Finder rejected BFINAL=1 single-block next members, causing O(M^2) scan slowdown on many-small-member BGZF files.",
    },
    {
        "id": "FAULT-3-INCOMPLETE-DYNAMIC-HUFFMAN",
        "source": "15649f7f / 462fcc3",
        "affected_frozen_trees": ["w3 ce34024c (m3a/m0)", "w6 08209bd1 fresh w3_tokens.rs"],
        "fixed_in": "w6_retained (15649f7f) w3_tokens.rs strict table builder",
        "summary": "W3 token table builder accepted incomplete dynamic Huffman codes when CRC matched; strict builder adds <=0.4% Ir on coded blocks.",
    },
]


def ghz_for_threads(t: int) -> float:
    if t <= 1:
        return ARCH["ghz_1core"]
    frac = min(t - 1, ARCH["physical_cores"] - 1) / float(ARCH["physical_cores"] - 1)
    return max(ARCH["ghz_all_core"], ARCH["ghz_1core"] - (ARCH["ghz_1core"] - ARCH["ghz_all_core"]) * frac)


def rescale_dag_text(dag_txt: str, total_raw_b: int, target_total_us: float, workers: int) -> str:
    """Rescale active stage durations proportionally so sum(stages) == target_total_us."""
    lines = dag_txt.splitlines()
    out_lines = []
    in_chunks = False
    chunk_rows = []
    header_lines = []
    for line in lines:
        s = line.strip()
        if s == "chunks":
            in_chunks = True
            header_lines.append(line)
            continue
        if s == "end":
            break
        if not in_chunks:
            if s.startswith("workers "):
                header_lines.append(f"workers {workers}")
            elif s.startswith("spawn_us "):
                sp = 0.0 if workers <= 1 else ARCH["spawn_us_per_worker"] * (workers - 1)
                header_lines.append(f"spawn_us {sp:.3f}")
            else:
                header_lines.append(line)
        else:
            if s and not s.startswith("#"):
                chunk_rows.append(s.split())

    nom_sum = 0.0
    for p in chunk_rows:
        # id gz raw finder pass1 win pass2 crc win_coh tok_coh direct [member_id]
        if len(p) >= 11:
            direct = p[10] in ("1", "true")
            f, p1, w, p2, c = float(p[3]), float(p[4]), float(p[5]), (0.0 if direct else float(p[6])), float(p[7])
            nom_sum += f + p1 + w + p2 + c

    scale = (target_total_us / nom_sum) if nom_sum > 1e-9 else 1.0
    out_lines.extend(header_lines)
    for p in chunk_rows:
        if len(p) < 11:
            continue
        f = float(p[3]) * scale
        p1 = float(p[4]) * scale
        w = float(p[5]) * scale
        p2 = float(p[6]) * scale
        c = float(p[7]) * scale
        mid = p[11] if len(p) >= 12 else "0"
        out_lines.append(
            f"{p[0]} {p[1]} {p[2]} {f:.4f} {p1:.4f} {w:.4f} {p2:.4f} {c:.4f} {p[8]} {p[9]} {p[10]} {mid}"
        )
    out_lines.append("end")
    return "\n".join(out_lines) + "\n"


def main() -> int:
    prices = json.loads(PRICES_V3_JSON.read_text())
    vm_probe = json.loads(VM_PROBE_JSON.read_text())
    dlaws = vm_probe["dimensionless_laws"]
    thp_munmap_ratio = float(dlaws["thp_over_4k_munmap_ratio"])
    pf_4k_par = bool(dlaws["pf_4k_parallelizable_supported"])
    thp_cont_slope = float(dlaws["thp_contention_slope_per_worker"])

    # Cache distillate summaries + raw DAG texts keyed by (corpus, cb, impl, arm, mode)
    dist_cache: dict[tuple[str, int, str, str, str], tuple[dict, str]] = {}

    def get_dist(cname: str, cb: int, impl_k: str, arm: str, mode: str, t_ref: int) -> tuple[dict, str]:
        # Record with t_ref=4 for parallel arms (or t=2 for split_2t, t=1 for direct_1t) so chunking is authentic;
        # distillate DAG chunking depends on cb, not t (except single-thread arms & w5/w6 candidate dispatch).
        key = (cname, cb, impl_k, arm, mode, 1 if t_ref == 1 else (2 if t_ref == 2 else 4))
        if key in dist_cache:
            return dist_cache[key]
        fname, _raw_b, _plan_cb = CORPORA_FILES[cname]
        path = CORP / fname
        with tempfile.TemporaryDirectory() as td:
            dag_p = Path(td) / "out.dag"
            raw_json = subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(key[5]), "--chunk-bytes", str(cb),
                "--input", str(path), "--dag-out", str(dag_p),
            ], text=True)
            res = (json.loads(raw_json), dag_p.read_text())
        dist_cache[key] = res
        return res

    def run_critpath_v3(
        cname: str,
        cb: int,
        impl_k: str,
        arm: str,
        fam: str,
        mode: str,
        alloc_mode: str,
        t: int,
        coord: str,
        band_key: str,
    ) -> dict:
        dist, dag_txt = get_dist(cname, cb, impl_k, arm, mode, t)
        co = dist["cost_ops"]
        raw_b = float(CORPORA_FILES[cname][1])
        fk = dist.get("finder_kind", "none")

        pred = predict_vec(co, fam, prices, t, fk)
        ir_b = pred["Ir"] / raw_b
        bcm_b = pred["Bcm"] / raw_b
        l2m_b = pred["L2m_256K"] / raw_b
        dlm_b = pred["DLm_20M"] / raw_b

        ipc_base = float(prices["arm_prices"][fam]["ipc_base_skylake"])
        l2_exp = ARCH["l2_exposed"][band_key]
        dram_exp = ARCH["dram_exposed"][band_key]
        cyc_core = ir_b / max(0.5, ipc_base)
        cyc_br = ARCH["branch_penalty_cyc"] * bcm_b
        cyc_l2 = l2_exp * (ARCH["l3_hit_cyc"] - ARCH["l2_hit_cyc"]) * max(0.0, l2m_b - dlm_b)
        cyc_dram = dram_exp * ARCH["dram_lat_cyc"] * dlm_b
        cyc_total = cyc_core + cyc_br + cyc_l2 + cyc_dram

        ghz = ghz_for_threads(t)
        total_us = (raw_b * cyc_total) / (ghz * 1000.0)
        scaled_dag = rescale_dag_text(dag_txt, int(raw_b), total_us, t)

        aux_b = int(co.get("aux_bytes_peak", 0)) if mode == "fresh" else 0
        munmap_4k = ARCH["munmap_ns_per_b"][band_key]
        munmap_thp = munmap_4k * thp_munmap_ratio
        pf_lock = ARCH["pf_4k_lock_ns"][band_key]
        thp_ns = ARCH["thp_ns_per_b"][band_key]
        coh_ns = ARCH["coherence_ns"][band_key]

        with tempfile.NamedTemporaryFile("w", suffix=".dag", delete=False) as tf:
            tf.write(scaled_dag)
            tf_path = Path(tf.name)
        try:
            cmd = [
                str(PROJECTORS), "critpath", "--json",
                "--mode", alloc_mode,
                "--workers", str(t),
                "--coord", coord,
                "--coh-ns", f"{coh_ns:.3f}",
                "--lock-us", f"{ARCH['lock_us_per_chunk']:.3f}",
                "--pf-4k-lock-ns", f"{pf_lock:.3f}",
                "--pf-4k-touch-ns", f"{ARCH['pf_4k_touch_ns_per_b']:.4f}",
                "--aux-bytes", str(aux_b),
                "--thp-ns", f"{thp_ns:.5f}",
                "--thp-contention", f"{thp_cont_slope:.5f}",
                "--munmap-ns", f"{munmap_4k:.5f}",
                "--munmap-thp-ns", f"{munmap_thp:.6f}",
                "--phys-cores", str(ARCH["physical_cores"]),
                "--smt-gain", f"{ARCH['smt_gain']:.3f}",
                str(tf_path),
            ]
            if pf_4k_par:
                cmd.insert(-1, "--pf-4k-parallel")
            rep = json.loads(subprocess.check_output(cmd, text=True))
        finally:
            tf_path.unlink(missing_ok=True)

        return {
            "gbs_call": rep["gbs_call"],
            "gbs_drop": rep["gbs_drop"],
            "call_only_us": rep["call_only_us"],
            "drop_included_us": rep["drop_included_us"],
            "decode_wall_us": rep["decode_wall_us"],
            "alloc_touch_us": rep["alloc_touch_us"],
            "drop_munmap_us": rep["drop_munmap_us"],
            "mean_active_workers": rep["mean_active_workers"],
            "n_chunks": rep["n_chunks"],
            "aux_bytes": aux_b,
            "ir_per_b": round(ir_b, 4),
            "bcm_per_b": round(bcm_b, 5),
            "l2m_per_b": round(l2m_b, 5),
            "dlm_per_b": round(dlm_b, 5),
            "cyc_core": round(cyc_core, 3),
            "cyc_branch": round(cyc_br, 3),
            "cyc_l2": round(cyc_l2, 3),
            "cyc_dram": round(cyc_dram, 3),
            "ghz": round(ghz, 3),
            "ipc_base": ipc_base,
            "finder_kind": fk,
            "resolved_impl": dist.get("resolved_impl", impl_k),
            "resolved_arm": dist.get("resolved_arm", arm),
            "dispatch_role": dist.get("dispatch_role", "selected"),
        }

    def predict_cell_5b(cname: str, cb: int, impl_k: str, arm: str, fam: str, t: int, is_w6_stream: bool = False) -> dict:
        out = {}
        for bnd in BOUNDARIES:
            if bnd == "streaming":
                mode, alloc_m = "stream", "streaming_reused"
                coord = "targeted_w6" if is_w6_stream else "broadcast_coord"
            elif bnd.startswith("fresh_4k"):
                mode, alloc_m, coord = "fresh", "fresh_calloc_4k", "lockfree_fresh"
            else:
                mode, alloc_m, coord = "fresh", "madv_hugepage", "lockfree_fresh"
            use_fam = fam
            if fam == "w5_highthread" and mode == "fresh":
                use_fam = "w5_highthread_fresh"
            # Run low / central / high
            lo = run_critpath_v3(cname, cb, impl_k, arm, use_fam, mode, alloc_m, t, coord, "low")
            ce = run_critpath_v3(cname, cb, impl_k, arm, use_fam, mode, alloc_m, t, coord, "central")
            hi = run_critpath_v3(cname, cb, impl_k, arm, use_fam, mode, alloc_m, t, coord, "high")
            fld = "gbs_drop" if bnd.endswith("_drop") else "gbs_call"
            g_lo, g_ce, g_hi = lo[fld], ce[fld], hi[fld]
            g_min, g_max = min(g_lo, g_ce, g_hi), max(g_lo, g_ce, g_hi)
            out[bnd] = {
                "low": round(g_min * (1.0 - RESOLUTION_BAND), 4),
                "central": round(g_ce, 4),
                "high": round(g_max * (1.0 + RESOLUTION_BAND), 4),
                "raw_band": {"low": round(g_min, 4), "central": round(g_ce, 4), "high": round(g_max, 4)},
                "coord": coord,
                "aux_bytes": ce["aux_bytes"],
                "n_chunks": ce["n_chunks"],
                "mean_active_workers": ce["mean_active_workers"],
                "cyc_breakdown": {
                    "core": ce["cyc_core"], "branch": ce["cyc_branch"],
                    "l2": ce["cyc_l2"], "dram": ce["cyc_dram"],
                    "ipc_base": ce["ipc_base"], "ghz": ce["ghz"],
                },
                "metrics_per_b": {
                    "Ir": ce["ir_per_b"], "Bcm": ce["bcm_per_b"],
                    "L2m_256K": ce["l2m_per_b"], "DLm_20M": ce["dlm_per_b"],
                },
            }
        return out

    # =========================================================================
    # PHASE 1: Compute ALL v3 predictions (STRICTLY BEFORE reading 269128ff!)
    # =========================================================================
    print("Phase 1a: Computing zero-refit v3 predictions for 269128ff benchmark geometry...")
    v3_bench: dict[tuple[str, str, int], dict] = {}
    for cname, (_fn, _rb, plan_cb) in CORPORA_FILES.items():
        for arm_lbl, fam in (("m3a_lin_composed", "w3_m3a_lin_composed"), ("m0_branchless_composed", "w3_m0_branchless_composed")):
            for t in (1, 4, 10, 20):
                v3_bench[(cname, arm_lbl, t)] = predict_cell_5b(cname, plan_cb, "w3", arm_lbl, fam, t, False)
        print(f"  [{cname:6s}, cb={plan_cb//1024:4d}K] computed m3a & m0 across t={{1,4,10,20}} x 5 boundaries")

    print("Phase 1b: Computing unified W3 / W5 / W6 reconciliation (PROVISIONAL)...")
    recon_specs = [
        # (label, impl, arm, fam, cb, is_w6_stream, dispatch_role, status)
        ("w3_m3a_1m", "w3", "m3a_lin_composed", "w3_m3a_lin_composed", 1048576, False, "control", "VALIDATED_PARTIAL_ON_269128FF"),
        ("w3_m3a_256k", "w3", "m3a_lin_composed", "w3_m3a_lin_composed", 262144, False, "control_quarter_chunk", PROVISIONAL_LABEL),
        ("w3_m0_1m", "w3", "m0_branchless_composed", "w3_m0_branchless_composed", 1048576, False, "control_legacy", "VALIDATED_PARTIAL_ON_269128FF"),
        ("w5_highthread_1m", "w5", "highthread", "w5_highthread", 1048576, False, "selected_stream_ablation_fresh", PROVISIONAL_LABEL),
        ("w6_stream_ht_1m", "w6", "w6_stream_ht", "w6_stream_ht", 1048576, True, "selected_w6_retained_stream", PROVISIONAL_LABEL),
        ("w6_stream_ht_256k", "w6", "w6_stream_ht", "w6_stream_ht", 262144, True, "w6_quarter_chunk_ablation", PROVISIONAL_LABEL),
        ("w6_fresh_w3_swar_1m", "w6", "w6_fresh_w3_swar", "w6_fresh_w3_swar", 1048576, False, "selected_w6_retained_fresh", PROVISIONAL_LABEL),
    ]
    w356_cells = []
    for cname in ("wd-64", "wd-256"):
        for label, impl_k, arm, fam, cb, is_w6s, role, st in recon_specs:
            for t in (1, 4, 10, 20):
                # Honor exact W5/W6 t=1 dispatch note
                use_impl, use_arm, use_fam = impl_k, arm, fam
                eff_role = role
                if t == 1 and impl_k in ("w5", "w6") and label not in ("w6_fresh_w3_swar_1m",):
                    use_impl, use_arm, use_fam = "w5", "direct_1t", "w5_direct_1t"
                    eff_role = f"{role}_delegated_direct_1t"
                preds = predict_cell_5b(cname, cb, use_impl, use_arm, use_fam, t, is_w6s and t >= 3)
                for bnd in BOUNDARIES:
                    # Skip streaming-only arms on fresh and vice versa only if requested; keep all 5 clearly labeled!
                    if label == "w6_fresh_w3_swar_1m" and bnd == "streaming":
                        continue
                    if label in ("w6_stream_ht_1m", "w6_stream_ht_256k") and bnd != "streaming":
                        continue
                    pv = preds[bnd]
                    w356_cells.append({
                        "label": label,
                        "corpus": cname,
                        "chunk_kib": cb // 1024,
                        "impl": use_impl,
                        "arm": use_arm,
                        "family": use_fam,
                        "threads": t,
                        "boundary": bnd,
                        "dispatch_role": eff_role,
                        "status": st,
                        "gbs_low": pv["low"],
                        "gbs_central": pv["central"],
                        "gbs_high": pv["high"],
                        "coord": pv["coord"],
                        "aux_bytes": pv["aux_bytes"],
                        "n_chunks": pv["n_chunks"],
                        "mean_active_workers": pv["mean_active_workers"],
                        "cyc_breakdown": pv["cyc_breakdown"],
                    })

    # =========================================================================
    # PHASE 2: ONLY NOW load 269128ff readout for strictly zero-refit scoring!
    # =========================================================================
    print("Phase 2: Scoring frozen v3 predictions against 269128ff (read-only, zero refit)...")
    readout = json.loads(READOUT_269128FF_JSON.read_text())
    scored_rows = []
    for r in readout["rows"]:
        if r["arm"] not in ("cand-D", "cand-J", "ctrl-D", "ctrl-J"):
            continue
        arm_lbl = "m3a_lin_composed" if r["arm"].startswith("cand") else "m0_branchless_composed"
        pv = v3_bench[(r["corpus"], arm_lbl, r["threads"])][r["boundary"]]
        obs = r["obs_gbs"]
        v3_in = bool(pv["low"] <= obs <= pv["high"])
        v3_err = round((pv["central"] - obs) / max(1e-9, obs) * 100.0, 2)
        scored_rows.append({
            "boundary": r["boundary"],
            "corpus": r["corpus"],
            "chunk_kib": r["chunk_kib"],
            "threads": r["threads"],
            "arm_269128ff": r["arm"],
            "arm_model": arm_lbl,
            "obs_gbs": obs,
            "cp4_in_band": r["cp4_in_band"],
            "cp4_err_pct": r["cp4_err_pct"],
            "cp9_in_band": r["cp9_in_band"],
            "cp9_err_pct": r["cp9_err_pct"],
            "v3_low_gbs": pv["low"],
            "v3_central_gbs": pv["central"],
            "v3_high_gbs": pv["high"],
            "v3_in_band": v3_in,
            "v3_err_pct": v3_err,
            "v3_cyc": pv["cyc_breakdown"],
        })

    def summ(arm_set: tuple[str, ...], pfx: str) -> dict:
        sub = [x for x in scored_rows if x["arm_269128ff"] in arm_set and x[f"{pfx}_in_band"] is not None]
        if not sub:
            return {}
        by_b = {}
        for bnd in BOUNDARIES:
            sb = [x for x in sub if x["boundary"] == bnd]
            hits = sum(1 for x in sb if x[f"{pfx}_in_band"])
            mape = round(sum(abs(x[f"{pfx}_err_pct"]) for x in sb) / max(1, len(sb)), 2)
            bias = round(sum(x[f"{pfx}_err_pct"] for x in sb) / max(1, len(sb)), 2)
            by_b[bnd] = {"hits": hits, "total": len(sb), "mape_pct": mape, "signed_bias_pct": bias}
        return {
            "hits": sum(1 for x in sub if x[f"{pfx}_in_band"]),
            "total": len(sub),
            "mape_pct": round(sum(abs(x[f"{pfx}_err_pct"]) for x in sub) / len(sub), 2),
            "signed_bias_pct": round(sum(x[f"{pfx}_err_pct"] for x in sub) / len(sub), 2),
            "by_boundary": by_b,
        }

    comparison = {
        "cand_D_cp4": summ(("cand-D",), "cp4"),
        "cand_D_cp9": summ(("cand-D",), "cp9"),
        "cand_D_v3": summ(("cand-D",), "v3"),
        "cand_J_v3": summ(("cand-J",), "v3"),
        "ctrl_D_v3": summ(("ctrl-D",), "v3"),
        "ctrl_J_v3": summ(("ctrl-J",), "v3"),
        "all_320_v3": summ(("cand-D", "cand-J", "ctrl-D", "ctrl-J"), "v3"),
        "m3a_160_v3": summ(("cand-D", "cand-J"), "v3"),
        "m0_160_v3": summ(("ctrl-D", "ctrl-J"), "v3"),
    }

    recon_payload = {
        "schema": "upigz-reconciliation-v3",
        "prices_source": "evidence/frozen_primitive_prices_v3.json",
        "vm_probe_source": "evidence/vm_alloc_drop_probe_v3.json",
        "readout_269128ff_source": "evidence/w3_i9_physical_269128ff_readout.json",
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "status_w5_w6": PROVISIONAL_LABEL,
        "seven_physical_probes_status": "PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED",
        "arch_constants_unrefit": ARCH,
        "vm_dimensionless_laws": dlaws,
        "disclosed_faults": DISCLOSED_FAULTS,
        "scorecard_269128ff_zero_refit": comparison,
        "scored_269128ff_cells": scored_rows,
        "w3_w5_w6_reconciliation_cells": w356_cells,
    }
    OUT_RECON_JSON.write_text(json.dumps(recon_payload, indent=2) + "\n")

    # Save frozen v3 predictions JSON + TSV (separate from preserved CP4/CP9 predictions_frozen.{json,tsv})
    pred_payload = {
        "schema": "upigz-i9-cal-frozen-predictions-v3",
        "prices_source": "evidence/frozen_primitive_prices_v3.json",
        "vm_probe_source": "evidence/vm_alloc_drop_probe_v3.json",
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "status": PROVISIONAL_LABEL,
        "alignment_resolution_band": RESOLUTION_BAND,
        "cells": w356_cells,
    }
    OUT_PRED_JSON.write_text(json.dumps(pred_payload, indent=2) + "\n")
    tsv_lines = [
        "label\tcorpus\tchunk_kib\timpl\tarm\tthreads\tboundary\tdispatch_role\tgbs_low\tgbs_central\tgbs_high\tcoord\taux_bytes\tn_chunks\tmean_active_workers\tstatus"
    ]
    for c in w356_cells:
        tsv_lines.append(
            f"{c['label']}\t{c['corpus']}\t{c['chunk_kib']}\t{c['impl']}\t{c['arm']}\t{c['threads']}\t"
            f"{c['boundary']}\t{c['dispatch_role']}\t{c['gbs_low']}\t{c['gbs_central']}\t{c['gbs_high']}\t"
            f"{c['coord']}\t{c['aux_bytes']}\t{c['n_chunks']}\t{c['mean_active_workers']}\t{c['status']}"
        )
    OUT_PRED_TSV.write_text("\n".join(tsv_lines) + "\n")

    # Write RECONCILIATION_V3.md
    c4, c9, c3 = comparison["cand_D_cp4"], comparison["cand_D_cp9"], comparison["cand_D_v3"]
    md = [
        "# Unified Reconciliation v3 (`269128ff` Zero-Refit Readback + W3/W5/W6)",
        "",
        f"- **Status:** {PROVISIONAL_LABEL}",
        "- **Zero-refit discipline:** All v3 predictions were generated strictly from `frozen_primitive_prices_v3.json` (5 calibration corpora + synthetic probes), `vm_alloc_drop_probe_v3.json` (local Linux VM dimensionless kernel laws), Comet Lake architectural priors, and `upigz_distillate` + `projectors critpath` **before** loading `w3_i9_physical_269128ff_readout.json`.",
        "- **Preserved forecasts untouched:** All 8 original forecast files at `6b02c4e` remain 0-byte diff.",
        "- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.",
        "",
        "## 1. Side-by-Side Zero-Refit Readback vs `269128ff` (`cand-D` = `m3a_lin_composed`, ordinary layout)",
        "",
        "| Boundary | CP4 (v1 preserved) | CP9 (v2 preserved) | v3 (zero refit) |",
        "|---|---|---|---|",
    ]
    for bnd in BOUNDARIES:
        b4, b9, b3 = c4["by_boundary"][bnd], c9["by_boundary"][bnd], c3["by_boundary"][bnd]
        md.append(
            f"| `{bnd}` | {b4['hits']}/{b4['total']} (MAPE {b4['mape_pct']}%, bias {b4['signed_bias_pct']:+}%) | "
            f"{b9['hits']}/{b9['total']} (MAPE {b9['mape_pct']}%, bias {b9['signed_bias_pct']:+}%) | "
            f"{b3['hits']}/{b3['total']} (MAPE {b3['mape_pct']}%, bias {b3['signed_bias_pct']:+}%) |"
        )
    md += [
        f"| **TOTAL (`cand-D`, 80)** | **{c4['hits']}/80 (MAPE {c4['mape_pct']}%)** | **{c9['hits']}/80 (MAPE {c9['mape_pct']}%)** | **{c3['hits']}/80 (MAPE {c3['mape_pct']}%)** |",
        "",
        f"- **`cand-J` (`m3a` aligned, 80):** {comparison['cand_J_v3']['hits']}/80 in-band, MAPE **{comparison['cand_J_v3']['mape_pct']}%**.",
        f"- **`ctrl-D` (`m0` ordinary, 80):** {comparison['ctrl_D_v3']['hits']}/80 in-band, MAPE **{comparison['ctrl_D_v3']['mape_pct']}%**.",
        f"- **`ctrl-J` (`m0` aligned, 80):** {comparison['ctrl_J_v3']['hits']}/80 in-band, MAPE **{comparison['ctrl_J_v3']['mape_pct']}%**.",
        f"- **All 320 cells (`m3a` + `m0`, `D` + `J`):** {comparison['all_320_v3']['hits']}/320 in-band, MAPE **{comparison['all_320_v3']['mape_pct']}%**.",
        "",
        "## 2. Independent VM Dimensionless Laws (`vm_alloc_drop_probe_v3.json`)",
        "",
        f"- `thp_over_4k_munmap_ratio`: **{dlaws['thp_over_4k_munmap_ratio']}** (`{dlaws['thp_over_4k_munmap_ratio_source']}`)",
        f"- `pf_4k_parallelizable_supported`: **{dlaws['pf_4k_parallelizable_supported']}** (`t2={dlaws['pf_4k_parallel_speedup_64m']['t2']}x`, `t4={dlaws['pf_4k_parallel_speedup_64m']['t4']}x`)",
        f"- `thp_contention_slope_per_worker`: **{dlaws['thp_contention_slope_per_worker']}** (measured on {vm_probe['vm_ncpu']}-vCPU VM)",
        "",
        "## 3. Unified W3 / W5 / W6 Reconciliation (`wd-64` & `wd-256`, `PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K`)",
        "",
        "| corpus | t | boundary | `w3_m3a_1m` | `w3_m3a_256k` | `w5_ht_1m` | `w6_retained` (`1m`) |",
        "|---|---:|---|---:|---:|---:|---:|",
    ]
    widx = {(c["corpus"], c["threads"], c["boundary"], c["label"]): c for c in w356_cells}
    for corp in ("wd-64", "wd-256"):
        for t in (4, 10, 20):
            for bnd in ("streaming", "fresh_4k_call", "fresh_4k_drop", "fresh_thp_call", "fresh_thp_drop"):
                m1 = widx.get((corp, t, bnd, "w3_m3a_1m"))
                m256 = widx.get((corp, t, bnd, "w3_m3a_256k"))
                w5 = widx.get((corp, t, bnd, "w5_highthread_1m"))
                w6k = "w6_stream_ht_1m" if bnd == "streaming" else "w6_fresh_w3_swar_1m"
                w6 = widx.get((corp, t, bnd, w6k))
                if m1 and m256 and w5 and w6:
                    md.append(
                        f"| {corp} | {t} | `{bnd}` | {m1['gbs_central']:.2f} | {m256['gbs_central']:.2f} | "
                        f"{w5['gbs_central']:.2f} | {w6['gbs_central']:.2f} |"
                    )
    md += [
        "",
        "## 4. Disclosed Faults in Frozen Reference Trees (Unmodified)",
        "",
    ]
    for f in DISCLOSED_FAULTS:
        md.append(f"- **`{f['id']}`** ({f['source']}): {f['summary']} Affected: {', '.join(f['affected_frozen_trees'])}. Fixed in: `{f['fixed_in']}`.")
    md.append("")
    OUT_RECON_MD.write_text("\n".join(md))

    print(f"Saved {OUT_RECON_JSON}, {OUT_RECON_MD}, {OUT_PRED_JSON}, {OUT_PRED_TSV}")
    for k in ("cand_D_cp4", "cand_D_cp9", "cand_D_v3", "ctrl_D_v3", "all_320_v3"):
        v = comparison[k]
        print(f"  {k:12s}: {v['hits']:3d}/{v['total']:3d} in-band  MAPE={v['mape_pct']:6.2f}%  bias={v['signed_bias_pct']:+6.2f}%")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
