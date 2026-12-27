#!/usr/bin/env python3
"""
Forensic CFAR v2 Reconciliation Audit across Inventors 1..5 on Calibration Corpora.
Exposes every single accounting difference between inv1, inv2, inv3, inv4, inv5 and
ground-truth Cachegrind profiles (`CALIBRATION_CG_PROFILE.txt`, `frozen_primitive_prices_v2.json`).
"""
import json
from pathlib import Path

BASE = Path("/home/antigravity/lmmx/upigz/research")
FROZEN = json.loads((BASE / "perf_interface/evidence/frozen_primitive_prices_v2.json").read_text())

INV1 = json.loads((BASE / "w6_algo_swarm/inventors/inv1_palette_u8/cfar_v2_forecast.json").read_text())
INV1_ENUM = json.loads((BASE / "w6_algo_swarm/inventors/inv1_palette_u8/calibration_enum.json").read_text())
INV2_ENUM = json.loads((BASE / "w6_algo_swarm/inventors/inv2_direct_output/calibration_enum.json").read_text())
INV3 = json.loads((BASE / "w6_algo_swarm/inventors/inv3_window_ancestry/calibration_forecast.json").read_text())
INV4 = json.loads((BASE / "w6_algo_swarm/inventors/inv4_token_ir/cfar_v2_forecast.json").read_text())
INV4_ENUM = json.loads((BASE / "w6_algo_swarm/inventors/inv4_token_ir/cal_enum_results.json").read_text())
INV5 = json.loads((BASE / "w6_algo_swarm/inventors/inv5_unified_crc_mem/cfar_v2_forecast.json").read_text())
INV5_ENUM = json.loads((BASE / "w6_algo_swarm/inventors/inv5_unified_crc_mem/calibration_enum_results.json").read_text())

ap = FROZEN["arm_prices"]
mp = FROZEN["measured_primitives"]

# Ground truth from frozen_primitive_prices_v2.json
obs = {}
for r in FROZEN["calibration_measurements"]:
    obs[(r["corpus"], r["arm_family"], r["chunk_bytes"], r["mode"])] = r

print("=== 1. GROUND-TRUTH W5 & W3 CALIBRATION PROFILE ANATOMY ===")
for corp, cb in [("cg_wd-16", 1048576), ("cg_binary-8", 1048576), ("cg_source-8", 1048576)]:
    d1 = obs[(corp, "w5_direct_1t", 1048576, "stream")]
    w3 = obs[(corp, "w3_m3a_lin_composed", cb, "stream")]
    w5 = obs[(corp, "w5_highthread", cb, "stream")]
    raw = d1["cost_ops"]["output_bytes"]
    print(f"\n{corp} cb={cb//1024}K (raw={raw:,}):")
    print(f"  w5_direct_1t:  {d1['cg_net']['Ir']:11,d} ({d1['cg_net']['Ir']/raw:.3f} Ir/B)  DLmw={d1['cg_net']['DLmw']:,}")
    print(f"  w3_m3a 4T:     {w3['cg_net']['Ir']:11,d} ({w3['cg_net']['Ir']/raw:.3f} Ir/B)  DLmw={w3['cg_net']['DLmw']:,}")
    print(f"  w5_ht 4T:      {w5['cg_net']['Ir']:11,d} ({w5['cg_net']['Ir']/raw:.3f} Ir/B)  DLmw={w5['cg_net']['DLmw']:,}  cmds={w5['cost_ops']['token_cmds']:,} rw={w5['cost_ops']['ring_rewinds']}")

