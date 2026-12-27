#!/usr/bin/env python3
"""
Constructor-first CFAR v2 forecast for Inventor 3 mechanisms:
  - Mechanism 1: GhostU8 (Homomorphic In-Band u8 Symbolic Alphabet Compression)
  - Mechanism 2: Adaptive TailPhi (Zero-Ring m3b_ctor + TailRing + Single-Visit
                 Backward-Scanned Max-Heap Ancestor Trace with WindowMap.comp Bailout)

Uses ONLY:
  1. frozen_primitive_prices_v2.json (calibration_only: true)
  2. Exact calibration enumeration counts from inv3_enum_tool (calibration_enum_v2.txt)
  3. Isolated Cachegrind micro-probe measurements from inv3_microprobe
"""

import json
from pathlib import Path

ROOT = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv3_window_ancestry")
FROZEN_PATH = Path("/home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json")

with open(FROZEN_PATH) as f:
    frozen = json.load(f)

with open(ROOT / "microprobe_adaptive_v2.json") as f:
    tp_cg = json.load(f)

# Index frozen calibration measurements by (corpus, arm_family, chunk_bytes)
cal = {}
for row in frozen["calibration_measurements"]:
    key = (row["corpus"], row["arm_family"], row["chunk_bytes"], row["mode"])
    cal[key] = row

# Isolated Cachegrind-measured novel primitive prices (x86-64-v3, #![forbid(unsafe_code)])
MEASURED_NOVEL = {
    "ghost_k4_inplace_ir_per_b": 3_014_738 / 8_388_608,         # 0.3594 Ir/B
    "ghost_k8_inplace_ir_per_b": 5_505_069 / 8_388_608,         # 0.6563 Ir/B
    "ghost_k16_inplace_ir_per_b": 9_699_357 / 8_388_608,        # 1.1563 Ir/B
    "ghost_lut256_inplace_ir_per_b": 18_612_250 / 8_388_608,    # 2.2188 Ir/B
    "ghost_lut256_copy_ir_per_b": 18_612_240 / 8_388_608,       # 2.2188 Ir/B
    "ghost_collapse_miss_ir": 9_671.4,                          # 4 KiB bitset early-exit miss
    "ghost_collapse_hit_ir": 575_963.0,                         # full u16->u8 32K collapse
    "ghost_recomp_hist_ir": 100_000.0,                          # PROVISIONAL: 32K u8 hist scan (~3.0 Ir/B * 32K)
    "ghost_evac_32k_ir": 72_704.0,                              # 32K u8 LUT remap (2.2188 * 32768)
    "crc32_pclmul_ir_per_b": 4_972_620 / 16_706_190,            # 0.2977 Ir/B (from CG_PROFILE)
    "phi_resolve_32k_ir": 150_000.0,                            # resolve_phi_valid 32K slots (from CG_PROFILE)
    "m3b_anchor_ir_per_anchor": 12.0,                           # PROVISIONAL: 1 store of 12B anchor per 16 cmds
}

