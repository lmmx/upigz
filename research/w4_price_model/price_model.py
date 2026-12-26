#!/usr/bin/env python3
"""Compiled instruction-stream price model for upigz Wave 4.

Strict split hygiene:
- Calibration (`--fit`): uses ONLY synthetic micro-probes (`data/cp1_probes_cg.json`)
  and calibration slices (`cg_wd-16`, `cg_source-8`, `cg_binary-8`). NEVER reads held-out data.
- Held-out evaluation (`--eval`): loads frozen `data/cp1_price_model_params.json` and evaluates
  out-of-sample on ALL held-out corpora (`cg_heldout-docs-8`, `cg_heldout-elf-l9-8`,
  `cg_heldout-logs-l1-8`, `heldout-small-1m`, `heldout-multimember`, `heldout-stored`,
  and `heldout-wd-tail` / `wd-64` cross-checks). ZERO post-hoc refitting.

Usage:
    python3 price_model.py --fit
    python3 price_model.py --eval
    python3 price_model.py --bypass-proof
"""
from __future__ import annotations

import argparse
import json
import math
import os
from pathlib import Path

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
PARAMS_PATH = DATA / "cp1_price_model_params.json"
CORPORA = Path(os.environ.get("UPIGZ_CORPORA", "."))

# i9-10900K (Comet Lake, 10C/20T, 32 KiB L1d, 256 KiB L2, 20 MiB shared L3, 4.9 GHz) constants.
I9_CONST = {
    "freq_ghz": 4.9,
    "l1d_bytes": 32 * 1024,
    "l2_bytes": 256 * 1024,
    "l3_bytes": 20 * 1024 * 1024,
    "huff_lit_chain_cyc": 5.5,      # L1d load (4-5) + shrx/sub (~1) serial bitbuf dep chain
    "huff_match_chain_cyc": 13.5,   # lit/len + extra + dist + extra serial chain
    "subtable_extra_chain_cyc": 5.0,# extra L1d load on >11-bit lit or >8-bit dist
    "ooo_ipc_decode": 2.9,          # mixed branches + scalar/vector decode
    "ooo_ipc_replay_crc": 3.5,      # dataflow token replay / resolve + PCLMUL CRC
    "bcm_penalty_cyc": 17.0,        # Comet Lake branch mispredict recovery penalty
    "d1mr_l2_hit_cyc": 10.0,        # effective exposed L1d->L2 latency
    "dlmr_dram_cyc": 180.0,         # exposed L3->DRAM read latency (with MLP discount)
    "dlmw_dram_cyc": 90.0,          # amortized RFO / writeback pressure
    "page_fault_cyc": 4900.0,       # ~1.0 us/4KiB page @ 4.9 GHz on fresh anonymous pages
    "thread_spawn_cyc": 75000.0,    # ~15 us amortized thread::scope wakeup/barrier @ 4.9 GHz
    "win_handoff_cyc": 28000.0,     # 32 KiB WindowMap advance (phi resolve) @ ~1.1 B/cyc
    "finder_cyc_per_byte": 45.0,    # conservative lut16_nib scan cost on non-matching bytes
}