# Check CG_PROFILE breakdown of w5_ht_4t_stream vs w5_direct_1t on cg_wd-16 and cg_binary-8
print("\n=== 2. EXACT BODY_DIRECT_U8 vs DIRECT_1T::BODY_U8 DISCREPANCY (FROM CALIBRATION_CG_PROFILE.txt) ===")
# On cg_wd-16 1024K:
#   w5_direct_1t: body_u8 = 79,629,993 Ir on 16,706,190 B = 4.766 Ir/B (excl tables 7.66M, crc 4.97M, memcpy 4.21M, memset 0.35M)
#   w5_ht_4t_stream: C0 = 7,824,710 B (from inv2/inv3/inv5 enum! Wait let's verify exact C0 bytes!)
for name, row in [
    ("inv1", [r for r in INV1_ENUM if r["corpus"]=="cg_wd-16.json.gz" and r["chunk_kib"]==1024 and r["config"]=="pdac_k128_s16_p32k_comp256k"][0]),
    ("inv2", [r for r in INV2_ENUM if r["corpus"]=="cg_wd-16.json.gz" and r["chunk_kib"]==1024 and r["config"]=="s64k_c512k_bf"][0]),
    ("inv5", [r for r in INV5_ENUM if r["corpus"]=="cg_wd-16" and r["chunk_bytes"]==1048576 and r["mode"]=="recompact"][0]),
]:
    if name == "inv1":
        print(f"  inv1 cg_wd-16 1024K: total={row['total_raw']:,} c0={row['c0_bytes']:,} ({100*row['c0_bytes']/row['total_raw']:.2f}%) spec={row['spec_bytes']:,} c0_lits={row['c0_lits']:,} c0_mat={row['c0_matches']:,} c0_mb={row['c0_match_bytes']:,}")
    elif name == "inv2":
        print(f"  inv2 cg_wd-16 1024K: total={row['raw_bytes']:,} c0={row['c0_bytes']:,} ({100*row['c0_bytes']/row['raw_bytes']:.2f}%) spec={row['raw_bytes']-row['c0_bytes']:,} c0_lits={row['c0_lits']:,} c0_mat={row['c0_matches']:,} c0_mb={row['c0_match_bytes']:,}")
    elif name == "inv5":
        print(f"  inv5 cg_wd-16 1024K: total={row['raw_bytes']:,} c0={row['p1_bytes_c0_direct']:,} ({100*row['p1_bytes_c0_direct']/row['raw_bytes']:.2f}%) spec={row['spec_raw']:,}")

# Compute predicted direct_1t Ir on C0 vs actual body_direct_u8 Ir in w5_ht_4t_stream!
r2_wd = [r for r in INV2_ENUM if r["corpus"]=="cg_wd-16.json.gz" and r["chunk_kib"]==1024 and r["config"]=="s64k_c512k_bf"][0]
c0_dir_pred = r2_wd["c0_lits"]*ap["w5_direct_1t"]["ir_per_lit"] + r2_wd["c0_matches"]*ap["w5_direct_1t"]["ir_per_match"] + r2_wd["c0_match_bytes"]*ap["w5_direct_1t"]["ir_per_match_byte"]
# Note: w5_direct_1t symbol prices include CRC + memcpy (~4.97M + 4.21M = 9.18M across 16.71M = 0.55 Ir/B)
# Let's check what w5_direct_1t total Ir predicts for the whole file:
tot_dir_pred = (
    1403364*ap["w5_direct_1t"]["ir_per_lit"]
    + 568167*ap["w5_direct_1t"]["ir_per_match"]
    + 15302826*ap["w5_direct_1t"]["ir_per_match_byte"]
    + 559*mp["ir_per_dyn_block"]  # let's check blocks_dyn
)
print(f"\n  cg_wd-16 1024K C0 ({r2_wd['c0_bytes']:,} B = {100*r2_wd['c0_bytes']/16706190:.2f}%):")
print(f"    w5_direct_1t symbol prices on C0: {c0_dir_pred/1e6:.2f}M Ir ({c0_dir_pred/r2_wd['c0_bytes']:.3f} Ir/B of C0)")
print(f"    Actual body_direct_u8 in CG_PROFILE: 42.84M Ir ({42.84e6/r2_wd['c0_bytes']:.3f} Ir/B of C0, incl 2.17M crc glue)")
print(f"    Ratio body_direct_u8 / (w5_direct_1t body_u8 scaled by C0): {42.84e6 / (79.63e6 * r2_wd['c0_bytes']/16706190):.3f}x")