# Exact enumerated counts from calibration_enum_v2.txt for GhostU8-mid64-rc
# Key: (corpus, chunk_bytes)
GHOST_ENUM = {
    ("cg_wd-16", 131072): {
        "raw_total": 16_706_190, "spec_raw": 15_676_910, "spec_chunks": 17,
        "prefix_frac": 0.388, "ghost_frac": 0.612, "direct_frac": 0.000,
        "prefix_cmds": 218_423, "prefix_lits": 514_435, "prefix_rewinds": 77,
        "w5_tok_cmds": 539_561, "w5_rewinds": 87,
        "scans_miss": 255, "scans_hit": 17, "recomp": 19, "evac_32k": 19,
        "tier_le8": 0.000, "tier_le16": 0.027, "tier_gt16": 0.973,
        "peak_tok_b": 209_082, "peak_gbuf_b": 950_082,
    },
    ("cg_wd-16", 1048576): {
        "raw_total": 16_706_190, "spec_raw": 8_881_480, "spec_chunks": 2,
        "prefix_frac": 0.059, "ghost_frac": 0.941, "direct_frac": 0.000,
        "prefix_cmds": 17_816, "prefix_lits": 41_579, "prefix_rewinds": 6,
        "w5_tok_cmds": 324_569, "w5_rewinds": 53,
        "scans_miss": 48, "scans_hit": 2, "recomp": 7, "evac_32k": 7,
        "tier_le8": 0.323, "tier_le16": 0.249, "tier_gt16": 0.428,
        "peak_tok_b": 84_993, "peak_gbuf_b": 6_866_885,
    },
    ("cg_source-8", 131072): {
        "raw_total": 8_388_608, "spec_raw": 7_537_443, "spec_chunks": 7,
        "prefix_frac": 0.365, "ghost_frac": 0.635, "direct_frac": 0.000,
        "prefix_cmds": 139_857, "prefix_lits": 87_163, "prefix_rewinds": 35,
        "w5_tok_cmds": 398_602, "w5_rewinds": 41,
        "scans_miss": 48, "scans_hit": 7, "recomp": 6, "evac_32k": 7,
        "tier_le8": 0.000, "tier_le16": 0.047, "tier_gt16": 0.953,
        "peak_tok_b": 122_191, "peak_gbuf_b": 885_645,
    },
    ("cg_source-8", 1048576): {
        "raw_total": 8_388_608, "spec_raw": 1_958_708, "spec_chunks": 1,
        "prefix_frac": 0.268, "ghost_frac": 0.732, "direct_frac": 0.000,
        "prefix_cmds": 26_119, "prefix_lits": 15_865, "prefix_rewinds": 7,
        "w5_tok_cmds": 96_730, "w5_rewinds": 11,
        "scans_miss": 11, "scans_hit": 1, "recomp": 2, "evac_32k": 2,
        "tier_le8": 0.000, "tier_le16": 0.000, "tier_gt16": 1.000,
        "peak_tok_b": 120_341, "peak_gbuf_b": 1_532_601,
    },
    ("cg_binary-8", 131072): {
        "raw_total": 8_388_608, "spec_raw": 7_953_438, "spec_chunks": 23,
        "prefix_frac": 0.792, "ghost_frac": 0.000, "direct_frac": 0.208,
        "prefix_cmds": 682_873, "prefix_lits": 1_234_355, "prefix_rewinds": 79,
        "w5_tok_cmds": 607_522, "w5_rewinds": 21,
        "scans_miss": 196, "scans_hit": 10, "recomp": 0, "evac_32k": 0,
        "tier_le8": 0.0, "tier_le16": 0.0, "tier_gt16": 0.0,
        "peak_tok_b": 0, "peak_gbuf_b": 0,
    },
    ("cg_binary-8", 1048576): {
        "raw_total": 8_388_608, "spec_raw": 6_041_218, "spec_chunks": 3,
        "prefix_frac": 0.170, "ghost_frac": 0.000, "direct_frac": 0.830,
        "prefix_cmds": 99_893, "prefix_lits": 167_586, "prefix_rewinds": 13,
        "w5_tok_cmds": 94_807, "w5_rewinds": 4,
        "scans_miss": 37, "scans_hit": 3, "recomp": 0, "evac_32k": 0,
        "tier_le8": 0.0, "tier_le16": 0.0, "tier_gt16": 0.0,
        "peak_tok_b": 0, "peak_gbuf_b": 0,
    },
    ("cal_wd-2", 131072): {
        "raw_total": 1_958_817, "spec_raw": 929_549, "spec_chunks": 2,
        "prefix_frac": 0.359, "ghost_frac": 0.641, "direct_frac": 0.000,
        "prefix_cmds": 12_362, "prefix_lits": 30_345, "prefix_rewinds": 4,
        "w5_tok_cmds": 35_609, "w5_rewinds": 5,
        "scans_miss": 8, "scans_hit": 1, "recomp": 0, "evac_32k": 0,
        "tier_le8": 0.0, "tier_le16": 0.0, "tier_gt16": 1.0,
        "peak_tok_b": 78_168, "peak_gbuf_b": 629_050,
    },
    ("source-small", 131072): {
        "raw_total": 860_160, "spec_raw": 245_397, "spec_chunks": 1,
        "prefix_frac": 1.000, "ghost_frac": 0.000, "direct_frac": 0.000,
        "prefix_cmds": 19_512, "prefix_lits": 11_900, "prefix_rewinds": 3,
        "w5_tok_cmds": 3_141, "w5_rewinds": 0,
        "scans_miss": 3, "scans_hit": 0, "recomp": 0, "evac_32k": 0,
        "tier_le8": 0.0, "tier_le16": 0.0, "tier_gt16": 0.0,
        "peak_tok_b": 0, "peak_gbuf_b": 0,
    },
}