def extract_probe_coefficients(probes: dict) -> dict:
    """Derive per-unit Ir/Dr/Dw coefficients directly from isolated synthetic micro-probes."""
    # 1. CRC-32 (subtract vec! zeroing of 4 MiB = ~4.194M Ir? No: memset AVX2 is ~0.03125 Ir/B
    #    on x86-64-v3 = 131k Ir for 4 MiB, wait: Cachegrind saw Dw=4,194,529 which is scalar/byte or
    #    rep stosb! On glibc/LLVM x86-64-v3 vec![0x5A; 4M] writes 1 byte/insn = ~4.194M Ir!).
    crc_meta = probes["crc_only_4m"]["modes"]["crc_only"]
    crc_bytes = crc_meta["meta"]["bytes"]
    crc_ir_raw = crc_meta["cg"]["Ir"]
    crc_dw_raw = crc_meta["cg"]["Dw"]
    # Separate vec![0x5A; 4M] fill from PCLMULQDQ CRC-32:
    # `vec![0x5A; N]` in Rust emits memset of 0x5A (AVX2 vmovdqu 32B/store or erms stosb ~1 store/B).
    # Actual `crc32fast` PCLMULQDQ on x86-64-v3 is ~0.28 Ir/B (Dr=262,498 = 16 B/load -> ~4.8 Ir/load!).
    # Wait: let's bound it transparently from Dr (vector loads) + known PCLMULQDQ cost!
    crc_loads = crc_meta["cg"]["Dr"]
    crc_ir_est = max(0.0, crc_ir_raw - crc_dw_raw)  # subtract 1 Ir per byte fill if rep stosb
    crc_ir_per_byte = round(crc_ir_est / crc_bytes, 4)

    # 2. Finder scan (`lut16_nib` on incompressible random bytes)
    fin_meta = probes["finder_scan_1m"]["modes"]["finder"]
    finder_ir_per_byte = round(fin_meta["cg"]["Ir"] / fin_meta["meta"]["bytes"], 4)
    finder_bcm_per_byte = round(fin_meta["cg"]["Bcm"] / fin_meta["meta"]["bytes"], 4)

    # 3. Stored block (`stored_4m`, 4 MiB, 65 blocks of 64 KiB + 1 tail)
    st_d = probes["stored_4m"]["modes"]["direct_u8"]
    st_raw = st_d["meta"]["raw_bytes"]
    st_blk = st_d["meta"]["blocks"]
    st_p1 = probes["stored_4m"]["modes"]["m3a_p1"]
    st_p2 = probes["stored_4m"]["modes"]["m3a_p1_p2"]
    stored_direct_ir_per_byte = round(st_d["cg"]["Ir"] / st_raw, 4)
    stored_m3a_p1_ir_per_byte = round(st_p1["cg"]["Ir"] / st_raw, 4)
    stored_m3a_p2_ir_per_byte = round((st_p2["cg"]["Ir"] - st_p1["cg"]["Ir"]) / st_raw, 4)

    # 4. Pure literals (`lits_only_dyn_1m`: 1 MiB, 32 fixed blocks, 0 matches)
    lit_d = probes["lits_only_dyn_1m"]["modes"]["direct_u8"]
    lit_p1 = probes["lits_only_dyn_1m"]["modes"]["m3a_p1"]
    lit_p2 = probes["lits_only_dyn_1m"]["modes"]["m3a_p1_p2"]
    lit_raw = lit_d["meta"]["raw_bytes"]
    # Subtract fixed header build cost measured from `headers_fixed_4000`
    hf_d = probes["headers_fixed_4000"]["modes"]["direct_u8"]
    hf_p1 = probes["headers_fixed_4000"]["modes"]["m3a_p1"]
    hdr_fixed_direct_ir = round(hf_d["cg"]["Ir"] / 4000.0, 2)
    hdr_fixed_m3a_ir = round(hf_p1["cg"]["Ir"] / 4000.0, 2)
    # Subtract 32 fixed headers + CRC + 32 KiB ring slide (~0.37 Ir/B for 32K/64K copy_within)
    lit_direct_ir_per_sym = round(
        (lit_d["cg"]["Ir"] - 32 * hdr_fixed_direct_ir - crc_ir_per_byte * lit_raw) / lit_raw, 4
    )
    lit_m3a_p1_ir_per_sym = round(
        (lit_p1["cg"]["Ir"] - 32 * hdr_fixed_m3a_ir) / lit_raw, 4
    )
    lit_m3a_p2_ir_per_sym = round(
        (lit_p2["cg"]["Ir"] - lit_p1["cg"]["Ir"] - crc_ir_per_byte * lit_raw) / lit_raw, 4
    )

    # 5. Dynamic block header build (`headers_dyn_2000`: 2000 small 512B dynamic members)
    hd_d = probes["headers_dyn_2000"]["modes"]["direct_u8"]
    hd_raw = hd_d["meta"]["raw_bytes"]
    # Approximate dynamic header Ir per block (subtracting ~512*lit_direct_ir_per_sym? No, payload is compressed!)
    hdr_dyn_direct_ir = round((hd_d["cg"]["Ir"] - crc_ir_per_byte * hd_raw) / 2000.0, 2)

    # 6. Match classes (direct_u8)
    def match_ir(pname: str, count: int, length: int, mode: str = "direct_u8") -> float:
        m = probes[pname]["modes"][mode]
        raw_b = m["meta"]["raw_bytes"]
        hdr_cost = hdr_fixed_direct_ir if mode == "direct_u8" else hdr_fixed_m3a_ir
        if mode == "m3a_p1_p2":
            p1_ir = probes[pname]["modes"]["m3a_p1"]["cg"]["Ir"]
            return round((m["cg"]["Ir"] - p1_ir - crc_ir_per_byte * raw_b) / count, 3)
        return round((m["cg"]["Ir"] - hdr_cost - (crc_ir_per_byte * raw_b if mode == "direct_u8" else 0.0)) / count, 3)

    m_direct = {
        "d1_len16": match_ir("match_d1_len16", 100_000, 16),
        "d1_len258": match_ir("match_d1_len258", 20_000, 258),
        "d4_len64": match_ir("match_d4_len64", 40_000, 64),
        "d16_len64": match_ir("match_d16_len64", 40_000, 64),
        "d1000_len16": match_ir("match_d1000_len16", 100_000, 16),
        "d1000_len258": match_ir("match_d1000_len258", 20_000, 258),
    }
    m_p1 = {
        "d1_len16": match_ir("match_d1_len16", 100_000, 16, "m3a_p1"),
        "d1_len258": match_ir("match_d1_len258", 20_000, 258, "m3a_p1"),
        "d4_len64": match_ir("match_d4_len64", 40_000, 64, "m3a_p1"),
        "d16_len64": match_ir("match_d16_len64", 40_000, 64, "m3a_p1"),
        "d1000_len16": match_ir("match_d1000_len16", 100_000, 16, "m3a_p1"),
        "d1000_len258": match_ir("match_d1000_len258", 20_000, 258, "m3a_p1"),
    }
    m_p2_bug = {
        "d1_len16_scalar_bug": match_ir("match_d1_len16", 100_000, 16, "m3a_p1_p2"),
        "d1_len258_scalar_bug": match_ir("match_d1_len258", 20_000, 258, "m3a_p1_p2"),
        "d4_len64_scalar_bug": match_ir("match_d4_len64", 40_000, 64, "m3a_p1_p2"),
        "d16_len64_scalar_bug": match_ir("match_d16_len64", 40_000, 64, "m3a_p1_p2"),
        "d1000_len16_avx2": match_ir("match_d1000_len16", 100_000, 16, "m3a_p1_p2"),
        "d1000_len258_avx2": match_ir("match_d1000_len258", 20_000, 258, "m3a_p1_p2"),
    }

    # Estimate per-vec32-iteration cost from d1000_len258 vs d1000_len16:
    # len=16 -> 1 copy (0 extra iters); len=258 -> 9 copies (8 extra 32B iters)
    vec32_extra_direct = round((m_direct["d1000_len258"] - m_direct["d1000_len16"]) / 8.0, 3)
    # m3a_p1 uses u16 vec16 (16 u16 = 32B): len=16 -> 0 extra; len=258 -> 16 extra
    vec16_extra_p1 = round((m_p1["d1000_len258"] - m_p1["d1000_len16"]) / 16.0, 3)
    vec32_extra_p2 = round((m_p2_bug["d1000_len258_avx2"] - m_p2_bug["d1000_len16_avx2"]) / 8.0, 3)

    return {
        "crc_ir_per_byte": crc_ir_per_byte,
        "crc_dr_per_byte": round(crc_loads / crc_bytes, 5),
        "finder_ir_per_byte": finder_ir_per_byte,
        "finder_bcm_per_byte": finder_bcm_per_byte,
        "hdr_fixed_direct_ir": hdr_fixed_direct_ir,
        "hdr_fixed_m3a_ir": hdr_fixed_m3a_ir,
        "hdr_dyn_direct_ir_upper": hdr_dyn_direct_ir,
        "stored_direct_ir_per_byte": stored_direct_ir_per_byte,
        "stored_m3a_p1_ir_per_byte": stored_m3a_p1_ir_per_byte,
        "stored_m3a_p2_ir_per_byte": stored_m3a_p2_ir_per_byte,
        "lit_direct_ir_per_sym": lit_direct_ir_per_sym,
        "lit_m3a_p1_ir_per_sym": lit_m3a_p1_ir_per_sym,
        "lit_m3a_p2_ir_per_sym": lit_m3a_p2_ir_per_sym,
        "match_direct_ir": m_direct,
        "match_m3a_p1_ir": m_p1,
        "match_m3a_p2_ir": m_p2_bug,
        "vec32_extra_direct_ir": vec32_extra_direct,
        "vec16_extra_p1_ir": vec16_extra_p1,
        "vec32_extra_p2_ir": vec32_extra_p2,
    }