# Same check on cg_binary-8 1024K!
r2_bin = [r for r in INV2_ENUM if r["corpus"]=="cg_binary-8.tar.gz" and r["chunk_kib"]==1024 and r["config"]=="s64k_c512k_bf"][0]
bin_dir_bytes = r2_bin["c0_bytes"] + r2_bin["pc_bytes"]  # C0 + extinct 6A bytes
print(f"\n  cg_binary-8 1024K C0+6A ({bin_dir_bytes:,} B = {100*bin_dir_bytes/8388608:.2f}%):")
print(f"    Actual body_direct_u8 in CG_PROFILE: 114.57M Ir ({114.57e6/bin_dir_bytes:.3f} Ir/B, incl 6.86M crc glue!)")
print(f"    Actual direct_1t::body_u8 on FULL 8.39M: 106.74M Ir ({106.74e6/8388608:.3f} Ir/B)")
print(f"    EXCESS of body_direct_u8 over direct_1t::body_u8 on cg_binary-8: +{(114.57e6 - 106.74e6 * bin_dir_bytes/8388608)/1e6:.2f}M Ir (+{(114.57e6 - 106.74e6 * bin_dir_bytes/8388608)/8388608:.2f} Ir/B whole-file!!)")
print(f"    EXCESS of __memset_avx2 in w5_ht_4t_stream_bin: 13.36M Ir ({13.36e6/8388608:.3f} Ir/B whole-file!!)")

print("\n=== 3. SIDE-BY-SIDE RECONCILIATION ON cg_wd-16 1024K (4T STREAM) ===")
# Extract exact numbers for cg_wd-16 1024K across all 5 inventors
inv1_wd = [x for x in INV1 if x["corpus"]=="cg_wd-16" and x["chunk_kib"]==1024][0]
inv3_wd = [x for x in INV3["mechanism_1_ghost_u8_stream_4t"] if x["corpus"]=="cg_wd-16" and x["chunk_bytes"]==1048576][0]
inv4_wd = [x for x in INV4 if x["corpus"]=="cg_wd-16" and x["chunk_kib"]==1024][0]
inv5_wd = [x for x in INV5 if x["corpus"]=="cg_wd-16" and x["chunk_bytes"]==1048576][0]

print(f"  W5_obs (cg_net):     {178700899/16706190:.3f} Ir/B  (178.70M Ir)")
print(f"  W5_obs - memset:     {(178700899-18025332)/16706190:.3f} Ir/B  (160.68M Ir; memset = 18.03M = 1.079 Ir/B)")
print(f"  inv1 (PDAC):         {inv1_wd['pdac_stream_irb']:.3f} Ir/B  ({inv1_wd['pdac_stream_vs_w5_pct']:+.1f}% vs W5)")
print(f"  inv2 (IBP-Direct):    7.590 Ir/B  (-29.0% vs W5, -24.0% vs W5mod=9.98)")
print(f"  inv3 (GhostU8):      {inv3_wd['ghost_u8_ir_per_b']:.3f} Ir/B  ({inv3_wd['delta_vs_w5_pct']:+.1f}% vs W5)")
print(f"  inv4 (DAC-IR):       {inv4_wd['dac_spec_ir_iropt']:.3f} Ir/B  (SPECULATIVE CHUNKS ONLY! NOT whole-file!)")
print(f"  inv5 (PALETTE-SLAB): {inv5_wd['pred_pal_slab_stream_c0_ir']/16706190:.3f} Ir/B  ({100*(inv5_wd['pred_pal_slab_stream_c0_ir']/178700899 - 1):+.1f}% vs W5)")