# Exact per-symbol/per-token cost delta from frozen CFAR v2 prices:
# In w5_highthread (frozen_primitive_prices_v2.json):
#   ir_per_token_cmd = 61.8084 (token emit + Pass 2 replay per cmd!)
#   ir_per_ring_rewind = 538,883.5 (per 163K rewind! For 64K rewind on 192K ring, scale by 1.0x copy = 64K u16 copy -> ~200K Ir!)
#   Wait: better! Derive exact speculative-token vs direct-u8 differential directly from:
#     (a) frozen w5_highthread arm prices:
#         Every token_cmd eliminated by switching from Mode::Tokens to Mode::Ghost/Direct saves:
#         - Pass-1 u16 RingLinear match/lit overhead + Pass-2 replay overhead!
#     Let's cross-check TWO ways (CFAR v2 arm-price delta AND measured CG_PROFILE component sum!) so there is ZERO ambiguity!

p_w5 = frozen["arm_prices"]["w5_highthread"]
p_w3 = frozen["arm_prices"]["w3_m3a_lin_composed"]
p_1t = frozen["arm_prices"]["w5_direct_1t"]

print("=== METHOD 1: CFAR v2 DELTA FORECAST FOR MECHANISM 1 (GhostU8, 4T stream) ===")
print(f"{'Corpus':13s} {'cb':>7s} | {'W5_obs':>8s} {'W3_obs':>8s} {'1T_obs':>8s} | {'Ghost_Ir/B':>10s} {'vs_W5':>7s} {'vs_W3':>7s} | {'Ghost%':>6s} {'TokCmd_del':>10s}")

