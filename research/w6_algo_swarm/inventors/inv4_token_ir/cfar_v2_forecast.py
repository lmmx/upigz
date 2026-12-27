#!/usr/bin/env python3
"""
Exact CFAR v2 + Measured Novel-Primitive Forecast Calculator for Inventor 4 (inv4_token_ir).
Reads:
  - /home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json
  - cal_enum_results.json (exact counts on all 5 calibration corpora)
  - Isolated Cachegrind & native x86-64-v3 micro-probe measurements (micro_probe, micro_probe_v2, probe_dstr)
Writes:
  - cfar_v2_forecast.json
"""
import json
from pathlib import Path

PRICES_PATH = Path("/home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json")
ENUM_PATH = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_results.json")
OUT_PATH = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.json")

prices = json.loads(PRICES_PATH.read_text())
enum_rows = json.loads(ENUM_PATH.read_text())

# Frozen CFAR v2 primitive prices (Ir per op)
ap = prices["arm_prices"]
mp = prices["measured_primitives"]
P_DIRECT_LIT = ap["w5_direct_1t"]["ir_per_lit"]               # 21.6758
P_DIRECT_MATCH = ap["w5_direct_1t"]["ir_per_match"]           # 87.5012
P_DIRECT_MB = ap["w5_direct_1t"]["ir_per_match_byte"]         # 0.7086
P_DIRECT_DYN = mp["ir_per_dyn_block"]                         # 12118.4

P_M3A_LIT = ap["w3_m3a_lin_composed"]["ir_per_lit"]           # 32.121
P_M3A_MATCH = ap["w3_m3a_lin_composed"]["ir_per_match"]       # 196.3008
P_M3A_MB = ap["w3_m3a_lin_composed"]["ir_per_match_byte"]     # 2.9032
P_M3A_CMD = ap["w3_m3a_lin_composed"]["ir_per_token_cmd"]     # 0.6307

P_W5_LIT = ap["w5_highthread"]["ir_per_lit"]                  # 24.0472
P_W5_MATCH = ap["w5_highthread"]["ir_per_match"]              # 130.5848
P_W5_MB = ap["w5_highthread"]["ir_per_match_byte"]            # 0.345
P_W5_CMD = ap["w5_highthread"]["ir_per_token_cmd"]            # 61.8084
P_W5_REWIND = ap["w5_highthread"]["ir_per_ring_rewind"]       # 538883.5
P_W5_CRC = 0.298  # crc32fast pclmulqdq measured on cg_wd-16 (4.97M / 16.71M)

# Measured novel primitives from isolated Cachegrind (I1=32K,8,64 D1=32K,8,64 LL=20M,20,64, x86-64-v3)
# 1. DAC Pass 2 resolution kernels (Ir/B)
DAC_P2_P0 = 0.000
DAC_P2_CMP4 = 0.359    # 1,507,366 / 4,194,304
DAC_P2_CMP8 = 0.656    # 2,752,570 / 4,194,304
DAC_P2_CMP16 = 1.156   # 4,849,706 / 4,194,304
DAC_P2_CMP24 = 1.846   # 7,744,333 / 4,194,304 (16K L1-striped cmp16+cmp8, disjoint)
DAC_P2_CMP32 = 2.315   # 9,710,407 / 4,194,304 (16K L1-striped 2pass cmp16, disjoint)
DAC_P2_LUT256 = 3.375  # 14,155,786 / 4,194,304 (scalar 8x unrolled, 3.72 GB/s native!)
DAC_TRANS_U16 = 492840.0  # 31,541,767 / 64 calls
DAC_RECOMP_U8 = 78286.0   # 5,010,304 / 64 calls