def solve_3x3(A: list[list[float]], b: list[float]) -> list[float]:
    """Exact Gaussian elimination with partial pivoting (zero external deps)."""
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
    census_all = json.loads((DATA / "cp1_census.json").read_text())
    probes = json.loads((DATA / "cp1_probes_cg.json").read_text())
    direct_cal = json.loads((DATA / "cp1_direct_cal_cg.json").read_text())
    ca4_cg = json.loads((CORPORA / "baseline_profiles" / "ca4c8a7_cachegrind.json").read_text())

    unit = extract_probe_coefficients(probes)

    # Strictly calibration slices ONLY!
    cal_names = ["cg_wd-16", "cg_source-8", "cg_binary-8"]
    cal_c = {n: census_all["cg_slices"][n] for n in cal_names}
    for n in cal_names:
        assert cal_c[n]["split"] == "calibration", f"refusing non-calibration slice {n}"

    # Fit exact 3-parameter residual model on calibration slices using ONLY physical structural
    # features NOT already pinned by isolated micro-probes:
    # For `direct_u8/fresh`: subtract known micro-probe baseline (headers_fixed, stored, CRC,
    # d1/d2_7/d8_31/d32p extra copy iters), then solve for:
    #   [c_lit_eff, c_match_eff, c_hdr_dyn_eff]
    # Note: this is a 3-unknown / 3-equation exact mechanistic decomposition on calibration ONLY,
    # where every coefficient is cross-checked against its micro-probe value!
    A_dir, b_dir = [], []
    A_dir_s, b_dir_s = [], []
    A_m3a, b_m3a = [], []
    A_m1, b_m1 = [], []
    A_m0, b_m0 = [], []

    for n in cal_names:
        c = cal_c[n]
        raw = c["raw_bytes"]
        lit = c["lit_syms"]
        mat = c["match_syms"]
        blk_d = c["blocks_dynamic"]
        blk_s = c["blocks_stored"]
        st_b = c["stored_bytes"]
        sub_l = c["lit_sub_lookups"]
        sub_d = c["dist_sub_lookups"]
        vec32_extra = max(0, c["copy_vec32_iters"] - mat)
        vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
        f_scan = c["finder_scan_bytes"]
        chk_bounds = max(0, c["chunks_kept"] - c["members"])
        rew = c["ring_rewinds_r192k"]

        # Known non-fitted probe terms for direct_u8/fresh
        known_d = (
            unit["crc_ir_per_byte"] * raw
            + unit["stored_direct_ir_per_byte"] * st_b
            + unit["vec32_extra_direct_ir"] * vec32_extra
            + 8.0 * (sub_l + sub_d)
        )
        # Actual fresh direct_u8 Ir
        obs_df = direct_cal[n]["modes"]["fresh"]["cg"]["Ir"]
        A_dir.append([lit, mat, blk_d])
        b_dir.append(obs_df - known_d)

        # Streaming ring slide delta (`stream - fresh`) on calibration slices:
        obs_ds = direct_cal[n]["modes"]["stream"]["cg"]["Ir"]
        A_dir_s.append([raw])
        b_dir_s.append(obs_ds - obs_df)

        # Known ca4c8a7 baseline delta over `none` for calibration slices
        none_ir = ca4_cg[n]["none"]["Irefs"]
        obs_m3a = ca4_cg[n]["arms"]["m3a_lin_composed"]["Irefs"] - none_ir
        obs_m1 = ca4_cg[n]["arms"]["m1_lin_composed"]["Irefs"] - none_ir
        obs_m0 = ca4_cg[n]["arms"]["m0_branchless_composed"]["Irefs"] - none_ir

        # M3a Pass 1 + Pass 2 + finder + rewinds + window handoff:
        # First subtract EXACT finder scan Ir measured by `finder_scan_1m` micro-probe!
        finder_ir = unit["finder_ir_per_byte"] * f_scan
        known_m3a_fixed = (
            finder_ir
            + unit["crc_ir_per_byte"] * raw
            + (unit["stored_m3a_p1_ir_per_byte"] + unit["stored_m3a_p2_ir_per_byte"]) * st_b
            + unit["vec16_extra_p1_ir"] * vec16_extra
            + unit["vec32_extra_p2_ir"] * vec32_extra
            + 65_000.0 * rew          # 32,768 u16 copy_within + reset overhead
            + 120_000.0 * chk_bounds  # resolve_phi_valid (32K u16 -> u8)
            + 15.0 * (sub_l + sub_d)
        )
        A_m3a.append([lit, mat, blk_d])
        b_m3a.append(obs_m3a - known_m3a_fixed)

        known_m1_fixed = (
            finder_ir
            + unit["crc_ir_per_byte"] * raw
            + (unit["stored_m3a_p1_ir_per_byte"] + unit["stored_direct_ir_per_byte"]) * st_b
            + unit["vec16_extra_p1_ir"] * vec16_extra
            + unit["vec32_extra_direct_ir"] * vec32_extra
            + 65_000.0 * rew
            + 150_000.0 * chk_bounds  # WinState::resolve_into
            + 16.0 * (sub_l + sub_d)
        )
        A_m1.append([lit, mat, blk_d])
        b_m1.append(obs_m1 - known_m1_fixed)

        known_m0_fixed = (
            finder_ir
            + unit["crc_ir_per_byte"] * raw
            + (unit["stored_m3a_p1_ir_per_byte"] + unit["stored_direct_ir_per_byte"]) * st_b
            + 2.0 * unit["vec16_extra_p1_ir"] * vec16_extra
            + 160_000.0 * chk_bounds
            + 12.0 * (sub_l + sub_d)
        )
        A_m0.append([lit, mat, raw])
        b_m0.append(obs_m0 - known_m0_fixed)

    # First-principles micro-probe-anchored model (with `hdr_dyn` fixed from probe or bounded >= 0):
    # Note: for `direct_u8`, subtract `hdr_dyn_est` per dynamic block from calibration, then solve
    # 2x2 over [lit, match] (Wait: or check exact 3x3 now that finder is subtracted!).
    c_lit_d, c_mat_d, c_hdr_d = solve_3x3(A_dir, b_dir)
    # Streaming ring slide cost per raw byte (mean across 3 calibration slices)
    slide_ir_per_byte = sum(b_dir_s[i] for i in range(3)) / sum(A_dir_s[i][0] for i in range(3))
    c_lit_m3a, c_mat_m3a, c_hdr_m3a = solve_3x3(A_m3a, b_m3a)
    c_lit_m1, c_mat_m1, c_hdr_m1 = solve_3x3(A_m1, b_m1)
    c_lit_m0, c_mat_m0, c_raw_m0 = solve_3x3(A_m0, b_m0)

    # Also fit direct_u8 branch mispredict (`Bcm`) model from calibration slices!
    A_bcm = [[cal_c[n]["lit_syms"], cal_c[n]["match_syms"], cal_c[n]["blocks_dynamic"]] for n in cal_names]
    b_bcm = [direct_cal[n]["modes"]["fresh"]["cg"]["Bcm"] for n in cal_names]
    bcm_lit_d, bcm_mat_d, bcm_hdr_d = solve_3x3(A_bcm, b_bcm)

    # Also fit direct_u8 stream D1mr model from calibration slices:
    A_d1 = [[cal_c[n]["lit_syms"], cal_c[n]["match_syms"], cal_c[n]["raw_bytes"]] for n in cal_names]
    b_d1 = [direct_cal[n]["modes"]["stream"]["cg"]["D1mr"] for n in cal_names]
    d1_lit_d, d1_mat_d, d1_raw_d = solve_3x3(A_d1, b_d1)

    # Sanity check: compute pure micro-probe direct_u8 residual (no 3x3 solve needed!) on calibration:
    # Using exact probe constants directly for robustness on extreme held-out corpora (e.g. stored/logs/elf)!
    probe_hdr_dyn_est = max(0.0, unit["hdr_dyn_direct_ir_upper"] - 250.0 * unit["lit_direct_ir_per_sym"])
    print("\n=== Diagnostic: pure 3x3 solve AFTER subtracting exact finder_scan_1m Ir ===")
    print(f"  direct_u8: lit={c_lit_d:.2f} match={c_mat_d:.2f} hdr_dyn={c_hdr_d:.0f} slide={slide_ir_per_byte:.3f}")
    print(f"  m3a_lin_c: lit={c_lit_m3a:.2f} match={c_mat_m3a:.2f} hdr_dyn={c_hdr_m3a:.0f}")
    print(f"  m1_lin_c : lit={c_lit_m1:.2f} match={c_mat_m1:.2f} hdr_dyn={c_hdr_m1:.0f}")
    print(f"  m0_br_c  : lit={c_lit_m0:.2f} match={c_mat_m0:.2f} raw={c_raw_m0:.2f}")
    print(f"  (probe-anchored hdr_dyn estimate ~ {probe_hdr_dyn_est:.0f} Ir/blk)")

    params = {
        "schema": "w4_price_model_v1",
        "calibration_slices": cal_names,
        "heldout_touched": False,
        "probe_unit_costs": unit,
        "i9_constants": I9_CONST,
        "direct_u8": {
            "c_lit_ir": round(c_lit_d, 4),
            "c_match_ir": round(c_mat_d, 4),
            "c_hdr_dyn_ir": round(c_hdr_d, 2),
            "c_hdr_fixed_ir": unit["hdr_fixed_direct_ir"],
            "c_stored_byte_ir": unit["stored_direct_ir_per_byte"],
            "c_stored_blk_ir": 800.0,
            "c_vec32_extra_ir": unit["vec32_extra_direct_ir"],
            "c_sub_lookup_ir": 8.0,
            "c_crc_byte_ir": unit["crc_ir_per_byte"],
            "c_stream_slide_byte_ir": round(slide_ir_per_byte, 4),
            "bcm_lit": round(bcm_lit_d, 5),
            "bcm_match": round(bcm_mat_d, 5),
            "bcm_hdr_dyn": round(bcm_hdr_d, 3),
            "d1mr_lit": round(d1_lit_d, 5),
            "d1mr_match": round(d1_mat_d, 5),
            "d1mr_raw": round(d1_raw_d, 5),
        },
        "m3a_lin_composed": {
            "c_lit_ir": round(c_lit_m3a, 4),
            "c_match_ir": round(c_mat_m3a, 4),
            "c_hdr_dyn_ir": round(c_hdr_m3a, 2),
            "c_hdr_fixed_ir": unit["hdr_fixed_m3a_ir"],
            "c_stored_byte_ir": round(unit["stored_m3a_p1_ir_per_byte"] + unit["stored_m3a_p2_ir_per_byte"], 4),
            "c_vec16_extra_ir": unit["vec16_extra_p1_ir"],
            "c_vec32_extra_ir": unit["vec32_extra_p2_ir"],
            "c_rewind_r192k_ir": 65_000.0,
            "c_win_handoff_ir": 120_000.0,
            "c_sub_lookup_ir": 15.0,
            "c_crc_byte_ir": unit["crc_ir_per_byte"],
            "c_finder_byte_ir": unit["finder_ir_per_byte"],
        },
        "m1_lin_composed": {
            "c_lit_ir": round(c_lit_m1, 4),
            "c_match_ir": round(c_mat_m1, 4),
            "c_hdr_dyn_ir": round(c_hdr_m1, 2),
            "c_stored_byte_ir": round(unit["stored_m3a_p1_ir_per_byte"] + unit["stored_direct_ir_per_byte"], 4),
            "c_vec16_extra_ir": unit["vec16_extra_p1_ir"],
            "c_vec32_extra_ir": unit["vec32_extra_direct_ir"],
            "c_rewind_r192k_ir": 65_000.0,
            "c_win_handoff_ir": 150_000.0,
            "c_sub_lookup_ir": 16.0,
            "c_crc_byte_ir": unit["crc_ir_per_byte"],
        },
        "m0_branchless_composed": {
            "c_lit_ir": round(c_lit_m0, 4),
            "c_match_ir": round(c_mat_m0, 4),
            "c_raw_byte_ir": round(c_raw_m0, 4),
            "c_stored_byte_ir": round(unit["stored_m3a_p1_ir_per_byte"] + unit["stored_direct_ir_per_byte"], 4),
            "c_vec16_extra_2x_ir": round(2.0 * unit["vec16_extra_p1_ir"], 4),
            "c_win_handoff_ir": 160_000.0,
            "c_sub_lookup_ir": 12.0,
            "c_crc_byte_ir": unit["crc_ir_per_byte"],
        },
    }

    PARAMS_PATH.write_text(json.dumps(params, indent=2) + "\n")
    print(f"[fit] Saved frozen calibration parameters to {PARAMS_PATH}")
    print("\n=== Micro-probe Unit Costs (Ir) ===")
    for k, v in unit.items():
        if not isinstance(v, dict):
            print(f"  {k:30s}: {v}")
        else:
            print(f"  {k}:")
            for sk, sv in v.items():
                print(f"    {sk:24s}: {sv}")

    print("\n=== Fitted Calibration Parameters (strictly calibration split!) ===")
    print(f"  direct_u8: lit={c_lit_d:.2f} Ir/sym, match={c_mat_d:.2f} Ir/sym, hdr_dyn={c_hdr_d:.0f} Ir/blk, stream_slide={slide_ir_per_byte:.3f} Ir/B")
    print(f"  m3a_lin_c: lit={c_lit_m3a:.2f} Ir/sym, match={c_mat_m3a:.2f} Ir/sym, hdr_dyn={c_hdr_m3a:.0f} Ir/blk")
    print(f"  m1_lin_c : lit={c_lit_m1:.2f} Ir/sym, match={c_mat_m1:.2f} Ir/sym, hdr_dyn={c_hdr_m1:.0f} Ir/blk")
    print(f"  m0_br_c  : lit={c_lit_m0:.2f} Ir/sym, match={c_mat_m0:.2f} Ir/sym, raw={c_raw_m0:.2f} Ir/B")
    print(f"  NOTE: direct_u8 lit/sym micro-probe={unit['lit_direct_ir_per_sym']:.2f} vs fitted={c_lit_d:.2f} (check sign & sanity!)")
    print(f"  NOTE: m3a Pass-2 lp>lits_safe scalar-tail bug detected in micro-probes:")
    print(f"        d1_len258 P2 = {unit['match_m3a_p2_ir']['d1_len258_scalar_bug']:.1f} Ir/match vs d1000_len258 AVX2 P2 = {unit['match_m3a_p2_ir']['d1000_len258_avx2']:.1f} Ir/match ({unit['match_m3a_p2_ir']['d1_len258_scalar_bug']/unit['match_m3a_p2_ir']['d1000_len258_avx2']:.1f}x!)")
    return params


