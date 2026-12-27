#!/usr/bin/env python3
"""
Constructor-first CFAR v2 price forecast for Mechanism 1 (IBP-Direct) and
Mechanism 2 (DIOP-IBP) on all 5 calibration corpora.

Uses ONLY:
  - Frozen CFAR v2 primitive prices from frozen_primitive_prices_v2.json
  - Exact operation counts from calibration_enum.json
  - Isolated Cachegrind micro-probe measurements from cg_microprobes.txt
"""
import json
import math

PRICES_PATH = "/home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json"
ENUM_PATH = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv2_direct_output/calibration_enum.json"

fp = json.load(open(PRICES_PATH))
rows = json.load(open(ENUM_PATH))

MP = fp["measured_primitives"]
P_DIR = fp["arm_prices"]["w5_direct_1t"]
P_W3 = fp["arm_prices"]["w3_m3a_lin_composed"]
P_W5 = fp["arm_prices"]["w5_highthread"]

# Real Cachegrind-measured prices for novel primitives (from cg_microprobes.txt):
N_TIER8_IR_B = 9_437_372 / (16 * 1024 * 1024)       # 0.5625 Ir/B
N_TIER16_IR_B = 16_777_444 / (16 * 1024 * 1024)     # 1.0000 Ir/B
N_LUT256_IR_B = 53_477_428 / (16 * 1024 * 1024)     # 3.1875 Ir/B
N_DIOP_T8_IR_B = 9_437_436 / (16 * 1024 * 1024)     # 0.5625 Ir/B
N_DIOP_T16_IR_B = 16_253_216 / (16 * 1024 * 1024)   # 0.9688 Ir/B
N_DIOP_L256_IR_B = 56_623_188 / (16 * 1024 * 1024)  # 3.3750 Ir/B
N_CENSUS_IR_ENTRY = 69_926_800 / (200 * 32768)      # 10.67 Ir / u16 entry (measured cg_census)
N_EXT_CHECK_IR = 8_200.0                            # ~8.2K Ir / 32K SIMD OR-reduce (2x 4.1K hibit_extinct_32k)
N_ENCODE_WIN_IR = 34_953_400 / 200                  # 174,767 Ir / 32K window encode (measured cg_census)
N_ALIVE_SCAN_IR = 15_567_400 / 200                  # 77,837 Ir / 32K flat alive scan (measured cg_alive_flat)
N_REMAP_32K_IR = 32768 * 3.19                       # 104,530 Ir / 32K in-place compaction remap
N_CRC32_IR_B = 0.298                                # Measured from CALIBRATION_CG_PROFILE (4.97M / 16.71M)
# Provisional (not yet micro-probed separately, conservative bound from __memcpy_avx_unaligned_erms):
N_MEMMOVE_PC_IR_B = 0.35                            # Conservative provisional bound for DIOP Phase C / spill / bridge copy

# Map observed baselines from frozen_primitive_prices_v2.json
obs_map = {}
for arm in ["w5_direct_1t", "w3_m3a_lin_composed", "w5_highthread"]:
    for r in fp["calibration_in_sample_residuals"][arm]:
        obs_map[(arm, r["corpus"], r["chunk_bytes"])] = r["obs_ir"]

CORPUS_SHORT = {
    "cg_wd-16.json.gz": "cg_wd-16",
    "cg_source-8.tar.gz": "cg_source-8",
    "cg_binary-8.tar.gz": "cg_binary-8",
    "source-small.tar.gz": "source-small",
    "cal_wd-2.json.gz": "cal_wd-2",
}