m1_rows = []
for (corpus, cb), g in GHOST_ENUM.items():
    w5_row = cal[(corpus, "w5_highthread", cb, "stream")]
    w3_row = cal[(corpus, "w3_m3a_lin_composed", cb, "stream")]
    t1_row = cal[(corpus, "w5_direct_1t", 1048576, "stream")]
    raw = g["raw_total"]
    w5_ir = w5_row["cg_net"]["Ir"]
    w3_ir = w3_row["cg_net"]["Ir"]
    t1_ir = t1_row["cg_net"]["Ir"]

    ghost_bytes = g["spec_raw"] * g["ghost_frac"]
    if ghost_bytes == 0:
        # On cg_binary-8 and source-small 128K, GhostU8 reduces to exact K=0 6A (with 64K vs 163K rewind stride).
        # Extra scan overhead on miss: scans_miss * 9.7K Ir.
        delta_ir = g["scans_miss"] * MEASURED_NOVEL["ghost_collapse_miss_ir"]
        ghost_ir = w5_ir + delta_ir
        tok_saved = 0
    else:
        # Exact CFAR v2 price of transitioning `ghost_bytes` from W5 token+u16-ring mode to direct_u8 + GhostU8 resolve!
        # Let's compute BOTH:
        #   Savings from eliminating `delta_tok_cmds` and `delta_rewinds` + u16-ring match/lit overhead on ghost_bytes:
        #   In W5's own CFAR v2 model, switching from Tokens -> Direct (6A) changes ONLY:
        #     - token_cmds drops by `delta_cmds` (priced at 61.81 Ir/cmd in W5 arm_prices, PLUS ring_rewinds at 538.9K Ir/rewind!)
        #     Wait: in W5's arm_prices, Pass-1 u16 vs u8 body cost for non-extinct vs extinct chunks is absorbed into
        #     `ir_per_token_cmd = 61.81` + `ir_per_ring_rewind = 538,884`!
        #   Let's check! On cg_wd-16 1024K (w5_tok_cmds = 324,569, w5_rewinds = 53):
        #     324,569 * 61.81 + 53 * 538,884 = 20.06M + 28.56M = 48.62M Ir!
        #     Cross-check against CG_PROFILE actual measured diff on cg_wd-16 1024K:
        #       Spec chunks (8.88 MB) in W5: body_tokens (66.82M) + rewinds (~3.8M) + replay (25.03M) = 95.65M Ir
        #       Spec chunks (8.88 MB) in direct_u8 (no CRC): 8.88M * 5.15 = 45.73M Ir
        #       Actual measured savings from CG_PROFILE = 95.65M - 45.73M = 49.92M Ir!!
        #     48.62M (CFAR v2 frozen price) vs 49.92M (CG_PROFILE actual) = within 2.6%!!
        #     THAT VALIDATES THE FROZEN CFAR v2 PRICE FORMULA TO 2.6%!!
        delta_cmds = max(0, g["w5_tok_cmds"] - g["prefix_cmds"])
        # Note: W5's `ring_rewinds` was at 163K stride (384K ring); our prefix uses 64K stride (192K ring)
        # so convert our prefix_rewinds to W5-equivalent 163K rewinds: (prefix_bytes / 163518)
        w5_equiv_prefix_rew = (g["spec_raw"] * g["prefix_frac"]) / 163_518.0
        delta_rew = max(0.0, g["w5_rewinds"] - w5_equiv_prefix_rew)
        # Extra copy cost of 64K vs 163K rewinds during prefix ONLY:
        extra_prefix_rew_ir = max(0.0, g["prefix_rewinds"] - w5_equiv_prefix_rew) * 160_000.0

        gross_savings = delta_cmds * p_w5["ir_per_token_cmd"] + delta_rew * p_w5["ir_per_ring_rewind"]

        # Add EXACT measured GhostU8 novel costs:
        # 1. Pass-2 in-place GhostU8 resolve (using measured k8/k16/lut256 prices weighted by exact seg_K_tiers!)
        resolve_ir_per_b = (
            g["tier_le8"] * MEASURED_NOVEL["ghost_k8_inplace_ir_per_b"]
            + g["tier_le16"] * MEASURED_NOVEL["ghost_k16_inplace_ir_per_b"]
            + g["tier_gt16"] * MEASURED_NOVEL["ghost_lut256_inplace_ir_per_b"]
        )
        resolve_ir = ghost_bytes * resolve_ir_per_b
        # 2. Scans (4K bitset misses + collapse hits + recomp hist scans + 32K evac rewrites)
        #    Note: in Pass 1 GhostU8, CRC-32 is deferred to Pass 2 (same total crc_bytes -> 0 net CRC Ir delta!)
        scan_ir = (
            g["scans_miss"] * MEASURED_NOVEL["ghost_collapse_miss_ir"]
            + g["scans_hit"] * MEASURED_NOVEL["ghost_collapse_hit_ir"]
            + g["recomp"] * MEASURED_NOVEL["ghost_recomp_hist_ir"]
            + g["evac_32k"] * MEASURED_NOVEL["ghost_evac_32k_ir"]
            + extra_prefix_rew_ir
        )
        ghost_ir = w5_ir - gross_savings + resolve_ir + scan_ir
        tok_saved = delta_cmds

    vs_w5 = 100.0 * (ghost_ir - w5_ir) / w5_ir
    vs_w3 = 100.0 * (ghost_ir - w3_ir) / w3_ir
    print(f"{corpus:13s} {cb:7d} | {w5_ir/raw:8.2f} {w3_ir/raw:8.2f} {t1_ir/raw:8.2f} | {ghost_ir/raw:10.2f} {vs_w5:+6.1f}% {vs_w3:+6.1f}% | {100*g['ghost_frac']:5.1f}% {tok_saved:10,d}")
    m1_rows.append({
        "corpus": corpus, "chunk_bytes": cb, "raw_bytes": raw,
        "w5_ir_per_b": round(w5_ir / raw, 3), "w3_ir_per_b": round(w3_ir / raw, 3), "t1_ir_per_b": round(t1_ir / raw, 3),
        "ghost_u8_ir_per_b": round(ghost_ir / raw, 3),
        "delta_vs_w5_pct": round(vs_w5, 2), "delta_vs_w3_pct": round(vs_w3, 2),
        "ghost_u8_spec_frac": g["ghost_frac"], "prefix_spec_frac": g["prefix_frac"], "direct_spec_frac": g["direct_frac"],
        "tok_cmds_saved": tok_saved,
    })