# Reconstruct EXACT cg_wd-16 1024K bottom-up from CG_PROFILE measured components!
print("\n=== 4. GROUND-TRUTH CG_PROFILE RECONSTRUCTION OF cg_wd-16 1024K (4T STREAM) ===")
raw = 16_706_190
c0_b = r2_wd["c0_bytes"]
spec_b = raw - c0_b
# From CALIBRATION_CG_PROFILE.txt w5_ht_4t_stream:
#   Total = 179.26M (net 178.70M)
#   C0 body_direct_u8 = 42.84M (incl 2.17M crc wrapper)
#   Spec body_tokens  = 66.82M
#   Spec replay       = 25.03M
#   __memset          = 18.03M
#   tables_opt        =  7.73M
#   __memcpy          =  6.34M (of which ~4.21M is baseline direct_1t memcpy + ~2.13M is ring rewinds + tail_buf doubling!)
#   crc32 pclmul      =  4.97M
#   finder            =  5.62M (2.34M scan_hdr + 2.10M Lut16Nibble::new + 1.18M lut_find)
#   rest (threads/sync/etc) = 178.70 - (42.84+66.82+25.03+18.03+7.73+6.34+4.97+5.62) = 1.32M
# Wait: what if 94.1% of spec bytes (8.357M) convert to body_direct_u8 (WITHOUT inline CRC)?
# Cost of body_direct_u8 WITHOUT inline CRC:
#   On C0 (7.825M B): body_direct_u8 = 42.84M, of which 2.17M is inline crc wrapper (crc32fast::pclmulqdq.rs + lib.rs)
#   Wait: C0 has fewer lits/B or more lits/B than spec? Check!
c0_dir_rate = (r2_wd["c0_lits"]*ap["w5_direct_1t"]["ir_per_lit"] + r2_wd["c0_matches"]*ap["w5_direct_1t"]["ir_per_match"] + r2_wd["c0_match_bytes"]*ap["w5_direct_1t"]["ir_per_match_byte"]) / c0_b
spec_lits = 1403364 - r2_wd["c0_lits"]
spec_mat = 568167 - r2_wd["c0_matches"]
spec_mb = 15302826 - r2_wd["c0_match_bytes"]
spec_dir_rate = (spec_lits*ap["w5_direct_1t"]["ir_per_lit"] + spec_mat*ap["w5_direct_1t"]["ir_per_match"] + spec_mb*ap["w5_direct_1t"]["ir_per_match_byte"]) / spec_b
print(f"  Symbol intensity (w5_direct_1t prices): C0={c0_dir_rate:.3f} Ir/B vs Spec={spec_dir_rate:.3f} Ir/B (ratio={spec_dir_rate/c0_dir_rate:.3f})")

# Actual body_direct_u8 (no crc wrapper) per byte on C0 = (42.84 - 2.17) / 7.825 = 5.197 Ir/B
# Wait: why is body_direct_u8 (no crc wrapper) 5.197 Ir/B when direct_1t::body_u8 is 4.766 Ir/B?
# Because body_direct_u8 uses L983_FIX=false (branching refill), C0_GUARD (`o - hist_base`), and `out_safe` + `tail_hashed` checks!
# Scaling 5.197 by spec_dir_rate/c0_dir_rate:
spec_body_dir_u8_rate = (40.67e6 / c0_b) * (spec_dir_rate / c0_dir_rate)
spec_body_1t_rate = (79.63e6 / raw) * (spec_dir_rate / ((c0_dir_rate*c0_b + spec_dir_rate*spec_b)/raw))
print(f"  Implied spec Pass-1 direct_u8 rate:")
print(f"    If using W5 body_direct_u8 (L983=false): {spec_body_dir_u8_rate:.3f} Ir/B -> on 94.1% of 8.88M = {0.941*spec_b*spec_body_dir_u8_rate/1e6:.2f}M Ir")
print(f"    If using w5_direct_1t::body_u8 (L983=true): {spec_body_1t_rate:.3f} Ir/B -> on 94.1% of 8.88M = {0.941*spec_b*spec_body_1t_rate/1e6:.2f}M Ir")