def forecast_row(r, mode="stream", threads=4):
    raw = r["raw_bytes"]
    n_chunks = r["n_chunks"]
    dyn_blk = r["c0_dyn_blk"] + r["spec_dyn_blk"]
    fix_blk = r["c0_fix_blk"] + r["spec_fix_blk"]

    # 1. Shared block headers + stored+crc
    ir_blocks = dyn_blk * MP["ir_per_dyn_block"] + fix_blk * MP["ir_per_fixed_block"]
    ir_stored = (r["c0_stored"] + r["pa_stored"] + r["pb_stored"] + r["pc_stored"]) * MP["ir_per_stored_plus_crc_byte"]

    # 2. Chunk 0 (direct_1t u8, online CRC-32; in fresh DIOP writes directly into out[0..])
    ir_c0 = (
        r["c0_lits"] * P_DIR["ir_per_lit"]
        + r["c0_matches"] * P_DIR["ir_per_match"]
        + r["c0_match_bytes"] * P_DIR["ir_per_match_byte"]
    )

    # 3. Speculative Phase A (RingLinear u16 + TokenStream Pass 1 + L2 Replay + CRC Pass 2)
    ir_pa = (
        r["pa_lits"] * P_W3["ir_per_lit"]
        + r["pa_matches"] * P_W3["ir_per_match"]
        + r["pa_match_bytes"] * P_W3["ir_per_match_byte"]
        + r["pa_cmds"] * P_W3["ir_per_token_cmd"]
    )
    # Explicit novel census (fast extinction check + early-exit census entries) + window encode
    n_ibp_transitions = max(0, r["pb_segments"] - r["pb_compactions"] - r["pb_realiases"])
    ir_census = (
        r["pa_census_scans"] * N_EXT_CHECK_IR
        + r["pa_census_entries"] * N_CENSUS_IR_ENTRY
        + n_ibp_transitions * N_ENCODE_WIN_IR
    )

    # 4. Speculative Phase B (IBP-Direct u8 Pass 1 + In-Place/DIOP LUT Resolve Pass 2)
    # Pass 1 = body_direct_u8 (identical to direct_1t; CRC deferred to Pass 2 so net CRC cost = 0 delta vs direct_1t)
    ir_pb_p1 = (
        r["pb_lits"] * P_DIR["ir_per_lit"]
        + r["pb_matches"] * P_DIR["ir_per_match"]
        + r["pb_match_bytes"] * P_DIR["ir_per_match_byte"]
    )
    t8 = r["pb_tier8_bytes"]
    t16 = r["pb_tier16_bytes"]
    t256 = r["pb_tier32_bytes"] + r["pb_tier64_bytes"] + r["pb_tier128_bytes"] + r["pb_tier256_bytes"]
    if mode == "stream":
        ir_pb_p2 = t8 * N_TIER8_IR_B + t16 * N_TIER16_IR_B + t256 * N_LUT256_IR_B
    else:
        ir_pb_p2 = t8 * N_DIOP_T8_IR_B + t16 * N_DIOP_T16_IR_B + t256 * N_DIOP_L256_IR_B
    ir_pb_compact = r["pb_compact_scans"] * N_ALIVE_SCAN_IR + r["pb_compactions"] * N_REMAP_32K_IR

    # 5. Speculative Phase C (Extinct 6A Direct u8, online CRC-32; 0 Pass-2 in stream)
    ir_pc_p1 = (
        r["pc_lits"] * P_DIR["ir_per_lit"]
        + r["pc_matches"] * P_DIR["ir_per_match"]
        + r["pc_match_bytes"] * P_DIR["ir_per_match_byte"]
    )

    # 6. DIOP fresh-only shift/spill/bridge copy overhead
    # In fresh DIOP: Phase B bytes ALREADY shift during ir_pb_p2!
    # Phase C bytes (if G_k != U_k) need an in-L3 memmove, plus C0 spill + bridge copies!
    if mode == "fresh":
        ir_diop_extra = (r["pc_bytes"] + r["diop_spill_bytes"] + r["diop_bridge_4t_bytes"]) * N_MEMMOVE_PC_IR_B
    else:
        ir_diop_extra = 0.0

    # 7. Parallel + finder + Phi_k orchestration overhead:
    #    Use EXACT frozen CFAR v2 repaired finder price (67.2062 Ir/scan_byte) + Lut16Nibble::new (2.10M)
    #    + scan_next_member_header (~1.05 Ir/gz_byte) + W5 worker/extra_chunk/call overheads!
    ir_finder = (
        2_097_172.0
        + 1.05 * r["gz_bytes"]
        + r["finder_scan_bytes"] * MP["ir_per_finder_scan_byte_repaired"]
    )
    ir_par = (
        1_414_395.0
        + P_W5["ir_per_spawned_worker"] * max(0, threads - 1)
        + P_W3["ir_per_extra_chunk"] * max(0, n_chunks - 1)
    )

    total_ir = (
        ir_blocks + ir_stored + ir_c0 + ir_pa + ir_census
        + ir_pb_p1 + ir_pb_p2 + ir_pb_compact + ir_pc_p1
        + ir_diop_extra + ir_finder + ir_par
    )

    # Also compute exact counterfactual "W5-no-memset" using THE EXACT SAME pricer (setting PB -> PA!)
    # to guarantee zero bias from model mismatch!
    ir_w5_model_pa_pb = (
        (r["pa_lits"] + r["pb_lits"]) * P_W3["ir_per_lit"]
        + (r["pa_matches"] + r["pb_matches"]) * P_W3["ir_per_match"]
        + (r["pa_match_bytes"] + r["pb_match_bytes"]) * P_W3["ir_per_match_byte"]
        + (r["pa_cmds"] + r["pb_matches"]) * P_W3["ir_per_token_cmd"]
    )
    w5_model_ir_no_ms = ir_blocks + ir_stored + ir_c0 + ir_w5_model_pa_pb + ir_pc_p1 + ir_finder + ir_par

    pa_tok_bytes = r["pa_lits"] + r["pa_stored"] + 4 * r["pa_cmds"]
    stream_total_writes_bb = (r["c0_bytes"] + r["pa_bytes"] + pa_tok_bytes + 2 * r["pb_bytes"] + r["pc_bytes"]) / raw
    stream_dram_cold_dlmw_bb = (raw + pa_tok_bytes) / raw
    fresh_diop_cold_dlmw_bb = (raw + r["diop_spill_bytes"] + r["diop_bridge_4t_bytes"] + pa_tok_bytes) / raw

    return {
        "total_ir": total_ir,
        "ir_per_b": total_ir / raw,
        "w5_model_ir_no_ms": w5_model_ir_no_ms,
        "algo_delta_vs_w5_model_pct": 100.0 * (total_ir / w5_model_ir_no_ms - 1.0),
        "ir_blocks": ir_blocks,
        "ir_c0": ir_c0,
        "ir_pa": ir_pa,
        "ir_census": ir_census,
        "ir_pb_p1": ir_pb_p1,
        "ir_pb_p2": ir_pb_p2,
        "ir_pb_compact": ir_pb_compact,
        "ir_pc_p1": ir_pc_p1,
        "ir_diop_extra": ir_diop_extra,
        "ir_finder_par": ir_finder + ir_par,
        "stream_writes_bb": stream_total_writes_bb,
        "stream_cold_dlmw_bb": stream_dram_cold_dlmw_bb,
        "fresh_diop_cold_dlmw_bb": fresh_diop_cold_dlmw_bb,
    }