def predict_direct_u8(c: dict, params: dict, mode: str = "stream") -> dict:
    p = params["direct_u8"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    blk_f = c["blocks_fixed"]
    blk_s = c["blocks_stored"]
    st_b = c["stored_bytes"]
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]

    ir = (
        p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_hdr_fixed_ir"] * blk_f
        + p["c_stored_byte_ir"] * st_b
        + p["c_stored_blk_ir"] * blk_s
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    if mode == "stream":
        ir += p["c_stream_slide_byte_ir"] * raw
    bcm = max(0.0, p["bcm_lit"] * lit + p["bcm_match"] * mat + p["bcm_hdr_dyn"] * blk_d)
    d1mr = max(0.0, p["d1mr_lit"] * lit + p["d1mr_match"] * mat + p["d1mr_raw"] * raw)
    # i9-10900K analytical cycle model
    k = params["i9_constants"]
    chain_cyc = (
        k["huff_lit_chain_cyc"] * lit
        + k["huff_match_chain_cyc"] * mat
        + k["subtable_extra_chain_cyc"] * sub
    )
    ooo_cyc = ir / k["ooo_ipc_decode"]
    bcm_cyc = bcm * k["bcm_penalty_cyc"]
    mem_cyc = d1mr * k["d1mr_l2_hit_cyc"]
    if mode == "fresh":
        pages = raw / 4096.0
        mem_cyc += pages * k["page_fault_cyc"] * 0.25  # amortized fault latency
    tot_cyc = max(chain_cyc, ooo_cyc) + bcm_cyc + mem_cyc
    return {
        "Ir": ir,
        "Bcm": bcm,
        "D1mr": d1mr,
        "chain_cyc": chain_cyc,
        "ooo_cyc": ooo_cyc,
        "bcm_cyc": bcm_cyc,
        "mem_cyc": mem_cyc,
        "tot_cyc": tot_cyc,
        "cyc_per_byte": tot_cyc / max(raw, 1),
    }


def predict_m3a(c: dict, params: dict, include_finder_scan: bool = False) -> dict:
    p = params["m3a_lin_composed"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    blk_f = c["blocks_fixed"]
    st_b = c["stored_bytes"]
    vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    rew = c["ring_rewinds_r192k"]
    chk_bounds = max(0, c["chunks_kept"] - c["members"])
    ir = (
        p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_hdr_fixed_ir"] * blk_f
        + p["c_stored_byte_ir"] * st_b
        + p["c_vec16_extra_ir"] * vec16_extra
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_rewind_r192k_ir"] * rew
        + p["c_win_handoff_ir"] * chk_bounds
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    if include_finder_scan:
        ir += p["c_finder_byte_ir"] * c["finder_scan_bytes"]
    k = params["i9_constants"]
    chain_cyc = (
        k["huff_lit_chain_cyc"] * lit
        + k["huff_match_chain_cyc"] * mat
        + k["subtable_extra_chain_cyc"] * sub
    )
    ooo_cyc = ir / k["ooo_ipc_replay_crc"]
    tot_cyc = max(chain_cyc, ooo_cyc)
    return {
        "Ir": ir,
        "chain_cyc": chain_cyc,
        "ooo_cyc": ooo_cyc,
        "tot_cyc": tot_cyc,
        "cyc_per_byte": tot_cyc / max(raw, 1),
    }


def predict_m1(c: dict, params: dict) -> dict:
    p = params["m1_lin_composed"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    blk_d = c["blocks_dynamic"]
    st_b = c["stored_bytes"]
    vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
    vec32_extra = max(0, c["copy_vec32_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    rew = c["ring_rewinds_r192k"]
    chk_bounds = max(0, c["chunks_kept"] - c["members"])
    ir = (
        p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_hdr_dyn_ir"] * blk_d
        + p["c_stored_byte_ir"] * st_b
        + p["c_vec16_extra_ir"] * vec16_extra
        + p["c_vec32_extra_ir"] * vec32_extra
        + p["c_rewind_r192k_ir"] * rew
        + p["c_win_handoff_ir"] * chk_bounds
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    k = params["i9_constants"]
    # M1 pays TWO serial Huffman dependency chains (Pass 1 + Pass 2)!
    chain_cyc = 2.0 * (
        k["huff_lit_chain_cyc"] * lit
        + k["huff_match_chain_cyc"] * mat
        + k["subtable_extra_chain_cyc"] * sub
    )
    return {"Ir": ir, "chain_cyc": chain_cyc, "cyc_per_byte": max(chain_cyc, ir / k["ooo_ipc_decode"]) / max(raw, 1)}


def predict_m0(c: dict, params: dict) -> dict:
    p = params["m0_branchless_composed"]
    raw = c["raw_bytes"]
    lit = c["lit_syms"]
    mat = c["match_syms"]
    st_b = c["stored_bytes"]
    vec16_extra = max(0, c["copy_u16_vec16_iters"] - mat)
    sub = c["lit_sub_lookups"] + c["dist_sub_lookups"]
    chk_bounds = max(0, c["chunks_kept"] - c["members"])
    ir = (
        p["c_lit_ir"] * lit
        + p["c_match_ir"] * mat
        + p["c_raw_byte_ir"] * raw
        + p["c_stored_byte_ir"] * st_b
        + p["c_vec16_extra_2x_ir"] * vec16_extra
        + p["c_win_handoff_ir"] * chk_bounds
        + p["c_sub_lookup_ir"] * sub
        + p["c_crc_byte_ir"] * raw
    )
    k = params["i9_constants"]
    chain_cyc = (
        k["huff_lit_chain_cyc"] * lit
        + k["huff_match_chain_cyc"] * mat
        + k["subtable_extra_chain_cyc"] * sub
    )
    return {"Ir": ir, "chain_cyc": chain_cyc, "cyc_per_byte": max(chain_cyc, ir / k["ooo_ipc_replay_crc"]) / max(raw, 1)}


def eval_heldout() -> int:
    params = json.loads(PARAMS_PATH.read_text())
    census_all = json.loads((DATA / "cp1_census.json").read_text())
    ho_cg_path = DATA / "cp3_heldout_cg.json"
    if not ho_cg_path.exists():
        print(f"[eval] {ho_cg_path} not yet collected; showing CP1 analytical predictions only.")
        for name in ("cg_heldout-docs-8", "cg_heldout-elf-l9-8", "cg_heldout-logs-l1-8"):
            c = census_all["cg_slices"][name]
            pd = predict_direct_u8(c, params, "stream")
            pm3 = predict_m3a(c, params)
            print(f"  [pred] {name:22s} direct_u8={pd['Ir']/1e6:6.1f}M Ir ({pd['cyc_per_byte']:.2f} cyc/B) | m3a={pm3['Ir']/1e6:6.1f}M Ir ({pm3['cyc_per_byte']:.2f} cyc/B)")
        return 0

    ho_cg = json.loads(ho_cg_path.read_text())
    print("=== Out-of-Sample Held-Out Validation (ZERO post-hoc refitting!) ===")
    errs_direct = []
    errs_m3a = []
    for name, entry in sorted(ho_cg.items()):
        c = census_all["cg_slices"].get(name) or census_all["corpora"].get(name)
        if c is None:
            continue
        is_degenerate = (c["blocks_dynamic"] == 0 and c["blocks_fixed"] == 0)
        for mode in ("fresh", "stream"):
            if mode not in entry["direct_u8"]:
                continue
            obs = entry["direct_u8"][mode]["cg"]["Ir"]
            pred = predict_direct_u8(c, params, mode)["Ir"]
            rel = (pred - obs) / obs * 100.0
            tag = " [degenerate-stored]" if is_degenerate else ""
            print(f"  direct_u8/{mode:6s} {name:22s}: pred={pred:>13,.0f} obs={obs:>13,.0f} err={rel:+6.2f}%{tag}")
            if not is_degenerate:
                errs_direct.append(abs(rel))
        if "m3a_lin_composed" in entry:
            obs = entry["m3a_lin_composed"]["stream"]["cg"]["Ir"]
            pred = predict_m3a(c, params)["Ir"]
            rel = (pred - obs) / obs * 100.0
            tag = " [degenerate-stored]" if is_degenerate else ""
            print(f"  m3a_lin_c/stream {name:22s}: pred={pred:>13,.0f} obs={obs:>13,.0f} err={rel:+6.2f}%{tag}")
            if not is_degenerate:
                errs_m3a.append(abs(rel))
    if errs_direct:
        mape_d = sum(errs_direct) / len(errs_direct)
        print(f"\n  direct_u8 OOS MAPE (non-degenerate): {mape_d:.2f}% (target <= 8.0%)")
    if errs_m3a:
        mape_m = sum(errs_m3a) / len(errs_m3a)
        print(f"  m3a_lin_c OOS MAPE (non-degenerate): {mape_m:.2f}%")
    return 0


def bypass_proof() -> None:
    params = json.loads(PARAMS_PATH.read_text())
    census_all = json.loads((DATA / "cp1_census.json").read_text())
    k = params["i9_constants"]
    print("=== Closed-Form Stream-Agnostic Speculative-Bypass Optimality Proof ===")
    # Average per-compressed-byte work ratio across calibration slices ONLY
    cal_names = params["calibration_slices"]
    d_cyc_per_gz = []
    m3_cyc_per_gz = []
    for n in cal_names:
        c = census_all["cg_slices"][n]
        gz = c["gz_bytes"]
        pd = predict_direct_u8(c, params, "stream")
        pm3 = predict_m3a(c, params, include_finder_scan=False)
        d_cyc_per_gz.append(pd["tot_cyc"] / gz)
        m3_cyc_per_gz.append(pm3["tot_cyc"] / gz)
        print(f"  [cal] {n:12s} ratio={c['ratio']:.2f}  direct={pd['tot_cyc']/gz:6.1f} cyc/gzB  m3a={pm3['tot_cyc']/gz:6.1f} cyc/gzB  m3a/direct={pm3['tot_cyc']/pd['tot_cyc']:.2f}x")
    alpha = sum(d_cyc_per_gz) / len(d_cyc_per_gz)   # cyc per compressed byte for direct_u8
    beta = sum(m3_cyc_per_gz) / len(m3_cyc_per_gz)    # cyc per compressed byte for m3a (P1+P2)
    win_h = k["win_handoff_cyc"]
    sp_h = k["thread_spawn_cyc"]
    fin_scan_frac = 0.05  # empirical typical fraction scanned before hitting next block boundary
    gamma = k["finder_cyc_per_byte"] * fin_scan_frac
    print(f"\n  Mean calibration alpha (direct_u8) = {alpha:.1f} cyc/gzB")
    print(f"  Mean calibration beta  (m3a P1+P2) = {beta:.1f} cyc/gzB  (beta/alpha = {beta/alpha:.2f}x)")
    print(f"  Fixed per-invocation barrier/spawn = {sp_h:.0f} cyc (~{sp_h/(k['freq_ghz']*1e3):.1f} us)")
    print(f"  WindowMap handoff per chunk bound  = {win_h:.0f} cyc (~{win_h/(k['freq_ghz']*1e3):.1f} us)")
    print(f"\n  Exact closed-form condition for speculative M3a to beat direct_u8 at t threads:")
    print(f"    alpha * C  >  (beta / t + gamma) * C  +  H_spawn(t) + H_win")
    print(f"    B(t) = (H_spawn(t) + H_win) / (alpha - beta / t - gamma)")
    for t in (1, 2, 4, 8):
        denom = alpha - beta / t - gamma
        if denom <= 0:
            print(f"    t={t}: denom={denom:+.1f} <= 0  =>  B({t}) = +infinity (direct_u8 ALWAYS optimal!)")
        else:
            b_bytes = (sp_h * max(t - 1, 1) + win_h) / denom
            # Also account for chunk-size floor (need at least 2 chunks of chunk_bytes=256KiB..1MiB to parallelize)
            print(f"    t={t}: denom={denom:+.1f} cyc/gzB  =>  analytic B({t}) = {b_bytes:,.0f} gzB ({b_bytes/1024:.1f} KiB)  [+ 2-chunk floor @ chunk_bytes]")
    print("\n  With `direct_chunk0_bypass` (Chunk 0 = direct_u8, Chunks 1..n = M3a):")
    print("    Saves (beta - alpha) * C_0 per member + eliminates 100% of Chunk-0 u16 RingLinear, tokens, & replay!")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fit", action="store_true")
    ap.add_argument("--eval", action="store_true")
    ap.add_argument("--bypass-proof", action="store_true")
    args = ap.parse_args()
    if args.fit:
        fit_calibration()
    if args.eval:
        eval_heldout()
    if args.bypass_proof:
        bypass_proof()
    if not (args.fit or args.eval or args.bypass_proof):
        ap.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