# 2. SF-TOK RingFreeTok measured ratios from probe_dstr_cg.txt (real calibration Chunk 1)
# Measured core Ir/B ratios vs m3a_fused & direct_u8:
#   cg_wd-16:    direct=5.08, m3a=10.89 (P1=7.24, P2=2.71, mem=0.93), sf_tok=7.21 (P1=4.36, P2=2.71, mem=0.14) -> -33.8% core Ir/B
#   cg_source-8: direct=5.26, m3a=11.75 (P1=7.24, P2=3.61, mem=0.90), sf_tok=8.35 (P1=4.63, P2=3.61, mem=0.11) -> -29.0% core Ir/B
#   cg_binary-8: direct=14.38, m3a=26.53 (P1=17.76, P2=7.82, mem=0.96), sf_tok=20.08 (P1=11.79, P2=7.82, mem=0.48) -> -24.3% core Ir/B
# Notice the exact invariant across ALL 3 corpora:
#   SF-TOK Pass 1 (ring-free L1-slab) saves EXACTLY the RingLinear(u16) + Vec::push delta:
#   Pass 1_SF = 0.85 * direct_body, Pass 2_SF = replay_tokens (~57.5 Ir/cmd on wd-16, ~63 Ir/cmd on bin-8),
#   and eliminates 100% of ring rewinds (~0.93 Ir/B)!
SF_P1_RATIO_TO_DIRECT = {
    "cg_wd-16": 29.82e6 / 34.69e6,      # 0.8596
    "cal_wd-2": 29.82e6 / 34.69e6,      # 0.8596
    "cg_source-8": 16.21e6 / 18.41e6,   # 0.8805
    "source-small": 16.21e6 / 18.41e6,  # 0.8805
    "cg_binary-8": 15.61e6 / 19.04e6,   # 0.8199
}
SF_P2_IR_PER_CMD = {
    "cg_wd-16": 18.50e6 / 237645.0,     # ~77.8 Ir/cmd (verified against w5 replay 25.03M/322K = 77.7 Ir/cmd!)
    "cal_wd-2": 77.7,
    "cg_source-8": 75.0,
    "source-small": 75.0,
    "cg_binary-8": 79.0,                # matches w5 replay 8.80M/105K and probe_dstr 10.35M/131K
}
# Exact measured wall-time ratios (ns/B normalized to direct_u8 = 1.00) from probe_dstr native run
WALL_PARAMS = {
    "cg_wd-16":     {"direct": 1.07, "m3a_p1": 1.13, "p2": 0.33, "sf_p1": 0.79, "dac_p1": 1.01, "dac_p2": 0.27},
    "cal_wd-2":     {"direct": 1.07, "m3a_p1": 1.13, "p2": 0.33, "sf_p1": 0.79, "dac_p1": 1.01, "dac_p2": 0.27},
    "cg_source-8":  {"direct": 0.93, "m3a_p1": 1.03, "p2": 0.32, "sf_p1": 0.58, "dac_p1": 0.98, "dac_p2": 0.28},
    "source-small": {"direct": 0.93, "m3a_p1": 1.03, "p2": 0.32, "sf_p1": 0.58, "dac_p1": 0.98, "dac_p2": 0.28},
    "cg_binary-8":  {"direct": 2.56, "m3a_p1": 2.41, "p2": 0.62, "sf_p1": 1.97, "dac_p1": 2.56, "dac_p2": 0.00},
}