print("=== CONSTRUCTOR-FIRST CFAR v2 FORECAST (config = s64k_c512k_bf, t=4) ===\n")
hdr = f"{'Corpus':13s} {'CB':>5s} {'Mode':6s} | {'Dir1T':>6s} {'W3obs':>6s} {'W5obs':>6s} {'W5mod':>6s} | {'IBP/DIOP':>8s} | {'vsW3':>7s} {'vsW5':>7s} {'AlgoΔ':>7s} | {'Gap/1T':>6s} | {'ColdW':>6s}"
print(hdr)
print("-" * len(hdr))

for r in rows:
    if r["config"] != "s64k_c512k_bf":
        continue
    cname = CORPUS_SHORT[r["corpus"]]
    cb = r["chunk_kib"] * 1024
    raw = r["raw_bytes"]
    d1_obs = obs_map.get(("w5_direct_1t", cname, 1048576))
    w3_obs = obs_map.get(("w3_m3a_lin_composed", cname, cb))
    w5_obs = obs_map.get(("w5_highthread", cname, cb))

    for mode in ["stream", "fresh"]:
        fc = forecast_row(r, mode=mode, threads=4)
        w3_adj = (w3_obs - 1.02 * raw) if (w3_obs and mode == "fresh") else w3_obs
        w5_ref = w5_obs if mode == "stream" else w3_adj

        d1_s = f"{d1_obs/raw:6.2f}" if d1_obs else "   -  "
        w3_s = f"{w3_adj/raw:6.2f}" if w3_adj else "   -  "
        w5_s = f"{w5_ref/raw:6.2f}" if w5_ref else "   -  "
        w5m_s = f"{fc['w5_model_ir_no_ms']/raw:6.2f}"
        vs_w3 = f"{100*(fc['total_ir']/w3_adj - 1):+6.1f}%" if w3_adj else "    -  "
        vs_w5 = f"{100*(fc['total_ir']/w5_ref - 1):+6.1f}%" if w5_ref else "    -  "
        algo_d = f"{fc['algo_delta_vs_w5_model_pct']:+6.1f}%"
        gap = f"{fc['total_ir']/d1_obs:5.2f}x" if d1_obs else "   -  "
        cold_w = fc["stream_cold_dlmw_bb"] if mode == "stream" else fc["fresh_diop_cold_dlmw_bb"]

        print(f"{cname:13s} {r['chunk_kib']:4d}K {mode:6s} | {d1_s} {w3_s} {w5_s} {w5m_s} | {fc['ir_per_b']:8.2f} | {vs_w3} {vs_w5} {algo_d} | {gap} | {cold_w:6.3f}")

print("\n=== STAGE-BY-STAGE BREAKDOWN AT 1024 KiB (cg_wd-16, cg_source-8, cg_binary-8) & 128 KiB (small) ===")
for r in rows:
    if r["config"] != "s64k_c512k_bf":
        continue
    cname = CORPUS_SHORT[r["corpus"]]
    if (cname in ("cg_wd-16", "cg_source-8", "cg_binary-8") and r["chunk_kib"] == 1024) or (cname in ("source-small", "cal_wd-2") and r["chunk_kib"] == 128):
        for mode in ["stream", "fresh"]:
            fc = forecast_row(r, mode=mode, threads=4)
            print(f"\n{cname} ({r['chunk_kib']}K, {mode}): TOTAL = {fc['total_ir']/1e6:.2f}M Ir ({fc['ir_per_b']:.2f} Ir/B)")
            print(f"  C0_direct={fc['ir_c0']/1e6:.2f}M | PA(p1+p2)={fc['ir_pa']/1e6:.2f}M | census+enc={fc['ir_census']/1e6:.2f}M | PB_p1={fc['ir_pb_p1']/1e6:.2f}M | PB_p2_lut={fc['ir_pb_p2']/1e6:.2f}M | compact={fc['ir_pb_compact']/1e6:.2f}M | PC_p1={fc['ir_pc_p1']/1e6:.2f}M | DIOP_copy={fc['ir_diop_extra']/1e6:.2f}M | blks={fc['ir_blocks']/1e6:.2f}M | finder+par={fc['ir_finder_par']/1e6:.2f}M")