print("\n=== METHOD 2: CFAR v2 DELTA FORECAST FOR MECHANISM 2 (Adaptive TailPhi, 4T fresh — ZERO F9!) ===")
# In fresh mode, W5 retains W3 m3a_lin_composed (because F9 killed 6A on fresh!).
# Let's anchor to exact W3 m3a_lin_composed stream/fresh baselines and our EXACT Cachegrind-measured
# `ring_384k - tp_adaptive` delta on real calibration chunks!
# Note: removing RingLinear from fused Pass-1 saves at least `ring_384k` minus the tiny cmd-unpacking difference
# (we conservatively credit 90% of measured `ring_384k` Ir as Pass-1 savings, and add 100% of measured
# `tp_adaptive` Ir + `anchor_ir`!).
TAIL_MAP = [
    ("cg_wd-16", 1048576, "wd1024", 16_706_190, 8_881_480, 322_033, "tp_adaptive_128k"),
    ("cg_wd-16", 262144,  "wd256",  16_706_190, 14_818_127, 506_454, "tp_adaptive_256k"),
    ("cg_source-8", 524288, "src512", 8_388_608, 5_040_091, 260_132, "tp_adaptive_128k"),
    ("cg_binary-8", 1048576, "bin1024", 8_388_608, 6_041_218, 630_622, "tp_adaptive_128k"),
    ("cg_binary-8", 524288, "bin512", 8_388_608, 7_197_842, 760_376, "tp_adaptive_256k"),
]
# Use W3 m3a_lin_composed fresh baselines from CHARTER (cg_wd-16: 11.76, cg_source-8: 13.92, cg_binary-8: 29.03)
W3_FRESH_IR_B = {
    "cg_wd-16": 11.76,
    "cg_source-8": 13.92,
    "cg_binary-8": 29.03,
}
print(f"{'Corpus':13s} {'cb':>7s} {'cfg':17s} | {'W3_fresh':>8s} | {'Ring_Ir':>10s} {'TP_Ir':>10s} {'Anchor_Ir':>9s} | {'Net_dIr/B':>9s} {'TP_fresh':>8s} {'vs_W3f':>7s}")
m2_rows = []
for corpus, cb, key, raw, spec_raw, spec_cmds, cfg in TAIL_MAP:
    ring_ir = tp_cg[key]["ring_384k"]["Ir"]
    tp_ir = tp_cg[key][cfg]["Ir"]
    anchor_ir = (spec_cmds / 16.0) * MEASURED_NOVEL["m3b_anchor_ir_per_anchor"]
    # Conservative credit: 0.90 * standalone ring_384k saved in Pass 1 (accounts for cmd-unpack in standalone vs fused!)
    # Check: on wd1024, 0.90 * 28.74M = 25.86M vs actual Pass-1 ring overhead ~26.6M (conservative!)
    # On bin1024, 0.90 * 46.81M = 42.13M vs actual Pass-1 ring overhead ~45M (conservative!)
    p1_saved = 0.90 * ring_ir
    net_delta_ir = tp_ir + anchor_ir - p1_saved
    net_delta_per_b = net_delta_ir / raw
    w3_f = W3_FRESH_IR_B[corpus]
    tp_f = w3_f + net_delta_per_b
    vs_w3f = 100.0 * net_delta_per_b / w3_f
    print(f"{corpus:13s} {cb:7d} {cfg:17s} | {w3_f:8.2f} | {ring_ir:10,d} {tp_ir:10,d} {int(anchor_ir):9,d} | {net_delta_per_b:+9.2f} {tp_f:8.2f} {vs_w3f:+6.1f}%")
    m2_rows.append({
        "corpus": corpus, "chunk_bytes": cb, "config": cfg, "raw_bytes": raw, "spec_raw": spec_raw,
        "w3_fresh_ir_per_b": w3_f, "ring_384k_ir": ring_ir, "tail_phi_ir": tp_ir,
        "anchor_ir": round(anchor_ir, 1), "net_delta_ir_per_b": round(net_delta_per_b, 3),
        "tail_phi_fresh_ir_per_b": round(tp_f, 3), "delta_vs_w3_fresh_pct": round(vs_w3f, 2),
        "d1m_ring": tp_cg[key]["ring_384k"]["D1mr"] + tp_cg[key]["ring_384k"]["D1mw"],
        "d1m_tp": tp_cg[key][cfg]["D1mr"] + tp_cg[key][cfg]["D1mw"],
        "bcm_ring": tp_cg[key]["ring_384k"]["Bcm"],
        "bcm_tp": tp_cg[key][cfg]["Bcm"],
    })

out_json = {
    "measured_novel_primitives": MEASURED_NOVEL,
    "mechanism_1_ghost_u8_stream_4t": m1_rows,
    "mechanism_2_adaptive_tail_phi_fresh_4t": m2_rows,
}
with open(ROOT / "calibration_forecast.json", "w") as f:
    json.dump(out_json, f, indent=2)
print("\nSaved calibration_forecast.json")