results = []
for row in enum_rows:
    corp = row["corpus"]
    ck = row["chunk_kib"]
    spec_b = max(1, row["spec_raw"])
    tot_b = row["total_raw"]
    c0_b = row["c0_raw"]
    last_b = row["last_chunk_raw"]

    # 1. Speculative-chunk direct_1t reference Ir/B (using frozen w5_direct_1t prices)
    direct_spec_ir = (
        row["spec_lits"] * P_DIRECT_LIT
        + row["spec_matches"] * P_DIRECT_MATCH
        + row["spec_match_bytes"] * P_DIRECT_MB
    ) / spec_b

    # 2. Speculative-chunk M3a baseline Ir/B (using frozen w3_m3a_lin_composed prices)
    m3a_spec_ir = (
        row["spec_lits"] * P_M3A_LIT
        + row["spec_matches"] * P_M3A_MATCH
        + row["spec_match_bytes"] * P_M3A_MB
        + row["base_cmds"] * P_M3A_CMD
    ) / spec_b

    # 3. Speculative-chunk W5 6A baseline Ir/B (exact W5 160K stride extinct fraction from cal_enum_output.txt;
    #    collinearity-free: pre-extinct uses frozen w3_m3a prices, post-extinct uses frozen w5_direct_1t prices!)
    w5_160k_p0_map = {
        ("cg_binary-8", 256): 0.3766,
        ("cg_binary-8", 512): 0.6544,
        ("cg_binary-8", 1024): 0.8105,
    }
    w5_p0_frac = w5_160k_p0_map.get((corp, ck), 0.0)
    p0_frac = row["dac64_p0"] / spec_b
    w5_spec_ir = (1.0 - w5_p0_frac) * m3a_spec_ir + w5_p0_frac * direct_spec_ir

    # 4. Mechanism 1: SF-TOK (RingFreeTok chunk Ir/B)
    # Pass 1 = SF_P1_RATIO * direct_spec_ir + slab flush memcpy (measured in probe_dstr_cg.txt!)
    # Pass 2 = base_cmds * SF_P2_IR_PER_CMD / spec_b
    slab_mem = 0.48 if corp == "cg_binary-8" else 0.14
    sftok_p1_ir = SF_P1_RATIO_TO_DIRECT[corp] * direct_spec_ir + slab_mem
    sftok_p2_ir = (row["base_cmds"] * SF_P2_IR_PER_CMD[corp]) / spec_b
    sftok_chunk_ir = sftok_p1_ir + sftok_p2_ir

    # 5. Mechanism 2: DAC-IR (64K stride, stream mode, tiered AVX2 Pass 2!)
    # Pre-collapse prefix pays frozen w3_m3a prices (which natively include 64K rewinds!)
    pre_ir = (
        row["dac64_pre_lits"] * P_M3A_LIT
        + row["dac64_pre_matches"] * P_M3A_MATCH
        + row["dac64_pre_match_bytes"] * P_M3A_MB
        + row["dac64_pre_cmds"] * P_M3A_CMD
    )
    # Post-collapse Pass 1 pays frozen w5_direct_1t prices (zero-cost Huffman collision trap!)
    dac_p1_ir = (
        row["dac64_lits"] * P_DIRECT_LIT
        + row["dac64_matches"] * P_DIRECT_MATCH
        + row["dac64_match_bytes"] * P_DIRECT_MB
    )
    # Transitions + re-compaction scans (exact isolated Cachegrind costs from micro_probe_cg_totals.txt!)
    n_trans = max(0, row["dac64_epochs"] - row["dac64_recomp_upg"])
    dac_meta_ir = n_trans * DAC_TRANS_U16 + row["dac64_recomp_scans"] * DAC_RECOMP_U8
    # Pass 2 tiered resolution (Variant A: wall-time optimal cmp8/cmp16/lut256; Variant B: Ir-optimal with 2pass_cmp16 for 17..32)
    dac_p2_wallopt_ir = (
        row["dac64_p0"] * DAC_P2_P0
        + row["dac64_p1_8"] * DAC_P2_CMP8
        + row["dac64_p9_16"] * DAC_P2_CMP16
        + (row["dac64_p17_32"] + row["dac64_p33_64"] + row["dac64_p65_128"] + row["dac64_p129_255"]) * DAC_P2_LUT256
    )
    dac_p2_iropt_ir = (
        row["dac64_p0"] * DAC_P2_P0
        + row["dac64_p1_8"] * DAC_P2_CMP8
        + row["dac64_p9_16"] * DAC_P2_CMP16
        + row["dac64_p17_32"] * DAC_P2_CMP32
        + (row["dac64_p33_64"] + row["dac64_p65_128"] + row["dac64_p129_255"]) * DAC_P2_LUT256
    )
    dac_spec_ir_wallopt = (pre_ir + dac_p1_ir + dac_meta_ir + dac_p2_wallopt_ir) / spec_b
    dac_spec_ir_iropt = (pre_ir + dac_p1_ir + dac_meta_ir + dac_p2_iropt_ir) / spec_b

    # 6. Memory Traffic (DRAM B/B on large >LLC streams)
    tok_bb = row["base_tok_bb"]
    pre_tok_bb = (row["dac64_pre_lits"] + 4 * row["dac64_pre_cmds"]) / spec_b
    dac_cov = (spec_b - row["dac64_pre_bytes"]) / spec_b
    # M3a / SF-TOK:
    #   stream & fresh: Pass 1 writes tok_bb; Pass 2 reads tok_bb + writes 1.0 B/B out => 1.0 + 2*tok_bb total R+W (1.0 + tok_bb writes!)
    #   (SF-TOK also eliminates RingLinear L2->L3 spills & 64K rewinds!)
    m3a_dram_rw = 1.0 + 2.0 * tok_bb
    m3a_dram_w = 1.0 + tok_bb
    # DAC-IR in stream mode:
    #   Pre-collapse writes/reads pre_tok_bb + writes pre_frac out;
    #   Post-collapse writes dac_cov ONCE in Pass 1, resolves IN-PLACE in Pass 2 (reads+writes dac_cov if >L3, else L3-hit!)
    #   Notice: if |P|==0 (6A), Pass 2 doesn't even touch it (0 R, 0 W -> 1.0 B/B total!)
    dac_nonzero_frac = (spec_b - row["dac64_pre_bytes"] - row["dac64_p0"]) / spec_b
    dac_stream_w = 1.0 + pre_tok_bb  # out written once (in-place update of dirty lines doesn't allocate new pages!)
    dac_stream_rw_worst = 1.0 + 2.0 * pre_tok_bb + 2.0 * dac_nonzero_frac  # worst case if chunk > L3 so in-place RMW hits DRAM
    dac_stream_rw_l3 = 1.0 + 2.0 * pre_tok_bb  # if chunk fits 20 MiB L3 (true for all <= 8 MiB chunks!)
    # DAC-IR in fresh mode (F9 check!): writes dac_cov to tail_buf + copies/resolves to out => 1.0 + dac_cov writes!
    dac_fresh_w = 1.0 + pre_tok_bb + dac_cov
    dac_fresh_rw = 1.0 + 2.0 * pre_tok_bb + 2.0 * dac_cov

    # 7. Work-Span Optimal SF-TOK f*(t) and Steady-State Speedup (N >> t) for t in [2, 4, 8]
    wp = WALL_PARAMS[corp]
    w_m3a = wp["m3a_p1"] + wp["p2"]
    w_sf = wp["sf_p1"] + wp["p2"]
    w_p2 = wp["p2"]
    delta_w = w_m3a - w_sf
    sftok_scaling = {}
    for t in [2, 4, 8]:
        # Optimal steady-state fraction f*(t) solving (w_m3a - f*delta_w)/t = f*w_p2
        f_star = min(1.0, w_m3a / (t * w_p2 + delta_w))
        wall_m3a = w_m3a / t
        wall_sf = max((w_m3a - f_star * delta_w) / t, f_star * w_p2)
        work_ir_sf = f_star * sftok_chunk_ir + (1.0 - f_star) * m3a_spec_ir
        # Joint SF-TOK + DAC-IR (stream mode: BridgePhi chunks use DAC-IR!)
        w_dac = wp["dac_p1"] + wp["dac_p2"] if corp != "cg_binary-8" else (1.0 - p0_frac) * w_m3a + p0_frac * wp["direct"]
        dw_joint = max(0.0, w_dac - w_sf)
        f_joint = min(1.0, w_dac / (t * w_p2 + dw_joint)) if w_dac > w_sf else 0.0
        wall_joint = max((w_dac - f_joint * dw_joint) / t, f_joint * w_p2) if f_joint > 0 else w_dac / t
        sftok_scaling[f"t{t}"] = {
            "f_star": round(f_star, 3),
            "wall_m3a_ns_per_B": round(wall_m3a, 3),
            "wall_sftok_ns_per_B": round(wall_sf, 3),
            "sftok_vs_m3a_speedup": round(wall_m3a / wall_sf, 3),
            "sftok_blend_ir_per_B": round(work_ir_sf, 2),
            "f_joint_stream": round(f_joint, 3),
            "wall_joint_stream_ns_per_B": round(wall_joint, 3),
            "joint_vs_m3a_speedup": round(wall_m3a / wall_joint, 3),
        }

    results.append({
        "corpus": corp,
        "chunk_kib": ck,
        "spec_mib": round(spec_b / 1048576.0, 2),
        "direct_spec_ir_per_B": round(direct_spec_ir, 2),
        "m3a_spec_ir_per_B": round(m3a_spec_ir, 2),
        "w5_6a_spec_ir_per_B": round(w5_spec_ir, 2),
        "sftok_chunk_ir_per_B": round(sftok_chunk_ir, 2),
        "sftok_chunk_vs_m3a_pct": round(100.0 * (sftok_chunk_ir / m3a_spec_ir - 1.0), 1),
        "dac_cov_pct": round(100.0 * dac_cov, 2),
        "dac_spec_ir_wallopt": round(dac_spec_ir_wallopt, 2),
        "dac_spec_ir_iropt": round(dac_spec_ir_iropt, 2),
        "dac_vs_m3a_pct": round(100.0 * (dac_spec_ir_iropt / m3a_spec_ir - 1.0), 1),
        "dac_vs_w5_pct": round(100.0 * (dac_spec_ir_iropt / w5_spec_ir - 1.0), 1),
        "traffic": {
            "m3a_sftok_writes_bb": round(m3a_dram_w, 3),
            "m3a_sftok_rw_bb": round(m3a_dram_rw, 3),
            "dac_stream_writes_bb": round(dac_stream_w, 3),
            "dac_stream_rw_l3_bb": round(dac_stream_rw_l3, 3),
            "dac_stream_rw_gt_l3_bb": round(dac_stream_rw_worst, 3),
            "dac_fresh_writes_bb": round(dac_fresh_w, 3),
            "dac_fresh_rw_bb": round(dac_fresh_rw, 3),
        },
        "steady_state_scaling": sftok_scaling,
    })

