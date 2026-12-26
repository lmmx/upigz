#!/usr/bin/env python3
"""Wave 5 Independent Price Model, OOS Validator & i9-10900K Projection Engine.

Extends W4 Peer 1's calibrated price model (`research/w4_price_model/price_model.py`)
to independently price the joined Wave 5 candidate (`upigz_w5_candidate` @ d663ffb)
vs W3 (`upigz_integration_candidate` @ ca4c8a7).

Strict calibration / held-out discipline:
  - `--fit` reads ONLY CP1 calibration micro-probes and calibration slices
    (`cg_wd-16`, `cg_source-8`, `cg_binary-8`), asserting `split == "calibration"`.
  - Freezes `data/cp1_frozen_params.json` with `heldout_touched: false`.
  - `--eval` NEVER refits any parameter; reports signed errors and diagnoses outliers.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
FROZEN_PATH = DATA / "cp1_frozen_params.json"
CENSUS_PATH = DATA / "w4_census_ref.json"

CAL_SLICES = ["cg_wd-16", "cg_source-8", "cg_binary-8"]

# Comet Lake i9-10900K hardware & memory-subsystem constants
I9_CONST = {
    "cpu_model": "Intel Core i9-10900K (Comet Lake-S)",
    "physical_cores": 10,
    "logical_threads": 20,
    "freq_ghz": 4.9,
    "l1i_bytes": 32768,
    "l1d_bytes": 32768,
    "l2_bytes": 262144,
    "l3_bytes": 20971520,
    "cg_ll_geometry": "20971520,20,64 (exact 20 MiB capacity, 16384 power-of-2 sets)",
    "dram_rw_gbs": 35.0,          # DDR4-3200 dual-channel sustained mixed R+W
    "dram_bytes_per_cyc_35gbs": 35.0 / 4.9,  # 7.143 B/cyc
    "l2_to_l3_to_l2_ns": 40.0,    # ring-bus coherence handoff per 64B line
    "l2_to_l3_to_l2_cyc": 196.0,  # 40 ns * 4.9 cyc/ns
    "huff_lit_chain_cyc": 5.5,
    "huff_match_chain_cyc": 13.5,
    "subtable_extra_chain_cyc": 5.0,
    "ooo_ipc_direct": 2.95,
    "ooo_ipc_m3a": 3.45,
    "ooo_ipc_split": 3.20,
    "ooo_ipc_spsc": 3.30,
    "bcm_penalty_cyc": 17.0,
    "d1mr_l2_hit_cyc": 10.0,
    "dlmr_dram_cyc": 180.0,
    "dlmw_dram_cyc": 90.0,
    "thread_spawn_cyc": 75_000.0,
    "win_handoff_cyc": 28_000.0,
    "finder_cyc_per_byte": 45.0,
    "smt_speedup_2t_per_core": 1.22,  # conservative HT gain on shared core pipelines (t=20 on 10C)
    "munmap_ns_per_byte": 0.035,      # drop_included munmap overhead (~28.57 GB/s ceiling)
    "pf_4k_lock_ns": {
        "opt": 100.0,   # 4096 / 100 = 40.96 GB/s
        "mid": 300.0,   # 4096 / 300 = 13.65 GB/s
        "pess": 600.0,  # 4096 / 600 =  6.83 GB/s
    },
    "thp_fault_ns_per_byte": 0.015,      # madv_hugepage steady state (VM bimodal spike caveat!)
    "hugetlb_fault_ns_per_byte": 0.008,  # map_hugetlb pre-reserved deterministic
}

# Stream-agnostic Wave 5 dispatch rule (mirrors research/w5_candidate/src/lib.rs:152)
DISPATCH_RULE = {
    "stream_agnostic": True,
    "f_star_split_2t": 0.61,
    "bypass_b2_bytes": 1024 * 1024,
    "default_chunk_bytes": 1024 * 1024,
    "super_chunk_gz": 8 * 1024 * 1024,
    "stream_cap_formula": "t + 2",
    "fresh_6a_enabled": False,
    "stream_6a_enabled": True,
    "stream_direct_c0_enabled": True,
    "rules": [
        "t == 1 -> w5_direct_1t (stream: L2 + L4 192K ring; fresh: L2 + ISIZE prealloc)",
        "t == 2 and C < 1 MiB -> w5_direct_1t",
        "t == 2 and C >= 1 MiB -> w5_split_direct_2t (f* = 0.61, 6A suffix, reusable slots)",
        "t >= 3 and C < 2 * chunk_bytes -> w5_direct_1t",
        "t >= 3 and C >= 2 * chunk_bytes -> w5_highthread (stream: M3a+L2+PAD+6A+direct_c0; fresh: M3a+L2+PAD)",
    ],
}


def solve_3x3(A: list[list[float]], b: list[float]) -> list[float]:
    n = len(b)
    M = [A[i][:] + [b[i]] for i in range(n)]
    for col in range(n):
        piv = max(range(col, n), key=lambda r: abs(M[r][col]))
        M[col], M[piv] = M[piv], M[col]
        if abs(M[col][col]) < 1e-12:
            raise ValueError("singular matrix")
        for r in range(col + 1, n):
            f = M[r][col] / M[col][col]
            for c in range(col, n + 1):
                M[r][c] -= f * M[col][c]
    x = [0.0] * n
    for i in range(n - 1, -1, -1):
        s = M[i][n] - sum(M[i][j] * x[j] for j in range(i + 1, n))
        x[i] = s / M[i][i]
    return x


def fit_calibration() -> dict:
    census_all = json.loads(CENSUS_PATH.read_text())["cg_slices"]
    probes = json.loads((DATA / "cp1_probes_cg.json").read_text())["delta"]
    ablate = json.loads((DATA / "cp1_cal_ablate_cg.json").read_text())
    stats = json.loads((DATA / "cp1_cal_stats.json").read_text())

    for n in CAL_SLICES:
        assert census_all[n]["split"] == "calibration", f"Refusing non-calibration slice {n}"

    # Unit probe costs
    crc_ir_per_byte = probes["crc_1m_10"]["Ir"] / (10.0 * 1024 * 1024)
    finder_w3_ir_per_byte = probes["finder_w3_1m_incomp"]["Ir"] / (1024 * 1024)
    finder_rep_incomp_ir_per_byte = probes["finder_repaired_1m_incomp"]["Ir"] / (1024 * 1024)
    finder_rep_stored_ir_per_byte = probes["finder_repaired_1m_stored"]["Ir"] / (1024 * 1024)
    finder_w3_stored_ir_per_byte = probes["finder_w3_1m_stored"]["Ir"] / (1024 * 1024)
    hdr_bounds_ir = probes["bounds_check_hdr_10000"]["Ir"] / 10_000.0

    # Constructor costs (Ir)
    ctors = {
        k: {
            "Ir": probes[k]["Ir"],
            "Dr": probes[k]["Dr"],
            "Dw": probes[k]["Dw"],
            "DLmr": probes[k]["DLmr"],
            "DLmw": probes[k]["DLmw"],
        }
        for k in [
            "ctor_candidate_pools",
            "ctor_lut16_nib",
            "ctor_w3_lut16_nib",
            "ctor_split_scratch",
            "ctor_ht_scratch",
            "ctor_decoupled_16k",
            "ctor_direct_dec",
        ]
    }
    build_opt_probe = {
        "w3_overflow_ir": probes["build_opt_w3_overflow_1000"]["Ir"] / 1000.0,
        "inline_overflow_ir": probes["build_opt_inline_overflow_1000"]["Ir"] / 1000.0,
        "w3_nooverflow_ir": probes["build_opt_w3_nooverflow_1000"]["Ir"] / 1000.0,
        "inline_nooverflow_ir": probes["build_opt_inline_nooverflow_1000"]["Ir"] / 1000.0,
    }
    # Corrected stored_direct_ir_per_byte: pure memcpy-like copy (1.0 B/B read + write)
    # avoiding W4 Peer 1's CRC+slide double count (actual stored loop ~ 0.65 Ir/B + CRC 0.43 Ir/B).
    stored_direct_copy_ir_per_byte = 0.65
    stored_direct_block_ir = 800.0
    # Use W4 micro-probe extra vec32/vec16 terms (unchanged physics on AVX2)
    vec32_extra_direct_ir = 16.0  # L2 32B copy continuation
    vec16_extra_p1_ir = 18.0      # L2 u16 vec16 continuation
    vec32_extra_p2_ir = 7.5       # L2 replay continuation (reflects bounds-check overhead found!)

    # Fit exact 3x3 mechanistic parameters on calibration slices ONLY for:
    #   w5_direct_1t (fresh & stream), ht_w5_full (stream & fresh), w5_split_direct_2t (stream),
    #   w5_decoupled_spsc_2t (stream), ht_base_m3a (stream)
    def solve_2d_ols(A: list[list[float]], b: list[float]) -> tuple[float, float]:
        """Exact 2-parameter OLS (normal equations) with zero external deps."""
        a00 = sum(r[0] * r[0] for r in A)
        a01 = sum(r[0] * r[1] for r in A)
        a11 = sum(r[1] * r[1] for r in A)
        b0 = sum(r[0] * y for r, y in zip(A, b))
        b1 = sum(r[1] * y for r, y in zip(A, b))
        det = a00 * a11 - a01 * a01
        if abs(det) < 1e-12:
            raise ValueError("singular 2x2 normal matrix")
        return ((a11 * b0 - a01 * b1) / det, (a00 * b1 - a01 * b0) / det)

    # First-principles anchored dynamic-block header cost (from measured build_opt micro-probes:
    # lit table + dist table + precode table + bit-reading ~ 2x table build).
    hdr_dyn_direct = round(build_opt_probe["inline_nooverflow_ir"] * 1.45, 1)  # ~17,862 Ir/blk
    hdr_dyn_ht = round(build_opt_probe["w3_nooverflow_ir"] * 2.05, 1)          # ~26,922 Ir/blk

    A_dir, b_dir, b_dir_slide = [], [], []
    A_ht_s, b_ht_s, b_ht_f = [], [], []
    A_base, b_base = [], []
    A_sp, b_sp = [], []
    A_spsc, b_spsc = [], []
    A_bcm_d, b_bcm_d = [], []
    A_bcm_ht, b_bcm_ht = [], []
    tok_bb_cal = {"ht_w5_stream": [], "ht_base_m3a": [], "split_2t_6a": [], "spsc_2t_16k": []}

    for n in CAL_SLICES:
        c = census_all[n]
        raw = c["raw_bytes"]
        lit = c["lit_syms"]
        mat = c["match_syms"]
        blk_d = c["blocks_dynamic"]
        sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
        vec32_extra = max(0, c["copy_vec32_iters"] - mat)
        vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
        rew = c["ring_rewinds_r192k"]
        chk_b = max(0, c["chunks_kept"] - c["members"])

        # Real calibration token footprints
        for sk in tok_bb_cal:
            arm_key = "ht_base_m3a_stream" if sk == "ht_base_m3a" else sk
            tok_bb_cal[sk].append(stats[n][arm_key]["tok_b_per_b"])

        f_rep_ir = ablate[n]["finder"]["repaired"]["Ir"]

        # 1. w5_direct_1t (fit directly on stream so fresh ISIZE memset does not contaminate lit/match)
        obs_ds = ablate[n]["stream"]["w5_direct_1t_t1"]["Ir"]
        obs_df = ablate[n]["fresh"]["w5_direct_1t_t1"]["Ir"]
        known_d = (
            hdr_dyn_direct * blk_d
            + crc_ir_per_byte * raw
            + vec32_extra_direct_ir * vec32_extra
            + 8.0 * sub
            + hdr_bounds_ir
        )
        A_dir.append([lit, mat])
        b_dir.append(obs_ds - known_d)
        b_dir_slide.append(obs_df - obs_ds)  # positive: fresh prealloc zeroing vs L4 ring
        A_bcm_d.append([lit, mat, blk_d])
        b_bcm_d.append(ablate[n]["stream"]["w5_direct_1t_t1"]["Bcm"])

        # 2. ht_base_m3a (stream, uses repaired finder inside w5_candidate)
        obs_base = ablate[n]["stream"]["ht_base_m3a_t1"]["Ir"]
        known_ht = (
            f_rep_ir
            + hdr_dyn_ht * blk_d
            + crc_ir_per_byte * raw
            + vec16_extra_p1_ir * vec16_extra
            + vec32_extra_p2_ir * vec32_extra
            + 65_000.0 * rew
            + 120_000.0 * chk_b
            + 15.0 * sub
        )
        A_base.append([lit, mat])
        b_base.append(obs_base - known_ht)

        # 3. ht_w5_full (stream: EXT+L2+PAD+DC0, fresh: L2+PAD)
        obs_hts = ablate[n]["stream"]["ht_w5_full_t1"]["Ir"]
        obs_htf = ablate[n]["fresh"]["ht_w5_full_t1"]["Ir"]
        A_ht_s.append([lit, mat])
        b_ht_s.append(obs_hts - known_ht)
        b_ht_f.append(obs_htf - known_ht)
        A_bcm_ht.append([lit, mat, blk_d])
        b_bcm_ht.append(ablate[n]["stream"]["ht_w5_full_t1"]["Bcm"])

        # 4. w5_split_direct_2t (f*=0.61, 6A suffix, 1-pt finder + SplitStreamScratch + dup LUT ctor)
        obs_sp = ablate[n]["stream"]["w5_split_direct_2t_t2"]["Ir"]
        known_sp = (
            hdr_dyn_direct * blk_d
            + crc_ir_per_byte * raw
            + vec32_extra_direct_ir * vec32_extra
            + ctors["ctor_split_scratch"]["Ir"]
            + 2.0 * ctors["ctor_lut16_nib"]["Ir"]
            + 12.0 * sub
        )
        A_sp.append([lit, mat])
        b_sp.append(obs_sp - known_sp)

        # 5. w5_decoupled_spsc_2t (16k slabs + DecoupledScratch ctor)
        obs_spsc = ablate[n]["stream"]["w5_decoupled_spsc_2t_t2"]["Ir"]
        known_spsc = (
            hdr_dyn_ht * blk_d
            + crc_ir_per_byte * raw
            + vec16_extra_p1_ir * vec16_extra
            + vec32_extra_p2_ir * vec32_extra
            + ctors["ctor_decoupled_16k"]["Ir"]
            + 12.0 * sub
        )
        A_spsc.append([lit, mat])
        b_spsc.append(obs_spsc - known_spsc)

    c_d = [*solve_2d_ols(A_dir, b_dir), hdr_dyn_direct]
    fresh_prealloc_ir_per_byte = sum(b_dir_slide) / sum(census_all[n]["raw_bytes"] for n in CAL_SLICES)
    c_base = [*solve_2d_ols(A_base, b_base), hdr_dyn_ht]
    c_hts = [*solve_2d_ols(A_ht_s, b_ht_s), hdr_dyn_ht]
    c_htf = [*solve_2d_ols(A_ht_s, b_ht_f), hdr_dyn_ht]
    c_sp = [*solve_2d_ols(A_sp, b_sp), hdr_dyn_direct]
    c_spsc = [*solve_2d_ols(A_spsc, b_spsc), hdr_dyn_ht]
    slide_ir_per_byte = -fresh_prealloc_ir_per_byte
    bcm_d = solve_3x3(A_bcm_d, b_bcm_d)
    bcm_ht = solve_3x3(A_bcm_ht, b_bcm_ht)

    for label, vec in [
        ("w5_direct_1t", c_d),
        ("ht_base_m3a", c_base),
        ("ht_w5_full_stream", c_hts),
        ("ht_w5_full_fresh", c_htf),
        ("w5_split_direct_2t", c_sp),
        ("w5_decoupled_spsc_2t", c_spsc),
    ]:
        assert vec[0] > 0 and vec[1] > 0 and vec[2] > 0, f"Non-positive coefficient in {label}: {vec}"

    # Exact first-principles compositional overhead for `6A + direct_c0` tail_buf (mean across cal slices)
    tail_overheads = []
    split_sync_overheads = []
    for n in CAL_SLICES:
        raw = census_all[n]["raw_bytes"]
        f_ir = ablate[n]["finder"]["repaired"]["Ir"]
        d_ir = ablate[n]["stream"]["w5_direct_1t_t1"]["Ir"]
        hf_ir = ablate[n]["fresh"]["ht_w5_full_t1"]["Ir"] - f_ir
        obs_hts = ablate[n]["stream"]["ht_w5_full_t1"]["Ir"]
        t_bytes = st_b = stats[n]["ht_w5_stream"]["tail_bytes"]
        f_tail = t_bytes / raw
        mix_ht = f_ir + (1.0 - f_tail) * hf_ir + f_tail * d_ir
        if t_bytes > 0:
            tail_overheads.append((obs_hts - mix_ht) / t_bytes)

        obs_sp_no6a = ablate[n]["stream"]["w5_split_direct_2t_no6a_t2"]["Ir"]
        pref = stats[n]["split_2t_6a"]["prefix_bytes"] / raw
        ctor_sp = ctors["ctor_split_scratch"]["Ir"] + 2 * ctors["ctor_lut16_nib"]["Ir"]
        mix_sp = ctor_sp + pref * d_ir + (1.0 - pref) * hf_ir
        split_sync_overheads.append((obs_sp_no6a - mix_sp) / raw)

    c_tail_overhead_ir_per_byte = sum(tail_overheads) / len(tail_overheads)
    c_split_sync_ir_per_byte = sum(split_sync_overheads) / len(split_sync_overheads)
    mean_cal_tail_frac = sum(stats[n]["ht_w5_stream"]["tail_bytes"] / census_all[n]["raw_bytes"] for n in CAL_SLICES) / len(CAL_SLICES)
    mean_cal_pref_frac = sum(stats[n]["split_2t_6a"]["prefix_bytes"] / census_all[n]["raw_bytes"] for n in CAL_SLICES) / len(CAL_SLICES)
    cal_hw = {}
    for arm_key in ("w5_direct_1t_t1", "w5_split_direct_2t_t2", "w5_decoupled_spsc_2t_t2", "ht_w5_full_t1"):
        tot_raw = sum(census_all[n]["raw_bytes"] for n in CAL_SLICES)
        cal_hw[arm_key] = {
            "d1mr_per_b": round(sum(ablate[n]["stream"][arm_key]["D1mr"] for n in CAL_SLICES) / tot_raw, 6),
            "dlmr_per_b": round(sum(ablate[n]["stream"][arm_key]["DLmr"] for n in CAL_SLICES) / tot_raw, 6),
            "dlmw_per_b": round(sum(ablate[n]["stream"][arm_key]["DLmw"] for n in CAL_SLICES) / tot_raw, 6),
            "bcm_per_b": round(sum(ablate[n]["stream"][arm_key]["Bcm"] for n in CAL_SLICES) / tot_raw, 6),
        }

    # Mean repaired-finder overhead per raw byte on calibration dynamic slices (for OOS non-finder prediction)
    mean_rep_finder_ir_per_raw = (
        sum(ablate[n]["finder"]["repaired"]["Ir"] for n in CAL_SLICES)
        / sum(census_all[n]["raw_bytes"] for n in CAL_SLICES)
    )
    mean_w3_finder_ir_per_raw = (
        sum(ablate[n]["finder"]["w3"]["Ir"] for n in CAL_SLICES)
        / sum(census_all[n]["raw_bytes"] for n in CAL_SLICES)
    )

    params = {
        "schema": "w5_independent_price_model_v1",
        "candidate_sha": "d663ffbc0752a5bd0ddba37898b628707b6fa091",
        "w3_reference_sha": "ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d",
        "calibration_slices": CAL_SLICES,
        "heldout_touched": False,
        "i9_constants": I9_CONST,
        "dispatch_rule": DISPATCH_RULE,
        "probe_unit_costs": {
            "crc_ir_per_byte": round(crc_ir_per_byte, 5),
            "finder_w3_incomp_ir_per_byte": round(finder_w3_ir_per_byte, 3),
            "finder_repaired_incomp_ir_per_byte": round(finder_rep_incomp_ir_per_byte, 3),
            "finder_w3_stored_ir_per_byte": round(finder_w3_stored_ir_per_byte, 3),
            "finder_repaired_stored_ir_per_byte": round(finder_rep_stored_ir_per_byte, 3),
            "mean_rep_finder_ir_per_raw_cal": round(mean_rep_finder_ir_per_raw, 4),
            "mean_w3_finder_ir_per_raw_cal": round(mean_w3_finder_ir_per_raw, 4),
            "hdr_bounds_check_ir": round(hdr_bounds_ir, 2),
            "stored_direct_copy_ir_per_byte": stored_direct_copy_ir_per_byte,
            "stored_direct_block_ir": stored_direct_block_ir,
            "vec32_extra_direct_ir": vec32_extra_direct_ir,
            "vec16_extra_p1_ir": vec16_extra_p1_ir,
            "vec32_extra_p2_ir": vec32_extra_p2_ir,
            "build_opt": build_opt_probe,
        },
        "constructors": ctors,
        "cal_tok_b_per_b_mean": {
            k: round(sum(v) / len(v), 5) for k, v in tok_bb_cal.items()
        },
        "cal_hw_rates_stream": cal_hw,
        "w5_direct_1t": {
            "c_lit_ir": round(c_d[0], 4),
            "c_match_ir": round(c_d[1], 4),
            "c_hdr_dyn_ir": round(c_d[2], 2),
            "c_stream_vs_fresh_byte_ir": round(slide_ir_per_byte, 4),
            "c_vec32_extra_ir": vec32_extra_direct_ir,
            "c_sub_lookup_ir": 8.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
            "c_stored_byte_ir": stored_direct_copy_ir_per_byte,
            "c_stored_blk_ir": stored_direct_block_ir,
            "c_hdr_bounds_ir": round(hdr_bounds_ir, 2),
            "bcm_lit": round(bcm_d[0], 5),
            "bcm_match": round(bcm_d[1], 5),
            "bcm_hdr_dyn": round(bcm_d[2], 3),
        },
        "ht_base_m3a_stream": {
            "c_lit_ir": round(c_base[0], 4),
            "c_match_ir": round(c_base[1], 4),
            "c_hdr_dyn_ir": round(c_base[2], 2),
            "c_vec16_extra_ir": vec16_extra_p1_ir,
            "c_vec32_extra_ir": vec32_extra_p2_ir,
            "c_rewind_r192k_ir": 65_000.0,
            "c_win_handoff_ir": 120_000.0,
            "c_sub_lookup_ir": 15.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
        },
        "ht_w5_full_stream": {
            "model": "compositional_convex_mix",
            "c_tail_overhead_ir_per_byte": round(c_tail_overhead_ir_per_byte, 4),
            "default_cal_tail_frac": round(mean_cal_tail_frac, 4),
            "c_lit_ir": round(c_hts[0], 4),
            "c_match_ir": round(c_hts[1], 4),
            "c_hdr_dyn_ir": round(c_hts[2], 2),
            "c_vec16_extra_ir": vec16_extra_p1_ir,
            "c_vec32_extra_ir": vec32_extra_p2_ir,
            "c_rewind_r192k_ir": 65_000.0,
            "c_win_handoff_ir": 120_000.0,
            "c_sub_lookup_ir": 15.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
            "bcm_lit": round(bcm_ht[0], 5),
            "bcm_match": round(bcm_ht[1], 5),
            "bcm_hdr_dyn": round(bcm_ht[2], 3),
        },
        "ht_w5_full_fresh": {
            "c_lit_ir": round(c_htf[0], 4),
            "c_match_ir": round(c_htf[1], 4),
            "c_hdr_dyn_ir": round(c_htf[2], 2),
            "c_vec16_extra_ir": vec16_extra_p1_ir,
            "c_vec32_extra_ir": vec32_extra_p2_ir,
            "c_rewind_r192k_ir": 65_000.0,
            "c_win_handoff_ir": 120_000.0,
            "c_sub_lookup_ir": 15.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
        },
        "w5_split_direct_2t": {
            "model": "compositional_convex_mix",
            "c_split_sync_ir_per_byte": round(c_split_sync_ir_per_byte, 4),
            "default_cal_pref_frac": round(mean_cal_pref_frac, 4),
            "c_lit_ir": round(c_sp[0], 4),
            "c_match_ir": round(c_sp[1], 4),
            "c_hdr_dyn_ir": round(c_sp[2], 2),
            "c_vec32_extra_ir": vec32_extra_direct_ir,
            "c_sub_lookup_ir": 12.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
            "fixed_ctor_ir": ctors["ctor_split_scratch"]["Ir"] + 2 * ctors["ctor_lut16_nib"]["Ir"],
        },
        "w5_decoupled_spsc_2t": {
            "c_lit_ir": round(c_spsc[0], 4),
            "c_match_ir": round(c_spsc[1], 4),
            "c_hdr_dyn_ir": round(c_spsc[2], 2),
            "c_vec16_extra_ir": vec16_extra_p1_ir,
            "c_vec32_extra_ir": vec32_extra_p2_ir,
            "c_sub_lookup_ir": 12.0,
            "c_crc_byte_ir": round(crc_ir_per_byte, 5),
            "fixed_ctor_ir": ctors["ctor_decoupled_16k"]["Ir"],
        },
    }
    FROZEN_PATH.write_text(json.dumps(params, indent=2) + "\n")
    print(f"[fit] Froze CP1 parameters -> {FROZEN_PATH} (heldout_touched=False)")
    for k in ("w5_direct_1t", "ht_base_m3a_stream", "ht_w5_full_stream", "ht_w5_full_fresh", "w5_split_direct_2t", "w5_decoupled_spsc_2t"):
        p = params[k]
        print(f"  {k:22s}: lit={p['c_lit_ir']:7.2f}  match={p['c_match_ir']:7.2f}  hdr_dyn={p['c_hdr_dyn_ir']:9.1f}")
    print(f"  direct stream-vs-fresh: {slide_ir_per_byte:+.4f} Ir/B")
    return params


def predict_direct(c: dict, params: dict, mode: str = "stream") -> dict:
    p = params["w5_direct_1t"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    blk_s = c["blocks_stored"]
    st_b = c["stored_bytes"]
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    ir = (
        p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_stored_byte_ir"] * st_b
        + p["c_stored_blk_ir"] * blk_s
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
        + p["c_hdr_bounds_ir"] * c.get("members", 1)
    )
    if mode == "fresh":
        ir += (-p["c_stream_vs_fresh_byte_ir"]) * raw
    bcm = max(0.0, p["bcm_lit"] * lit + p["bcm_match"] * mat + p["bcm_hdr_dyn"] * blk_d)
    return {"Ir": ir, "Bcm": bcm}


def predict_ht(
    c: dict,
    params: dict,
    variant: str = "ht_w5_full_stream",
    finder_ir: float | None = None,
    tail_frac: float | None = None,
) -> dict:
    raw = c["raw_bytes"]
    if finder_ir is None:
        finder_ir = params["probe_unit_costs"]["mean_rep_finder_ir_per_raw_cal"] * raw
    if variant == "ht_w5_full_stream":
        p = params["ht_w5_full_stream"]
        tf = p["default_cal_tail_frac"] if tail_frac is None else tail_frac
        hf_no_f = predict_ht(c, params, "ht_w5_full_fresh", finder_ir=0.0)["Ir"]
        d_s = predict_direct(c, params, "stream")["Ir"]
        ir = finder_ir + (1.0 - tf) * hf_no_f + tf * d_s + p["c_tail_overhead_ir_per_byte"] * (tf * raw)
        return {"Ir": ir}
    p = params[variant]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    rew = c["ring_rewinds_r192k"]
    chk_b = max(0, c["chunks_kept"] - c["members"])
    ir = (
        finder_ir
        + p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_vec16_extra_ir"] * vec16_extra
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_rewind_r192k_ir"] * rew
        + p["c_win_handoff_ir"] * chk_b
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    if c["blocks_stored"] > 0:
        ir += 3.8 * c["stored_bytes"]
    return {"Ir": ir}


def predict_split(c: dict, params: dict, pref_frac: float | None = None) -> dict:
    p = params["w5_split_direct_2t"]
    raw = c["raw_bytes"]
    pf = p["default_cal_pref_frac"] if pref_frac is None else pref_frac
    d_s = predict_direct(c, params, "stream")["Ir"]
    hf_no_f = predict_ht(c, params, "ht_w5_full_fresh", finder_ir=0.0)["Ir"]
    ir = p["fixed_ctor_ir"] + pf * d_s + (1.0 - pf) * hf_no_f + p["c_split_sync_ir_per_byte"] * raw
    return {"Ir": ir}


def predict_spsc(c: dict, params: dict) -> dict:
    p = params["w5_decoupled_spsc_2t"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    ir = (
        p["fixed_ctor_ir"]
        + p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_vec16_extra_ir"] * vec16_extra
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    if c["blocks_stored"] > 0:
        ir += 3.5 * c["stored_bytes"]
    return {"Ir": ir}


def eval_heldout() -> dict:
    params = json.loads(FROZEN_PATH.read_text())
    census_all = json.loads(CENSUS_PATH.read_text())
    ho_cg = json.loads((DATA / "cp2_heldout_cg.json").read_text())
    ho_finder = json.loads((DATA / "cp2_heldout_finder_cg.json").read_text())
    ho_stats = json.loads((DATA / "cp2_heldout_stats.json").read_text())

    rows = []
    errs = {"w5_direct_1t": [], "ht_w5_full_stream": [], "ht_base_m3a_stream": [], "ht_w5_full_fresh": [], "w5_split_direct_2t": [], "w5_decoupled_spsc_2t": []}

    print("=== Out-of-Sample Held-Out Validation (ZERO post-hoc refitting!) ===")
    for name in ["cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8", "heldout-small-1m", "heldout-multimember", "heldout-stored", "wd-64", "heldout-wd-tail"]:
        if name not in ho_cg:
            continue
        c = census_all["cg_slices"].get(name) or census_all["corpora"].get(name)
        if c is None:
            continue
        is_deg = c["blocks_dynamic"] == 0 and c["blocks_fixed"] == 0
        is_oos = c["split"] == "heldout"
        f_ir = ho_finder.get(name, {}).get("repaired", {}).get("Ir")
        raw = c["raw_bytes"]
        st_ent = ho_stats.get(name, {})
        tail_frac = st_ent["ht_w5_stream"]["tail_bytes"] / raw if "ht_w5_stream" in st_ent else None
        pref_frac = st_ent["split_2t_6a"]["prefix_bytes"] / raw if "split_2t_6a" in st_ent else None

        checks = []
        if "w5_direct_1t_t1" in ho_cg[name]["stream"]:
            checks.append(("w5_direct_1t", "stream", predict_direct(c, params, "stream")["Ir"], ho_cg[name]["stream"]["w5_direct_1t_t1"]["Ir"]))
        if "w5_direct_1t_t1" in ho_cg[name]["fresh"]:
            checks.append(("w5_direct_1t", "fresh", predict_direct(c, params, "fresh")["Ir"], ho_cg[name]["fresh"]["w5_direct_1t_t1"]["Ir"]))
        if "ht_w5_full_t1" in ho_cg[name]["stream"]:
            checks.append(("ht_w5_full_stream", "stream", predict_ht(c, params, "ht_w5_full_stream", f_ir, tail_frac)["Ir"], ho_cg[name]["stream"]["ht_w5_full_t1"]["Ir"]))
        if "ht_base_m3a_t1" in ho_cg[name]["stream"]:
            checks.append(("ht_base_m3a_stream", "stream", predict_ht(c, params, "ht_base_m3a_stream", f_ir)["Ir"], ho_cg[name]["stream"]["ht_base_m3a_t1"]["Ir"]))
        if "ht_w5_full_t1" in ho_cg[name]["fresh"]:
            checks.append(("ht_w5_full_fresh", "fresh", predict_ht(c, params, "ht_w5_full_fresh", f_ir)["Ir"], ho_cg[name]["fresh"]["ht_w5_full_t1"]["Ir"]))
        if "w5_split_direct_2t_t2" in ho_cg[name]["stream"]:
            checks.append(("w5_split_direct_2t", "stream", predict_split(c, params, pref_frac)["Ir"], ho_cg[name]["stream"]["w5_split_direct_2t_t2"]["Ir"]))
        if "w5_decoupled_spsc_2t_t2" in ho_cg[name]["stream"]:
            checks.append(("w5_decoupled_spsc_2t", "stream", predict_spsc(c, params)["Ir"], ho_cg[name]["stream"]["w5_decoupled_spsc_2t_t2"]["Ir"]))

        for arm, mode, pred, obs in checks:
            rel = (pred - obs) / obs * 100.0
            tag = " [degenerate-stored]" if is_deg else (" [cal-full]" if not is_oos else "")
            print(f"  {arm:20s}/{mode:6s} {name:20s}: pred={pred:>13,.0f} obs={obs:>13,.0f} err={rel:+6.2f}%{tag}")
            rows.append({"arm": arm, "mode": mode, "corpus": name, "oos": is_oos, "degenerate": is_deg, "pred_ir": round(pred, 1), "obs_ir": obs, "signed_err_pct": round(rel, 3)})
            if is_oos and not is_deg and name in ("cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8", "heldout-small-1m", "heldout-multimember"):
                errs[arm].append(abs(rel))

    print("\n=== OOS Non-Degenerate Ir MAPE Summary (target <= 8.0%) ===")
    mapes = {}
    for arm, vals in errs.items():
        if vals:
            m = sum(vals) / len(vals)
            mapes[arm] = round(m, 3)
            print(f"  {arm:22s}: MAPE = {m:5.2f}% (n={len(vals)})")

    out = {"heldout_refit": False, "mapes_pct": mapes, "rows": rows}
    (DATA / "cp2_oos_eval.json").write_text(json.dumps(out, indent=2) + "\n")
    return out


def project_i9() -> dict:
    """Strictly separated streaming vs fresh-output i9-10900K projections (t in {1,2,4,8,10,20})."""
    params = json.loads(FROZEN_PATH.read_text())
    k = params["i9_constants"]
    freq = k["freq_ghz"]
    dram_gbs = k["dram_rw_gbs"]
    coh_cyc = k["l2_to_l3_to_l2_cyc"]
    ab_cal = json.loads((DATA / "cp1_cal_ablate_cg.json").read_text())
    ho_path = DATA / "cp2_heldout_cg.json"
    ho_cg = json.loads(ho_path.read_text()) if ho_path.exists() else {}
    cen = json.loads(CENSUS_PATH.read_text())
    st_cal = json.loads((DATA / "cp1_cal_stats.json").read_text())
    st_ho = json.loads((DATA / "cp2_heldout_stats.json").read_text()) if (DATA / "cp2_heldout_stats.json").exists() else {}

    # Representative workloads for t in {1,2,4,8,10,20} (using real measured CG counters!)
    workloads = [
        ("wd-64", ho_cg.get("wd-64"), cen["corpora"]["wd-64"], st_ho.get("wd-64")),
        ("heldout-wd-tail", ho_cg.get("heldout-wd-tail"), cen["corpora"]["heldout-wd-tail"], st_ho.get("heldout-wd-tail")),
        ("cg_wd-16", ab_cal["cg_wd-16"], cen["cg_slices"]["cg_wd-16"], st_cal["cg_wd-16"]),
        ("cg_source-8", ab_cal["cg_source-8"], cen["cg_slices"]["cg_source-8"], st_cal["cg_source-8"]),
        ("cg_binary-8", ab_cal["cg_binary-8"], cen["cg_slices"]["cg_binary-8"], st_cal["cg_binary-8"]),
    ]

    threads_list = [1, 2, 4, 8, 10, 20]
    stream_rows = []
    fresh_rows = []

    for cname, cg_entry, cmeta, smeta in workloads:
        if cg_entry is None:
            continue
        raw = cmeta["raw_bytes"]
        gz = cmeta["gz_bytes"]
        ratio = cmeta["ratio"]
        lit = cmeta["lit_syms"]
        mat = cmeta["match_syms"]
        sub = cmeta["lit_sub_lookups"] + cmeta["dist_sub_lookups"]
        n_chunks = max(1, math.ceil(gz / (1024 * 1024)))
        chain_cyc_total = k["huff_lit_chain_cyc"] * lit + k["huff_match_chain_cyc"] * mat + k["subtable_extra_chain_cyc"] * sub
        tok_bb_ht = smeta["ht_w5_stream"]["tok_b_per_b"] if smeta else 0.12
        tok_bb_sp = smeta["split_2t_6a"]["tok_b_per_b"] if smeta else 0.08

        # --- STREAMING (cap = t + 2, reusable pool, L4 192K at 1T, Split-Direct 2T at 2T, HT W5 at t>=4) ---
        for t in threads_list:
            if t == 1:
                arm = "w5_direct_1t"
                d = cg_entry["stream"]["w5_direct_1t_t1"]
                ooo = k["ooo_ipc_direct"]
                tok_bb = 0.0
                coh_lines_per_b = 0.0
                eff_par = 1.0
                cap = 1
                dram_rw_bb = (1.0 / ratio) + 1.0  # gz read + stream out write
            elif t == 2:
                arm = "w5_split_direct_2t"
                d = cg_entry["stream"]["w5_split_direct_2t_t2"]
                ooo = k["ooo_ipc_split"]
                tok_bb = tok_bb_sp
                # Cross-core coherence: Core 1 publishes window (32K) + tok_a to Core 0 per super-chunk
                coh_lines_per_b = (32768.0 / 64.0 + (tok_bb * raw) / 64.0) / raw
                eff_par = 1.62  # asymmetric f*=0.61 empirical load balance on 2 cores
                cap = 2
                dram_rw_bb = (1.0 / ratio) + 1.0 + 2.0 * tok_bb
            else:
                arm = "w5_highthread"
                d = cg_entry["stream"]["ht_w5_full_t1"]
                ooo = k["ooo_ipc_m3a"]
                tok_bb = tok_bb_ht
                cap = t + 2
                # Cross-core coherence: 32K window + token handoff per chunk boundary
                coh_lines_per_b = ((max(n_chunks - 1, 0) * 32768.0) / 64.0 + (tok_bb * raw) / 64.0) / raw
                phys = min(t, k["physical_cores"])
                smt = k["smt_speedup_2t_per_core"] if t == 20 else 1.0
                # Cap effective concurrency by available chunks (realistic!)
                eff_par = min(phys * smt, float(n_chunks)) * 0.90  # 10% pipeline bubble/drain
                # DRAM R+W: compressed in + tokens R+W (if spills L3) + output out
                # On i9 20 MiB L3, cap = t + 2; at high t token + out buffers exceed L3!
                spill = 1.0 if (cap * (1.2 + tok_bb * 6.0)) > 16.0 else 0.25
                dram_rw_bb = (1.0 / ratio) + 1.0 + 2.0 * tok_bb * spill

            ir_b = d["Ir"] / raw
            bcm_b = d["Bcm"] / raw
            d1mr_b = d["D1mr"] / raw
            dlmr_b = d["DLmr"] / raw
            dlmw_b = d["DLmw"] / raw
            core_cyc_b = max(chain_cyc_total / raw, ir_b / ooo) + bcm_b * k["bcm_penalty_cyc"] + d1mr_b * k["d1mr_l2_hit_cyc"]
            mem_cyc_b = dlmr_b * k["dlmr_dram_cyc"] + dlmw_b * k["dlmw_dram_cyc"]
            coh_cyc_b = coh_lines_per_b * coh_cyc
            total_work_cyc_b = core_cyc_b + mem_cyc_b + coh_cyc_b
            # Spawn/handoff amortized over raw bytes
            spawn_cyc_b = (k["thread_spawn_cyc"] * max(t - 1, 0) + k["win_handoff_cyc"] * max(n_chunks - 1, 0)) / raw
            compute_gbs = (freq * eff_par) / (total_work_cyc_b + spawn_cyc_b * eff_par)
            dram_ceil_gbs = dram_gbs / dram_rw_bb
            proj_gbs = min(compute_gbs, dram_ceil_gbs)
            bottleneck = "DRAM_35GBs" if dram_ceil_gbs <= compute_gbs else "core/chain/coh"
            stream_rows.append({
                "corpus": cname,
                "threads": t,
                "cap": cap,
                "arm": arm,
                "n_chunks": n_chunks,
                "tok_b_per_b": round(tok_bb, 4),
                "dram_rw_bb": round(dram_rw_bb, 3),
                "ir_per_b": round(ir_b, 2),
                "coh_cyc_per_b": round(coh_cyc_b, 3),
                "compute_gbs": round(compute_gbs, 2),
                "dram_ceil_gbs": round(dram_ceil_gbs, 2),
                "proj_gbs": round(proj_gbs, 2),
                "bottleneck": bottleneck,
            })

        # --- FRESH-OUTPUT WHOLE-MEMBER (wd-64, heldout-wd-tail, cg_* using fresh/stream CG) ---
        if "w5_direct_1t_t1" in cg_entry["fresh"] or "ht_w5_full_t1" in cg_entry["stream"]:
            # Use measured fresh CG where available, else stream CG for compute floor cross-check
            for t in threads_list:
                if t == 1:
                    arm = "w5_direct_1t"
                    d = cg_entry["fresh"].get("w5_direct_1t_t1", cg_entry["stream"]["w5_direct_1t_t1"])
                    ooo = k["ooo_ipc_direct"]
                    eff_par = 1.0
                    dram_rw_bb = (1.0 / ratio) + 1.0
                elif t == 2:
                    arm = "w5_split_direct_2t"
                    d = cg_entry["stream"]["w5_split_direct_2t_t2"]
                    ooo = k["ooo_ipc_split"]
                    eff_par = 1.62
                    dram_rw_bb = (1.0 / ratio) + 1.0 + 2.0 * tok_bb_sp
                else:
                    arm = "w5_highthread_no6a"  # 6A gated OFF in fresh!
                    d = cg_entry["fresh"].get("ht_w5_full_t1", cg_entry["stream"]["ht_w5_full_t1"])
                    ooo = k["ooo_ipc_m3a"]
                    phys = min(t, k["physical_cores"])
                    smt = k["smt_speedup_2t_per_core"] if t == 20 else 1.0
                    eff_par = min(phys * smt, float(n_chunks)) * 0.90
                    dram_rw_bb = (1.0 / ratio) + 1.0 + 2.0 * 0.22  # no 6A -> ~0.22 tok B/B

                ir_b = d["Ir"] / raw
                bcm_b = d["Bcm"] / raw
                core_cyc_b = max(chain_cyc_total / raw, ir_b / ooo) + bcm_b * k["bcm_penalty_cyc"]
                compute_ns_b = (core_cyc_b / freq) / eff_par
                dram_ns_b = dram_rw_bb / dram_gbs
                base_ns_b = max(compute_ns_b, dram_ns_b)
                munmap_ns_b = k["munmap_ns_per_byte"]

                alloc_proj = {}
                for mode_name, pf_ns_b in [
                    ("calloc_4k_opt", k["pf_4k_lock_ns"]["opt"] / 4096.0),
                    ("calloc_4k_mid", k["pf_4k_lock_ns"]["mid"] / 4096.0),
                    ("calloc_4k_pess", k["pf_4k_lock_ns"]["pess"] / 4096.0),
                    ("madv_hugepage", k["thp_fault_ns_per_byte"]),
                    ("map_hugetlb", k["hugetlb_fault_ns_per_byte"]),
                ]:
                    call_ns = base_ns_b + pf_ns_b
                    drop_ns = call_ns + munmap_ns_b
                    alloc_proj[mode_name] = {
                        "call_only_gbs": round(1.0 / call_ns, 2),
                        "drop_included_gbs": round(1.0 / drop_ns, 2),
                    }
                fresh_rows.append({
                    "corpus": cname,
                    "threads": t,
                    "arm": arm,
                    "compute_only_gbs": round(1.0 / base_ns_b, 2),
                    "alloc": alloc_proj,
                })

    out = {"streaming": stream_rows, "fresh": fresh_rows, "thp_caveat": "madv_hugepage shows steady-state THP fault cost; real Linux VMs experience bimodal compaction/defrag latency spikes."}
    (DATA / "cp3_i9_projections.json").write_text(json.dumps(out, indent=2) + "\n")

    print("\n=== i9-10900K STREAMING Projections (cap = t + 2, 4.9 GHz, 35 GB/s DDR4 R+W) ===")
    print(f"{'Corpus':16s} {'t':>2s} {'Arm':20s} {'tokB/B':>6s} {'DRAM_BB':>7s} {'Comp':>6s} {'Ceil':>6s} {'Proj':>6s} {'Bottleneck':15s}")
    for r in stream_rows:
        if r["corpus"] in ("wd-64", "heldout-wd-tail", "cg_binary-8", "cg_source-8"):
            print(f"{r['corpus']:16s} {r['threads']:2d} {r['arm']:20s} {r['tok_b_per_b']:6.3f} {r['dram_rw_bb']:7.2f} {r['compute_gbs']:6.2f} {r['dram_ceil_gbs']:6.2f} {r['proj_gbs']:6.2f} {r['bottleneck']:15s}")

    print("\n=== i9-10900K FRESH-OUTPUT Projections (wd-64 / heldout-wd-tail: call_only / drop_included GB/s) ===")
    print(f"{'Corpus':16s} {'t':>2s} {'Base':>5s} {'c4k_opt':>11s} {'c4k_mid':>11s} {'c4k_pess':>11s} {'THP*':>11s} {'hugetlb':>11s}")
    for r in fresh_rows:
        if r["corpus"] in ("wd-64", "heldout-wd-tail"):
            a = r["alloc"]
            def fmt(x): return f"{x['call_only_gbs']:4.2f}/{x['drop_included_gbs']:4.2f}"
            print(f"{r['corpus']:16s} {r['threads']:2d} {r['compute_only_gbs']:5.2f} {fmt(a['calloc_4k_opt']):>11s} {fmt(a['calloc_4k_mid']):>11s} {fmt(a['calloc_4k_pess']):>11s} {fmt(a['madv_hugepage']):>11s} {fmt(a['map_hugetlb']):>11s}")
    return out


def audit_costs() -> dict:
    params = json.loads(FROZEN_PATH.read_text())
    ab = json.loads((DATA / "cp1_cal_ablate_cg.json").read_text())
    pr = json.loads((DATA / "cp1_probes_cg.json").read_text())["delta"]
    ho_f_path = DATA / "cp2_heldout_finder_cg.json"
    ho_f = json.loads(ho_f_path.read_text()) if ho_f_path.exists() else {}

    print("\n=== Constructor & Composition Cost Audit (d663ffbc) ===")
    items = []
    # L2 delta
    l2_deltas = {c: (ab[c]["stream"]["ht_plus_l2_t1"]["Ir"] - ab[c]["stream"]["ht_base_m3a_t1"]["Ir"]) / ab[c]["stream"]["ht_base_m3a_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("L2 two-tier copy", "KEEP", f"Ir {min(l2_deltas.values()):+.2f}%..{max(l2_deltas.values()):+.2f}% across cal slices; copy_overlap 0 panics"))
    # L4 192K vs 128K
    l4_deltas = {c: (ab[c]["stream"]["w5_direct_1t_t1"]["Ir"] - ab[c]["stream"]["w5_direct_1t_l4_128k_t1"]["Ir"]) / ab[c]["stream"]["w5_direct_1t_l4_128k_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("L4 192K ring (vs 128K)", "KEEP", f"Ir {min(l4_deltas.values()):+.2f}%..{max(l4_deltas.values()):+.2f}%; DLmw ~3.3K (L2-resident)"))
    # PAD_LITS fix
    pad_deltas = {c: (ab[c]["stream"]["ht_plus_l2_pad_t1"]["Ir"] - ab[c]["stream"]["ht_plus_l2_t1"]["Ir"]) / ab[c]["stream"]["ht_plus_l2_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("PAD_LITS 8B zero-pad", "ADJUST", f"Fixes d1_len258 cliff (18.2x!), BUT regresses normal cal slices {min(pad_deltas.values()):+.2f}%..{max(pad_deltas.values()):+.2f}% via match_copy_u8_l2 copy_long_ge32 per-iter bounds checks (d1000_len258: 5.59M vs 3.96M Ir)"))
    # 6A in stream vs fresh
    s6a = {c: (ab[c]["stream"]["ht_plus_l2_pad_6a_t1"]["Ir"] - ab[c]["stream"]["ht_plus_l2_pad_t1"]["Ir"]) / ab[c]["stream"]["ht_plus_l2_pad_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("6A Direct-After-Death (stream)", "KEEP", f"Ir {min(s6a.values()):+.2f}%..{max(s6a.values()):+.2f}%! tok_B/B down 1.8x-8.0x on cal"))
    f6a_wd = (ab["cg_wd-16"]["fresh"]["ht_w5_full_6a_t1"]["DLmr"] / ab["cg_wd-16"]["fresh"]["ht_w5_full_t1"]["DLmr"])
    items.append(("6A gated OFF (fresh)", "KEEP", f"Confirmed at LL=20 MiB: wd-16 fresh+6A blows up DLmr {f6a_wd:.2f}x & DLmw 1.90x"))
    # direct_c0 in stream
    dc0 = {c: (ab[c]["stream"]["ht_w5_full_t1"]["Ir"] - ab[c]["stream"]["ht_plus_l2_pad_6a_t1"]["Ir"]) / ab[c]["stream"]["ht_plus_l2_pad_6a_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("direct_c0 (stream)", "ADJUST", f"Regresses cg_source-8 Ir {dc0['cg_source-8']:+.2f}% & DLmw +81% (wd-16 {dc0['cg_wd-16']:+.2f}%, binary-8 {dc0['cg_binary-8']:+.2f}%) due to tail_buf allocation/copy"))
    # Split-Direct 2T
    items.append(("Split-Direct 2T (f*=0.61, 6A)", "ADJUST", "f*=0.61 beats f=0.57 (-3.2% Ir, -37% DLmr on wd-16); 6A cuts binary-8 -20.9% Ir & -94% DLmr. FIX duplicate shared_lut() OnceLock (+2.13M Ir wasted ctor in split_direct_2t.rs:232)!"))
    # Decoupled SPSC 2T
    items.append(("decoupled_spsc_2t_16k", "ADJUST", "Lowest DLmw (12.6-13.8K), 678K Ir ctor, but +4.7%..+44.9% more Ir than Split-Direct 2T on compressible cal slices; keep as fallback/diagnostic only"))
    # repaired_finder (dynamic vs stored/multimember strictly separated)
    f_dyn_ratios = {c: ab[c]["finder"]["repaired"]["Ir"] / ab[c]["finder"]["w3"]["Ir"] for c in CAL_SLICES}
    f_st_ratio = pr["finder_w3_1m_stored"]["Ir"] / pr["finder_repaired_1m_stored"]["Ir"]
    items.append(("repaired_finder (dyn_budget=0)", "ADJUST", f"Stored 1M: {f_st_ratio:.1f}x WIN! Normal dynamic cal slices: {min(f_dyn_ratios.values()):.2f}x..{max(f_dyn_ratios.values()):.2f}x SLOWER than W3! Raise dyn_budget_bytes 0 -> 16 KiB"))
    # build_opt_inline
    bo = params["probe_unit_costs"]["build_opt"]
    items.append(("build_opt_inline", "ADJUST", f"Saves {bo['w3_overflow_ir']-bo['inline_overflow_ir']:.0f} Ir/ovf & {bo['w3_nooverflow_ir']-bo['inline_nooverflow_ir']:.0f} Ir/noovf in direct_1t, BUT highthread/tokens_6a/tokens_only still call build_opt->build_slow (10 instantiations!)"))
    # strict data_len guard
    items.append(("strict data_len guard", "KEEP", f"{params['probe_unit_costs']['hdr_bounds_check_ir']:.0f} Ir/member (~0.0001% of 16 MiB stream)"))
    # L983_FIX
    l983 = {c: (ab[c]["stream"]["ht_w5_full_l983_t1"]["Ir"] - ab[c]["stream"]["ht_w5_full_t1"]["Ir"]) / ab[c]["stream"]["ht_w5_full_t1"]["Ir"] * 100 for c in CAL_SLICES}
    items.append(("L983_FIX (kept OFF)", "STOP", f"Regresses Ir {min(l983.values()):+.2f}%..{max(l983.values()):+.2f}% — correctly disabled in d663ffb"))
    # CandidatePools harness overhead
    items.append(("CandidatePools::default()", "ADJUST", f"Allocates all 7 arm pools unconditionally: +{params['constructors']['ctor_candidate_pools']['Ir']:,} Ir, +{ab['cg_wd-16']['none_pools_delta']['DLmw']:,} DLmw per cmd_cg stream call"))

    for name, verdict, note in items:
        print(f"  [{verdict:6s}] {name:32s} | {note}")
    out = [{"mechanism": n, "verdict": v, "note": nt} for n, v, nt in items]
    (DATA / "cp3_cost_audit.json").write_text(json.dumps(out, indent=2) + "\n")
    return {"items": out}


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fit", action="store_true")
    ap.add_argument("--eval", action="store_true")
    ap.add_argument("--project", action="store_true")
    ap.add_argument("--audit", action="store_true")
    args = ap.parse_args()
    if args.fit:
        fit_calibration()
    if args.eval:
        eval_heldout()
    if args.project:
        project_i9()
    if args.audit:
        audit_costs()
    if not (args.fit or args.eval or args.project or args.audit):
        ap.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
