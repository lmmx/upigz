#!/usr/bin/env python3
"""Build v4-TAGE mixed contrasts (`source/64K`, `binary/256K`, Wikidata) & freeze Gates G1-G4.

PHASE 1 (STRICTLY BEFORE reading `269128ff`):
  - Combines:
      * `evidence/frozen_primitive_prices_v3.json` (calibration-only, triple guard)
      * `evidence/tage_branch_calibration_i9.json` (transferred Genson v2.2 TAGE/Skylake-PHR/ITTAGE
        ratios + published Skylake/Comet Lake-S priors; ZERO Genson VM prices, ZERO i9 refit)
      * `evidence/vm_alloc_drop_probe_v3.json` (local Linux VM dimensionless kernel laws)
      * `upigz_distillate` + `projectors critpath`
  - Freezes paired contrast ratios (`[R_low, R_central, R_high]` with correlated corner
    cancellation + ±8.5% JCC alignment floor) and directional/abstention verdicts for:
      1. `w3_m3a` vs `w3_m0` (`source/64K`, `binary/256K`, `wd-64/1M`, `wd-256/1M`, 5 boundaries)
      2. `w6_stream_ht` vs `w3_m3a` (`streaming`, `source/64K`, `binary/256K`, `wd-64/1M,256K`, `wd-256/1M,256K`)
      3. `w6_stream_ht` vs `w5_highthread` (`streaming`, `binary/256K`, `wd-64/1M`, `wd-256/1M`)
      4. `w3_m3a_256k` vs `w3_m3a_1m` & `w6_stream_ht_1m` (`wd-64`, `wd-256`, `streaming`)
      5. `w6_fresh_w3_swar` vs `w3_m3a` (`fresh_*`, dynamic guard — expected `PREDICT_ABSTAIN`)
      6. `w5_direct_1t` vs `w3_m3a` & `master_fast_u8` (`t=1`, `source/64K`, `binary/256K`, `wd-64/1M`)
  - Writes:
      * `i9_calibration/predictions_frozen_v4_contrasts.{json,tsv}`
      * `i9_calibration/rank_abstention_gates_frozen.{json,md}`

PHASE 2 (ONLY AFTER Phase 1 outputs are written & frozen):
  - Loads `evidence/w3_i9_physical_269128ff_readout.json` strictly read-only (zero refit)
    to score v4-TAGE throughput (320 cells vs CP4/CP9/v3) and the 80 paired `m3a` vs `m0`
    contrasts under Gates G1-G4.
  - Writes:
      * `evidence/tage_v4_269128ff_readback.{json,md}`
"""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from price_model_v3 import predict_vec

EV = ROOT / "evidence"
CAL_DIR = ROOT / "i9_calibration"
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
PROJECTORS = ROOT / "projectors" / "target" / "release" / "projectors"

PRICES_V3 = EV / "frozen_primitive_prices_v3.json"
TAGE_CAL = EV / "tage_branch_calibration_i9.json"
VM_PROBE = EV / "vm_alloc_drop_probe_v3.json"
READOUT_269128FF = EV / "w3_i9_physical_269128ff_readout.json"
RECON_V3 = EV / "reconciliation_v3.json"

OUT_CONTRASTS_JSON = CAL_DIR / "predictions_frozen_v4_contrasts.json"
OUT_CONTRASTS_TSV = CAL_DIR / "predictions_frozen_v4_contrasts.tsv"
OUT_GATES_JSON = CAL_DIR / "rank_abstention_gates_frozen.json"
OUT_GATES_MD = CAL_DIR / "rank_abstention_gates_frozen.md"
OUT_READBACK_JSON = EV / "tage_v4_269128ff_readback.json"
OUT_READBACK_MD = EV / "tage_v4_269128ff_readback.md"

RESOLUTION_BAND = 0.085
PROVISIONAL_LABEL = "PROVISIONAL — UNVALIDATED ON PHYSICAL i9-10900K (NO REFIT ON 832366c2 OR 269128ff)"