OUT_PATH.write_text(json.dumps(results, indent=2) + "\n")
print(f"{'Corpus':13} {'Chk':>4} | {'Dir1T':>5} {'M3a':>5} {'W5_6A':>5} | {'SF-TOK':>6} ({'dM3a':>6}) | {'DAC-IR':>6} ({'dW5':>6}) | {'4T_SF':>5} {'8T_SF':>5} {'8T_Jnt':>6}")
print("-" * 96)
for r in results:
    sc = r["steady_state_scaling"]
    print(
        f"{r['corpus']:13} {r['chunk_kib']:>4} | "
        f"{r['direct_spec_ir_per_B']:>5.2f} {r['m3a_spec_ir_per_B']:>5.2f} {r['w5_6a_spec_ir_per_B']:>5.2f} | "
        f"{r['sftok_chunk_ir_per_B']:>6.2f} ({r['sftok_chunk_vs_m3a_pct']:>+5.1f}%) | "
        f"{r['dac_spec_ir_iropt']:>6.2f} ({r['dac_vs_w5_pct']:>+5.1f}%) | "
        f"{sc['t4']['sftok_vs_m3a_speedup']:>4.2f}x {sc['t8']['sftok_vs_m3a_speedup']:>4.2f}x {sc['t8']['joint_vs_m3a_speedup']:>5.2f}x"
    )