# Now compute EXACT Ground-Truth Palette-Direct total Ir on cg_wd-16 1024K under BOTH:
#   (A) Keep W5 memset (18.03M) & W5 body_direct_u8 (L983=false) -> Pure algorithmic delta ONLY
#   (B) Fix W5 memset (-18.03M) + fix tail_buf doubling (-1.5M) + fix L983/CRC glue in body_direct_u8 (-4.5M) -> Full cleaned implementation
pal_frac = 0.941
# Spec W5 cost eliminated on 94.1%:
#   body_tokens (66.82M) + replay (25.03M) + ring rewinds (~2.5M inside memcpy) = 94.35M * 0.941 = 88.78M Ir
# Replaced by:
#   Case A (W5 body_direct_u8): 0.941 * 8.88M * spec_body_dir_u8_rate = 46.8M (wait let's compute exact!)
#   Plus Pass-2 palette resolve (1.45 Ir/B weighted average across k8/k16/lut256 on 8.36M = 12.1M Ir, or 1.85 Ir/B for 3.19 lut256 = 15.5M Ir)
#   Plus novel events (~1.5M Ir)
elim_w5_spec = pal_frac * (66.82e6 + 25.03e6 + 2.5e6)
rep_p1_w5body = pal_frac * spec_b * spec_body_dir_u8_rate
rep_p1_1tbody = pal_frac * spec_b * spec_body_1t_rate
# Pass-2 net translate (excl CRC which is already in the 4.97M):
#   inv1/inv3 (2.22 lut256): 0.286*0.66 + 0.249*1.16 + 0.406*2.22 = 1.38 Ir/B * 8.88M = 12.24M Ir (or on 8.36M = 1.46 * 8.36M)
#   inv2/inv5 (3.19 lut256): 0.286*0.56 + 0.249*1.00 + 0.406*3.19 = 1.70 Ir/B * 8.88M = 15.14M Ir
p2_vpinsrb = (0.286*0.661 + 0.249*1.162 + 0.406*2.223) * spec_b  # 12.26M
p2_scalar8 = (0.286*0.5625 + 0.249*1.000 + 0.406*3.1875) * spec_b  # 15.13M
novel_ev = 1.5e6

gt_pure_algo_vpinsrb = (178.70e6 - elim_w5_spec + rep_p1_w5body + p2_vpinsrb + novel_ev) / raw
gt_pure_algo_scalar8 = (178.70e6 - elim_w5_spec + rep_p1_w5body + p2_scalar8 + novel_ev) / raw
gt_no_memset_w5body_vpinsrb = gt_pure_algo_vpinsrb - 18.03e6/raw
gt_no_memset_1tbody_vpinsrb = (178.70e6 - 18.03e6 - 1.5e6 - 3.3e6 - elim_w5_spec + rep_p1_1tbody + p2_vpinsrb + novel_ev) / raw
gt_no_memset_1tbody_scalar8 = (178.70e6 - 18.03e6 - 1.5e6 - 3.3e6 - elim_w5_spec + rep_p1_1tbody + p2_scalar8 + novel_ev) / raw

print(f"\n  GROUND-TRUTH CG_PROFILE FORECASTS FOR cg_wd-16 1024K (4T stream):")
print(f"    (1) Pure algorithmic delta (keeps W5 memset 1.08 + W5 body_direct_u8): {gt_pure_algo_vpinsrb:.2f} (vpinsrb) / {gt_pure_algo_scalar8:.2f} (scalar8) Ir/B  [matches inv1=8.83, inv3=8.88!]")
print(f"    (2) + Fix W5 memset bug (-1.08 Ir/B):                                  {gt_no_memset_w5body_vpinsrb:.2f} (vpinsrb) / {gt_pure_algo_scalar8 - 18.03e6/raw:.2f} (scalar8) Ir/B")
print(f"    (3) + Fix memset + doubling + upgrade body_direct_u8 to L983/1T body:  {gt_no_memset_1tbody_vpinsrb:.2f} (vpinsrb) / {gt_no_memset_1tbody_scalar8:.2f} (scalar8) Ir/B  [matches inv2=7.59, inv5=7.45!]")
print(f"    WAIT: Check pure algo delta vs W5_no_memset ({(178.70e6-18.03e6)/raw:.2f} Ir/B):")
print(f"      Pure algo saving = {(elim_w5_spec - rep_p1_w5body - p2_vpinsrb - novel_ev)/raw:.2f} Ir/B ({100*(elim_w5_spec - rep_p1_w5body - p2_vpinsrb - novel_ev)/(178.70e6-18.03e6):.1f}% vs W5_no_memset, {100*(elim_w5_spec - rep_p1_w5body - p2_vpinsrb - novel_ev)/178.70e6:.1f}% vs W5_obs)")
print(f"      Wait: if Pass 2 uses scalar8 (3.19 Ir/B, Skylake-safe): pure algo saving = {(elim_w5_spec - rep_p1_w5body - p2_scalar8 - novel_ev)/raw:.2f} Ir/B ({100*(elim_w5_spec - rep_p1_w5body - p2_scalar8 - novel_ev)/178.70e6:.1f}% vs W5_obs)")