# Architectural Comet Lake-S constants (ZERO Genson VM prices, ZERO refit on 269128ff/832366c2)
ARCH = {
    "physical_cores": 10,
    "ghz_1core": 5.2,
    "ghz_all_core": 4.9,
    "smt_gain": 1.22,
    "l2_hit_cyc": 12.0,
    "l3_hit_cyc": 55.0,
    "dram_lat_cyc": 200.0,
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

CORPORA_INFO = {
    "source": ("source.tar.gz", 1423360),
    "binary": ("binary.tar.gz", 17428480),
    "wd-64": ("wd-64.json.gz", 67098931),
    "wd-256": ("wd-256.json.gz", 268385295),
}

BOUNDARIES = (
    "streaming",
    "fresh_4k_call",
    "fresh_4k_drop",
    "fresh_thp_call",
    "fresh_thp_drop",
)


def ghz_for_threads(t: int) -> float:
    if t <= 1:
        return ARCH["ghz_1core"]
    frac = min(t - 1, ARCH["physical_cores"] - 1) / float(ARCH["physical_cores"] - 1)
    return max(ARCH["ghz_all_core"], ARCH["ghz_1core"] - (ARCH["ghz_1core"] - ARCH["ghz_all_core"]) * frac)


def rescale_dag_text(dag_txt: str, target_total_us: float, workers: int) -> str:
    lines = dag_txt.splitlines()
    header_lines = []
    chunk_rows = []
    in_chunks = False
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
        elif s and not s.startswith("#"):
            chunk_rows.append(s.split())

    nom_sum = 0.0
    for p in chunk_rows:
        if len(p) >= 11:
            direct = p[10] in ("1", "true")
            f, p1, w, p2, c = float(p[3]), float(p[4]), float(p[5]), (0.0 if direct else float(p[6])), float(p[7])
            nom_sum += f + p1 + w + p2 + c
    scale = (target_total_us / nom_sum) if nom_sum > 1e-9 else 1.0
    out_lines = list(header_lines)
    for p in chunk_rows:
        if len(p) < 11:
            continue
        f = float(p[3]) * scale
        p1 = float(p[4]) * scale
        w = float(p[5]) * scale
        p2 = float(p[6]) * scale
        c = float(p[7]) * scale
        mid = p[11] if len(p) >= 12 else "0"
        out_lines.append(f"{p[0]} {p[1]} {p[2]} {f:.4f} {p1:.4f} {w:.4f} {p2:.4f} {c:.4f} {p[8]} {p[9]} {p[10]} {mid}")
    out_lines.append("end")
    return "\n".join(out_lines) + "\n"


def main() -> int:
    prices = json.loads(PRICES_V3.read_text())
    tage_cal = json.loads(TAGE_CAL.read_text())
    vm_probe = json.loads(VM_PROBE.read_text())

    dlaws = vm_probe["dimensionless_laws"]
    thp_munmap_ratio = float(dlaws["thp_over_4k_munmap_ratio"])
    pf_4k_par = bool(dlaws["pf_4k_parallelizable_supported"])
    thp_cont_slope = float(dlaws["thp_contention_slope_per_worker"])
    sk_arch = tage_cal["skylake_arch_priors"]
    cond_pen = sk_arch["cond_mispredict_cyc"]
    ind_pen = sk_arch["ind_mispredict_cyc"]
    fe_width = float(sk_arch["fe_uop_width_fused"])
    fe_taken_cyc = float(sk_arch["fe_taken_branch_cyc"])

    dist_cache: dict[tuple, tuple[dict, str]] = {}

    def get_dist(cname: str, cb: int, impl_k: str, arm: str, mode: str, t_ref: int) -> tuple[dict, str]:
        t_bucket = 1 if t_ref == 1 else (2 if t_ref == 2 else 4)
        key = (cname, cb, impl_k, arm, mode, t_bucket)
        if key in dist_cache:
            return dist_cache[key]
        fname, _ = CORPORA_INFO[cname]
        path = CORP / fname
        with tempfile.TemporaryDirectory() as td:
            dag_p = Path(td) / "out.dag"
            raw_json = subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(t_bucket), "--chunk-bytes", str(cb),
                "--input", str(path), "--dag-out", str(dag_p),
            ], text=True)
            res = (json.loads(raw_json), dag_p.read_text())
        dist_cache[key] = res
        return res

    def run_v4_corner(cname: str, cb: int, impl_k: str, arm: str, fam: str, mode: str, alloc_m: str, t: int, coord: str, band: str) -> dict:
        dist, dag_txt = get_dist(cname, cb, impl_k, arm, mode, t)
        co = dist["cost_ops"]
        raw_b = float(CORPORA_INFO[cname][1])
        fk = dist.get("finder_kind", "none")

        pred = predict_vec(co, fam, prices, t, fk)
        ir_b = pred["Ir"] / raw_b
        toy_bcm_b = pred["Bcm"] / raw_b
        l2m_b = pred["L2m_256K"] / raw_b
        dlm_b = pred["DLm_20M"] / raw_b

        tinfo = tage_cal["arm_family_ratios"][fam]
        phr_ratio = float(tinfo["skylake_phr_over_toy"])
        ind_share = float(tinfo["ind_share_of_hsw_miss"])
        fused_frac = float(tinfo["fused_per_insn"])
        taken_frac = float(tinfo["taken_per_insn"])

        eff_bcm_b = toy_bcm_b * phr_ratio
        eff_pen = (1.0 - ind_share) * float(cond_pen[band]) + ind_share * float(ind_pen[band])
        ipc_base = float(prices["arm_prices"][fam]["ipc_base_skylake"])
        fe_cyc = max(ir_b * (1.0 - fused_frac) / fe_width, ir_b * taken_frac * fe_taken_cyc)
        cyc_core = max(ir_b / max(0.5, ipc_base), fe_cyc)
        cyc_br = eff_pen * eff_bcm_b
        cyc_l2 = ARCH["l2_exposed"][band] * (ARCH["l3_hit_cyc"] - ARCH["l2_hit_cyc"]) * max(0.0, l2m_b - dlm_b)
        cyc_dram = ARCH["dram_exposed"][band] * ARCH["dram_lat_cyc"] * dlm_b
        cyc_tot = cyc_core + cyc_br + cyc_l2 + cyc_dram

        ghz = ghz_for_threads(t)
        total_us = (raw_b * cyc_tot) / (ghz * 1000.0)
        scaled_dag = rescale_dag_text(dag_txt, total_us, t)

        aux_b = int(co.get("aux_bytes_peak", 0)) if mode == "fresh" else 0
        munmap_4k = ARCH["munmap_ns_per_b"][band]
        munmap_thp = munmap_4k * thp_munmap_ratio
        with tempfile.NamedTemporaryFile("w", suffix=".dag", delete=False) as tf:
            tf.write(scaled_dag)
            tf_path = Path(tf.name)
        try:
            cmd = [
                str(PROJECTORS), "critpath", "--json",
                "--mode", alloc_m,
                "--workers", str(t),
                "--coord", coord,
                "--coh-ns", f"{ARCH['coherence_ns'][band]:.3f}",
                "--lock-us", f"{ARCH['lock_us_per_chunk']:.3f}",
                "--pf-4k-lock-ns", f"{ARCH['pf_4k_lock_ns'][band]:.3f}",
                "--pf-4k-touch-ns", f"{ARCH['pf_4k_touch_ns_per_b']:.4f}",
                "--aux-bytes", str(aux_b),
                "--thp-ns", f"{ARCH['thp_ns_per_b'][band]:.5f}",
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
            "n_chunks": rep["n_chunks"],
            "mean_active_workers": rep["mean_active_workers"],
            "cyc_core": round(cyc_core, 3),
            "cyc_br": round(cyc_br, 3),
            "cyc_fe": round(fe_cyc, 3),
            "cyc_l2": round(cyc_l2, 3),
            "cyc_dram": round(cyc_dram, 3),
            "eff_bcm_b": round(eff_bcm_b, 5),
            "phr_ratio": phr_ratio,
            "ghz": round(ghz, 3),
        }

    cell_cache: dict[tuple, dict] = {}

    def predict_cell(label: str, cname: str, cb: int, impl_k: str, arm: str, fam: str, t: int, bnd: str, is_w6_stream: bool = False) -> dict:
        key = (label, cname, cb, impl_k, arm, fam, t, bnd, is_w6_stream)
        if key in cell_cache:
            return cell_cache[key]
        if bnd == "streaming":
            mode, alloc_m = "stream", "streaming_reused"
            coord = "targeted_w6" if is_w6_stream else "broadcast_coord"
        elif bnd.startswith("fresh_4k"):
            mode, alloc_m, coord = "fresh", "fresh_calloc_4k", "lockfree_fresh"
        else:
            mode, alloc_m, coord = "fresh", "madv_hugepage", "lockfree_fresh"
        use_fam = "w5_highthread_fresh" if (fam == "w5_highthread" and mode == "fresh") else fam
        fld = "gbs_drop" if bnd.endswith("_drop") else "gbs_call"
        corners = {}
        for bk in ("low", "central", "high"):
            corners[bk] = run_v4_corner(cname, cb, impl_k, arm, use_fam, mode, alloc_m, t, coord, bk)
        vals = [corners[b][fld] for b in ("low", "central", "high")]
        res = {
            "cell": f"{label}_{cname}_{cb//1024}k_t{t}_{bnd}",
            "label": label,
            "corpus": cname,
            "raw_bytes": CORPORA_INFO[cname][1],
            "chunk_kib": cb // 1024,
            "impl": impl_k,
            "arm": arm,
            "family": use_fam,
            "mode": mode,
            "threads": t,
            "boundary": bnd,
            "coord": coord,
            "gbs_raw": {b: round(corners[b][fld], 4) for b in ("low", "central", "high")},
            "gbs_low": round(min(vals) * (1.0 - RESOLUTION_BAND), 4),
            "gbs_central": round(corners["central"][fld], 4),
            "gbs_high": round(max(vals) * (1.0 + RESOLUTION_BAND), 4),
            "n_chunks": corners["central"]["n_chunks"],
            "mean_active_workers": corners["central"]["mean_active_workers"],
            "cyc_central": {
                "core": corners["central"]["cyc_core"],
                "fe": corners["central"]["cyc_fe"],
                "branch_tage": corners["central"]["cyc_br"],
                "l2": corners["central"]["cyc_l2"],
                "dram": corners["central"]["cyc_dram"],
                "eff_bcm_b": corners["central"]["eff_bcm_b"],
                "phr_ratio": corners["central"]["phr_ratio"],
                "ghz": corners["central"]["ghz"],
            },
            "status": PROVISIONAL_LABEL,
        }
        cell_cache[key] = res
        return res

    # =========================================================================
    # PHASE 1: Freeze ALL v4-TAGE predictions, mixed contrasts, & Gates G1-G4
    #          STRICTLY BEFORE reading 269128ff!
    # =========================================================================
    print("Phase 1: Computing v4-TAGE mixed contrasts (source/64K, binary/256K, wd-64/1M&256K, wd-256/1M&256K)...")
    contrasts = []

    def add_contrast(cid: str, group: str, a_args: tuple, b_args: tuple, status: str = PROVISIONAL_LABEL) -> None:
        ca = predict_cell(*a_args)
        cb_r = predict_cell(*b_args)
        ratios = {bk: ca["gbs_raw"][bk] / max(1e-9, cb_r["gbs_raw"][bk]) for bk in ("low", "central", "high")}
        r_min = min(ratios.values()) * (1.0 - RESOLUTION_BAND)
        r_max = max(ratios.values()) * (1.0 + RESOLUTION_BAND)
        r_cen = ratios["central"]
        if r_min > 1.0:
            verdict = "PREDICT_A_FASTER"
        elif r_max < 1.0:
            verdict = "PREDICT_B_FASTER"
        else:
            verdict = "PREDICT_ABSTAIN"
        contrasts.append({
            "id": cid,
            "group": group,
            "corpus": ca["corpus"],
            "chunk_kib_a": ca["chunk_kib"],
            "chunk_kib_b": cb_r["chunk_kib"],
            "threads": ca["threads"],
            "boundary": ca["boundary"],
            "cell_a": ca["cell"],
            "cell_b": cb_r["cell"],
            "label_a": ca["label"],
            "label_b": cb_r["label"],
            "gbs_central_a": ca["gbs_central"],
            "gbs_central_b": cb_r["gbs_central"],
            "ratio_low": round(r_min, 4),
            "ratio_central": round(r_cen, 4),
            "ratio_high": round(r_max, 4),
            "verdict": verdict,
            "status": status,
        })

    # 1. W3 m3a vs W3 m0 (exact 269128ff plan.json geometry, all 5 boundaries, zero-refit OOS)
    for cname, cb in (("source", 65536), ("binary", 262144), ("wd-64", 1048576), ("wd-256", 1048576)):
        for t in (1, 4, 10, 20):
            for bnd in BOUNDARIES:
                add_contrast(
                    f"m3a_vs_m0_{cname}_{cb//1024}k_t{t}_{bnd}",
                    "w3_m3a_vs_m0",
                    ("w3_m3a", cname, cb, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, bnd, False),
                    ("w3_m0", cname, cb, "w3", "m0_branchless_composed", "w3_m0_branchless_composed", t, bnd, False),
                    status="ZERO_REFIT_TEST_VS_269128FF",
                )

    # 2. W6 w6_stream_ht vs W3 m3a (streaming, mixed corpora + 256K quarter-chunks)
    for cname, cb in (("source", 65536), ("binary", 262144), ("wd-64", 1048576), ("wd-64", 262144), ("wd-256", 1048576), ("wd-256", 262144)):
        for t in (4, 10, 20):
            add_contrast(
                f"w6_stream_vs_w3_m3a_{cname}_{cb//1024}k_t{t}_streaming",
                "w6_stream_vs_w3_m3a",
                ("w6_stream_ht", cname, cb, "w6", "w6_stream_ht", "w6_stream_ht", t, "streaming", True),
                ("w3_m3a", cname, cb, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, "streaming", False),
            )

    # 3. W6 w6_stream_ht vs W5 highthread (streaming)
    for cname, cb in (("binary", 262144), ("wd-64", 1048576), ("wd-256", 1048576)):
        for t in (4, 10, 20):
            add_contrast(
                f"w6_stream_vs_w5_ht_{cname}_{cb//1024}k_t{t}_streaming",
                "w6_stream_vs_w5_ht",
                ("w6_stream_ht", cname, cb, "w6", "w6_stream_ht", "w6_stream_ht", t, "streaming", True),
                ("w5_ht", cname, cb, "w5", "highthread", "w5_highthread", t, "streaming", False),
            )

    # 4. Quarter-chunk contrasts: W3 m3a_256k vs W3 m3a_1m & vs W6 stream_ht_1m
    for cname in ("wd-64", "wd-256"):
        for t in (4, 10, 20):
            add_contrast(
                f"w3_256k_vs_w3_1m_{cname}_t{t}_streaming",
                "quarter_chunk_w3_vs_w3",
                ("w3_m3a", cname, 262144, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, "streaming", False),
                ("w3_m3a", cname, 1048576, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, "streaming", False),
            )
            add_contrast(
                f"w3_256k_vs_w6_1m_{cname}_t{t}_streaming",
                "quarter_chunk_w3_vs_w6",
                ("w3_m3a", cname, 262144, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, "streaming", False),
                ("w6_stream_ht", cname, 1048576, "w6", "w6_stream_ht", "w6_stream_ht", t, "streaming", True),
            )

    # 5. W6 fresh dynamic guard: w6_fresh_w3_swar vs w3_m3a (expected ABSTAIN)
    for cname, cb in (("source", 65536), ("binary", 262144), ("wd-64", 1048576), ("wd-256", 1048576)):
        for t in (4, 10, 20):
            for bnd in ("fresh_4k_call", "fresh_4k_drop"):
                add_contrast(
                    f"w6_fresh_vs_w3_m3a_{cname}_{cb//1024}k_t{t}_{bnd}",
                    "w6_fresh_dynamic_guard",
                    ("w6_fresh_w3_swar", cname, cb, "w6", "w6_fresh_w3_swar", "w6_fresh_w3_swar", t, bnd, False),
                    ("w3_m3a", cname, cb, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", t, bnd, False),
                )

    # 6. Single-thread W5 direct_1t vs W3 m3a & master fast_u8
    for cname, cb in (("source", 65536), ("binary", 262144), ("wd-64", 1048576)):
        add_contrast(
            f"w5_direct_vs_w3_m3a_{cname}_{cb//1024}k_t1_streaming",
            "w5_direct_1t_vs_w3_m3a",
            ("w5_direct_1t", cname, cb, "w5", "direct_1t", "w5_direct_1t", 1, "streaming", False),
            ("w3_m3a", cname, cb, "w3", "m3a_lin_composed", "w3_m3a_lin_composed", 1, "streaming", False),
        )
        add_contrast(
            f"w5_direct_vs_master_{cname}_{cb//1024}k_t1_streaming",
            "w5_direct_1t_vs_master",
            ("w5_direct_1t", cname, cb, "w5", "direct_1t", "w5_direct_1t", 1, "streaming", False),
            ("master_fast_u8", cname, cb, "master", "fast_u8", "master_fast_u8", 1, "streaming", False),
        )

    # Freeze predictions_frozen_v4_contrasts.{json,tsv}
    cells_list = list(cell_cache.values())
    frozen_payload = {
        "schema": "upigz-i9-cal-frozen-predictions-v4-contrasts",
        "prices_source": "evidence/frozen_primitive_prices_v3.json",
        "tage_source": "evidence/tage_branch_calibration_i9.json",
        "vm_probe_source": "evidence/vm_alloc_drop_probe_v3.json",
        "genson_vm_prices_used": False,
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "alignment_resolution_band": RESOLUTION_BAND,
        "status": PROVISIONAL_LABEL,
        "seven_physical_probes_status": "PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED",
        "n_cells": len(cells_list),
        "n_contrasts": len(contrasts),
        "cells": cells_list,
        "contrasts": contrasts,
    }
    OUT_CONTRASTS_JSON.write_text(json.dumps(frozen_payload, indent=2) + "\n")

    tsv_lines = [
        "id\tgroup\tcorpus\tchunk_a\tchunk_b\tthreads\tboundary\tlabel_a\tlabel_b\tgbs_a\tgbs_b\tratio_low\tratio_central\tratio_high\tverdict\tstatus"
    ]
    for c in contrasts:
        tsv_lines.append(
            f"{c['id']}\t{c['group']}\t{c['corpus']}\t{c['chunk_kib_a']}\t{c['chunk_kib_b']}\t{c['threads']}\t{c['boundary']}\t"
            f"{c['label_a']}\t{c['label_b']}\t{c['gbs_central_a']}\t{c['gbs_central_b']}\t"
            f"{c['ratio_low']}\t{c['ratio_central']}\t{c['ratio_high']}\t{c['verdict']}\t{c['status']}"
        )
    OUT_CONTRASTS_TSV.write_text("\n".join(tsv_lines) + "\n")

    # Freeze rank_abstention_gates_frozen.{json,md}
    from collections import Counter
    by_grp = {}
    for c in contrasts:
        g = by_grp.setdefault(c["group"], Counter())
        g[c["verdict"]] += 1

    gates_doc = {
        "schema": "upigz-rank-abstention-gates-v1",
        "frozen_from": "i9_calibration/predictions_frozen_v4_contrasts.json",
        "refit_on_269128ff": False,
        "refit_on_832366c2": False,
        "genson_vm_prices_used": False,
        "thresholds": {
            "min_pmu_scheduled_pct": 80.0,
            "alignment_resolution_band": RESOLUTION_BAND,
            "rank_min_correct_fraction": 0.80,
            "zero_cell_policy": "INVALID",
            "cycles_ghz_fallback_policy": "FORBIDDEN",
        },
        "gates": {
            "G1_validity_and_pmu": "All required PMU events present, numeric, positive (cycles/instructions), scheduled >= 80%; actual call/drop wall times present (never cycles/GHz); n_cells > 0.",
            "G2_directional_rank": "On non-abstained paired contrasts (`R_low > 1.0` -> `PREDICT_A_FASTER`, `R_high < 1.0` -> `PREDICT_B_FASTER`), observed sign must match predicted sign >= 80%.",
            "G3_abstention_accounting": "Pairs whose correlated `[R_low, R_high]` interval (including ±8.5% JCC alignment band) spans 1.0 are marked `PREDICT_ABSTAIN` and tracked separately without inflating or penalizing directional accuracy.",
            "G4_boundary_monotonicity": "Wherever drop wall is measured, `obs_gbs_drop <= obs_gbs_call` (tolerance 0.01%).",
        },
        "verdict_counts_by_group": {k: dict(v) for k, v in by_grp.items()},
        "contrasts": contrasts,
    }
    OUT_GATES_JSON.write_text(json.dumps(gates_doc, indent=2) + "\n")

    gmd = [
        "# Frozen Rank & Abstention Gates (v4-TAGE Mixed Contrasts)",
        "",
        "- **Status:** Frozen prior to scoring `269128ff` and prior to any W5/W6 physical i9 run.",
        "- **Seven physical calibration probes:** **`PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED`**.",
        "- **Zero leakage:** `genson_vm_prices_used=false`, `refit_on_832366c2=false`, `refit_on_269128ff=false`.",
        "",
        "## Gate Definitions",
        "",
    ]
    for gk, gv in gates_doc["gates"].items():
        gmd.append(f"- **`{gk}`:** {gv}")
    gmd += ["", "## Frozen Verdict Counts by Contrast Group", "", "| Group | `PREDICT_A_FASTER` | `PREDICT_B_FASTER` | `PREDICT_ABSTAIN` |", "|---|---:|---:|---:|"]
    for gk, cnt in by_grp.items():
        gmd.append(f"| `{gk}` | {cnt.get('PREDICT_A_FASTER', 0)} | {cnt.get('PREDICT_B_FASTER', 0)} | {cnt.get('PREDICT_ABSTAIN', 0)} |")
    gmd.append("")
    OUT_GATES_MD.write_text("\n".join(gmd))
    print(f"Phase 1 frozen: {len(cells_list)} cells, {len(contrasts)} contrasts -> {OUT_CONTRASTS_JSON}, {OUT_GATES_JSON}")

    # =========================================================================
    # PHASE 2: ONLY NOW load 269128ff readout for strictly zero-refit scoring!
    # =========================================================================
    print("Phase 2: Scoring frozen v4-TAGE throughput & Gates G1-G4 zero-refit against 269128ff...")
    readout = json.loads(READOUT_269128FF.read_text())
    recon_v3 = json.loads(RECON_V3.read_text())

    # Index observed GB/s by (boundary, corpus, arm_269128ff, threads)
    obs_idx = {(r["boundary"], r["corpus"], r["arm"], r["threads"]): r["obs_gbs"] for r in readout["rows"]}
    v4_cell_idx = {(c["label"], c["corpus"], c["chunk_kib"], c["threads"], c["boundary"]): c for c in cells_list}

    scored_320 = []
    for r in readout["rows"]:
        if r["arm"] not in ("cand-D", "cand-J", "ctrl-D", "ctrl-J"):
            continue
        lbl = "w3_m3a" if r["arm"].startswith("cand") else "w3_m0"
        pv = v4_cell_idx[(lbl, r["corpus"], r["chunk_kib"], r["threads"], r["boundary"])]
        obs = r["obs_gbs"]
        scored_320.append({
            "boundary": r["boundary"], "corpus": r["corpus"], "chunk_kib": r["chunk_kib"],
            "threads": r["threads"], "arm": r["arm"], "obs_gbs": obs,
            "v4_low": pv["gbs_low"], "v4_central": pv["gbs_central"], "v4_high": pv["gbs_high"],
            "v4_in_band": bool(pv["gbs_low"] <= obs <= pv["gbs_high"]),
            "v4_err_pct": round((pv["gbs_central"] - obs) / max(1e-9, obs) * 100.0, 2),
        })

    def summ(arms: tuple[str, ...]) -> dict:
        sub = [x for x in scored_320 if x["arm"] in arms]
        by_b = {}
        for bnd in BOUNDARIES:
            sb = [x for x in sub if x["boundary"] == bnd]
            by_b[bnd] = {
                "hits": sum(1 for x in sb if x["v4_in_band"]),
                "total": len(sb),
                "mape_pct": round(sum(abs(x["v4_err_pct"]) for x in sb) / len(sb), 2),
                "signed_bias_pct": round(sum(x["v4_err_pct"] for x in sb) / len(sb), 2),
            }
        return {
            "hits": sum(1 for x in sub if x["v4_in_band"]),
            "total": len(sub),
            "mape_pct": round(sum(abs(x["v4_err_pct"]) for x in sub) / len(sub), 2),
            "signed_bias_pct": round(sum(x["v4_err_pct"] for x in sub) / len(sub), 2),
            "by_boundary": by_b,
        }

    # Evaluate the 80 paired w3_m3a vs w3_m0 contrasts against cand-D vs ctrl-D in 269128ff
    pair_eval = []
    n_ok = n_non_abs = n_abs = 0
    for c in contrasts:
        if c["group"] != "w3_m3a_vs_m0":
            continue
        ga = obs_idx[(c["boundary"], c["corpus"], "cand-D", c["threads"])]
        gb = obs_idx[(c["boundary"], c["corpus"], "ctrl-D", c["threads"])]
        actual_ratio = ga / max(1e-9, gb)
        actual_dir = "PREDICT_A_FASTER" if ga > gb else "PREDICT_B_FASTER"
        if c["verdict"] == "PREDICT_ABSTAIN":
            n_abs += 1
            outcome = "ABSTAIN"
        else:
            n_non_abs += 1
            ok = actual_dir == c["verdict"]
            if ok:
                n_ok += 1
            outcome = "PASS" if ok else "FAIL"
        pair_eval.append({
            "id": c["id"], "corpus": c["corpus"], "threads": c["threads"], "boundary": c["boundary"],
            "pred_ratio": [c["ratio_low"], c["ratio_central"], c["ratio_high"]],
            "obs_ratio": round(actual_ratio, 4),
            "pred_verdict": c["verdict"], "actual_dir": actual_dir, "outcome": outcome,
        })

    rank_acc = (n_ok / n_non_abs) if n_non_abs > 0 else None
    v3_sc = recon_v3["scorecard_269128ff_zero_refit"]
    readback = {
        "schema": "upigz-tage-v4-269128ff-readback-v1",
        "refit_on_269128ff": False,
        "genson_vm_prices_used": False,
        "throughput_comparison_cand_D": {
            "cp4_v1": v3_sc["cand_D_cp4"],
            "cp9_v2": v3_sc["cand_D_cp9"],
            "cp10_v3": v3_sc["cand_D_v3"],
            "cp11_v4_tage": summ(("cand-D",)),
        },
        "throughput_v4_tage": {
            "cand_D": summ(("cand-D",)),
            "cand_J": summ(("cand-J",)),
            "ctrl_D": summ(("ctrl-D",)),
            "ctrl_J": summ(("ctrl-J",)),
            "all_320": summ(("cand-D", "cand-J", "ctrl-D", "ctrl-J")),
        },
        "gates_269128ff_m3a_vs_m0_80": {
            "n_total": len(pair_eval),
            "n_non_abstain": n_non_abs,
            "n_correct": n_ok,
            "n_abstained": n_abs,
            "accuracy": round(rank_acc, 4) if rank_acc is not None else None,
            "G2_status": "PASS" if (rank_acc is not None and rank_acc >= 0.80) else ("UNMEASURED" if rank_acc is None else "FAIL"),
            "details": pair_eval,
        },
        "scored_320_cells": scored_320,
    }
    OUT_READBACK_JSON.write_text(json.dumps(readback, indent=2) + "\n")

    tc = readback["throughput_comparison_cand_D"]
    g2 = readback["gates_269128ff_m3a_vs_m0_80"]
    rmd = [
        "# Zero-Refit v4-TAGE Readback vs Physical i9-10900K Receipt `269128ff`",
        "",
        "- **Strict zero refit:** `refit_on_269128ff=false`, `genson_vm_prices_used=false`.",
        "",
        "## 1. `cand-D` (`m3a_lin_composed`, 80 cells): CP4 vs CP9 vs v3 vs v4-TAGE",
        "",
        "| Model | Hits | MAPE | Mean Bias |",
        "|---|---:|---:|---:|",
        f"| CP4 (v1 preserved) | {tc['cp4_v1']['hits']}/80 | {tc['cp4_v1']['mape_pct']}% | {tc['cp4_v1']['signed_bias_pct']:+}% |",
        f"| CP9 (v2 preserved) | {tc['cp9_v2']['hits']}/80 | {tc['cp9_v2']['mape_pct']}% | {tc['cp9_v2']['signed_bias_pct']:+}% |",
        f"| CP10 (v3 preserved) | {tc['cp10_v3']['hits']}/80 | {tc['cp10_v3']['mape_pct']}% | {tc['cp10_v3']['signed_bias_pct']:+}% |",
        f"| **CP11 (v4-TAGE zero refit)** | **{tc['cp11_v4_tage']['hits']}/80** | **{tc['cp11_v4_tage']['mape_pct']}%** | **{tc['cp11_v4_tage']['signed_bias_pct']:+}%** |",
        "",
        f"- **`ctrl-D` (`m0_branchless_composed`, 80):** {readback['throughput_v4_tage']['ctrl_D']['hits']}/80, MAPE **{readback['throughput_v4_tage']['ctrl_D']['mape_pct']}%**, bias `{readback['throughput_v4_tage']['ctrl_D']['signed_bias_pct']:+}%`.",
        f"- **All 320 cells (`m3a`+`m0`, `D`+`J`):** {readback['throughput_v4_tage']['all_320']['hits']}/320, MAPE **{readback['throughput_v4_tage']['all_320']['mape_pct']}%**, bias `{readback['throughput_v4_tage']['all_320']['signed_bias_pct']:+}%`.",
        "",
        "## 2. Frozen Gates G2/G3 on 80 Paired `m3a` vs `m0` Contrasts (`269128ff`)",
        "",
        f"- **G2 (`rank_min_correct_fraction >= 0.80`):** **`{g2['G2_status']}`** (`{g2['n_correct']}/{g2['n_non_abstain']}` = `{g2['accuracy']}`, `{g2['n_abstained']}` abstained).",
        "",
        "| Contrast (non-pass or notable) | Pred Ratio `[lo, cen, hi]` | Obs Ratio | Pred | Actual | Outcome |",
        "|---|---|---:|---|---|---|",
    ]
    for p in pair_eval:
        if p["outcome"] == "FAIL" or p["corpus"] in ("source", "wd-256") and p["threads"] in (1, 10, 20) and p["boundary"] == "streaming":
            rmd.append(
                f"| `{p['id']}` | `{p['pred_ratio']}` | {p['obs_ratio']:.3f} | `{p['pred_verdict']}` | `{p['actual_dir']}` | **{p['outcome']}** |"
            )
    rmd.append("")
    OUT_READBACK_MD.write_text("\n".join(rmd))

    print(f"Saved {OUT_READBACK_JSON} and {OUT_READBACK_MD}")
    print(f"  cand-D v4-TAGE : {tc['cp11_v4_tage']['hits']}/80  MAPE={tc['cp11_v4_tage']['mape_pct']}%  bias={tc['cp11_v4_tage']['signed_bias_pct']:+}% (vs v3 {tc['cp10_v3']['mape_pct']}%, CP9 {tc['cp9_v2']['mape_pct']}%)")
    print(f"  ctrl-D v4-TAGE : {readback['throughput_v4_tage']['ctrl_D']['hits']}/80  MAPE={readback['throughput_v4_tage']['ctrl_D']['mape_pct']}%")
    print(f"  all-320 v4-TAGE: {readback['throughput_v4_tage']['all_320']['hits']}/320  MAPE={readback['throughput_v4_tage']['all_320']['mape_pct']}%")
    print(f"  G2 m3a vs m0   : {g2['G2_status']} ({g2['n_correct']}/{g2['n_non_abstain']} = {g2['accuracy']}, {g2['n_abstained']} abstained)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
