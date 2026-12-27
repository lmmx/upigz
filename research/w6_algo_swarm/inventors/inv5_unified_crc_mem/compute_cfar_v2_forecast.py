#!/usr/bin/env python3
"""Constructor-first CFAR v2 forecast & memory-traffic accounting for Inventor 5 mechanisms:
  - Mechanism 1: PALETTE-SLAB (stream high-thread: Frontier-Direct L4 ring + Decoupled-64K-Check
    Prefix + In-Band Byte-Palette Direct over Immutable 512 KiB Recycled Slabs + 16 KiB L1-Hot
    Fused SIMD/LUT Resolve & CRC-32)
  - Mechanism 2: FD-PR (fresh high-thread, zero double-write: Upfront Bomb-Safe ISIZE Prealloc +
    Frontier-Direct-Into-Out + L2 u8 Palette-Ring + Zero-Doubling Slabbed Token IR, plus
    FD-PR-Adapt high-alpha extinct crossover)

SELF-CALIBRATION CHECK:
  Because `w5_highthread` in `frozen_primitive_prices_v2.json` absorbed part of pre-extinction
  token/replay/memset cost into `ir_per_ring_rewind = 538,883.5`, we NEVER drop that term when
  pricing speculative token+replay regions! Instead, we price every non-transitioned token+replay
  byte using the FULL `w5_highthread` formula INCLUDING `ir_per_ring_rewind * (bytes / 163518)`
  and subtract ONLY the measured `1.00 Ir/B` `memset` bug (verified in CALIBRATION_CG_PROFILE.txt:
  18.03M Ir on 16.71M B cg_wd-16, 13.36M Ir on 8.39M B cg_binary-8).
  We verify first that our W5 baseline reconstruction matches `obs_w5_ht_stream_ir` across all
  calibration rows before forecasting PALETTE-SLAB and FD-PR!
"""
import json
from pathlib import Path

BASE_DIR = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem")
PRICES_PATH = Path("/home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json")
ENUM_PATH = BASE_DIR / "calibration_enum_results.json"

fp = json.load(PRICES_PATH.open())
assert fp["calibration_only"] is True
assert fp["validation_v1_touched"] is False
assert fp["validation_v2_touched"] is False

mp = fp["measured_primitives"]
p_d1 = fp["arm_prices"]["w5_direct_1t"]
p_m3a = fp["arm_prices"]["w3_m3a_lin_composed"]
p_w5ht = fp["arm_prices"]["w5_highthread"]

# Isolated Cachegrind-measured novel primitive prices (inv5 micro_probe & ring_probe, I1=32K D1=32K LL=20M)
NOVEL = {
    "crc32_only_ir_b": 0.298,
    "memcpy_only_ir_b": 0.110,
    "fused_m1_16k_ir_b": 0.450,       # resolve + CRC-32 (16K L1-hot stripe)
    "fused_m4_16k_ir_b": 0.662,       # resolve + CRC-32
    "fused_m8_16k_ir_b": 0.961,       # resolve + CRC-32
    "fused_m16_16k_ir_b": 1.486,      # fused_m16_select (1.188 + 0.298 CRC)
    "fused_lut256_16k_ir_b": 3.489,   # arbitrary m in 17..=255 + CRC-32 (4.60 GB/s native)
    "census_abort_ir": 4242.0,
    "census_hit_ir": 225887.0,
    "u16_to_u8_conv_ir": 184479.0,
    "slab_copy_32k_ir": 33414.0,
    "phi_u8_ir": 111270.0,
    "phi_u16_ir": 184456.0,
    "recompact_win_ir": 120000.0,     # provisional upper bound: 32K scan + remap on next slab window
    "w5_ring_stride": 163518.0,
}

obs_cg = {}
for r in fp["calibration_measurements"]:
    key = (r["arm_family"], r["corpus"], r["chunk_bytes"], r["threads"], r["mode"])
    obs_cg[key] = r

enum_rows = [r for r in json.load(ENUM_PATH.open()) if r["mode"] == "recompact"]

def direct_u8_ir_for_bytes(frac: float, row: dict, include_crc: bool = True) -> float:
    lit = row["lit_syms"] * frac
    mat = row["match_syms"] * frac
    mb = row["match_bytes"] * frac
    sb = row["stored_bytes"] * frac
    raw_b = row["raw_bytes"] * frac
    ir = (
        lit * p_d1["ir_per_lit"]
        + mat * p_d1["ir_per_match"]
        + mb * p_d1["ir_per_match_byte"]
        + sb * mp["ir_per_stored_plus_crc_byte"]
    )
    if not include_crc:
        ir = max(0.0, ir - raw_b * NOVEL["crc32_only_ir_b"])
    return ir

def w5_l2_spec_token_ir(lits: float, mats: float, mbytes: float, cmds: float, n_bytes: float,
                        include_stream_memset: bool = False) -> float:
    """Full W5 L2 + PAD_LITS speculative Pass-1 (u16 ring + tokens) + Pass-2 (replay + CRC) cost.
    Includes the exact proportional `ir_per_ring_rewind * (n_bytes / 163518)` absorbed by NNLS in
    `w5_highthread`, and subtracts ONLY the measured 1.00 Ir/B stream memset bug when
    `include_stream_memset=False`!"""
    eff_rw = n_bytes / NOVEL["w5_ring_stride"]
    ir = (
        lits * p_w5ht["ir_per_lit"]
        + mats * p_w5ht["ir_per_match"]
        + mbytes * p_w5ht["ir_per_match_byte"]
        + cmds * p_w5ht["ir_per_token_cmd"]
        + eff_rw * p_w5ht["ir_per_ring_rewind"]
    )
    if not include_stream_memset:
        ir = max(0.0, ir - n_bytes * 1.00)
    return ir

def forecast_all():
    results = []
    print("=" * 144)
    print("STEP 0: SELF-CALIBRATION SANITY CHECK (RECONSTRUCTING W5 HIGHTHREAD STREAM OBS FROM OUR EXACT PRICING FORMULA)")
    print("=" * 144)
    for row in enum_rows:
        corp, cb, rb, n_ch = row["corpus"], row["chunk_bytes"], row["raw_bytes"], row["n_chunks"]
        obs_w5 = obs_cg.get(("w5_highthread", corp, cb, 4, "stream"))
        if not obs_w5:
            continue
        blk_ir = row["blocks_dyn"] * mp["ir_per_dyn_block"] + row["blocks_fix"] * mp["ir_per_fixed_block"]
        fscan = obs_w5["cost_ops"]["finder_scan_bytes"]
        finder_ir = fscan * mp["ir_per_finder_scan_byte_repaired"]
        spawned = 0 if n_ch <= 1 else min(4, n_ch) - 1
        struct_ir = (
            p_w5ht["ir_call_base"]
            + spawned * p_w5ht["ir_per_spawned_worker"]
            + max(0, n_ch - 1) * p_w5ht["ir_per_extra_chunk"]
            + blk_ir
            + finder_ir
        )
        # Reconstruct W5 stream: w5_tail_bytes (direct u8 + 1.0 memset) + w5_prefix_bytes (spec token + memset)
        tail_frac = row["w5_tail_bytes"] / rb
        pref_frac = row["w5_prefix_bytes"] / rb
        recon_w5 = (
            struct_ir
            + direct_u8_ir_for_bytes(tail_frac, row, include_crc=True) + row["w5_tail_bytes"] * 1.00
            + w5_l2_spec_token_ir(
                row["w5_prefix_lits"], row["match_syms"] * pref_frac, row["match_bytes"] * pref_frac,
                row["w5_prefix_cmds"], row["w5_prefix_bytes"], include_stream_memset=True
            )
        )
        obs_ir = obs_w5["cg_net"]["Ir"]
        err = 100.0 * (recon_w5 - obs_ir) / obs_ir
        print(f"  {corp:<12} cb={cb//1024:>4}K | obs_w5={obs_ir:>11,} ({obs_ir/rb:>5.2f} Ir/B) | recon={recon_w5:>11,.0f} ({recon_w5/rb:>5.2f} Ir/B) | err={err:+5.1f}%")

    print("\n" + "=" * 144)
    print("STEP 1: CONSTRUCTOR-FIRST CFAR v2 FORECAST — PALETTE-SLAB (STREAM 4T) & FD-PR / FD-PR-ADAPT (FRESH 4T)")
    print("=" * 144)

    for row in enum_rows:
        corp = row["corpus"]
        cb = row["chunk_bytes"]
        rb = row["raw_bytes"]
        n_ch = row["n_chunks"]
        t = 4

        obs_d1 = obs_cg.get(("w5_direct_1t", corp, 1048576, 1, "stream"))
        obs_m3a = obs_cg.get(("w3_m3a_lin_composed", corp, cb, 4, "stream"))
        obs_w5 = obs_cg.get(("w5_highthread", corp, cb, 4, "stream"))

        blk_ir = row["blocks_dyn"] * mp["ir_per_dyn_block"] + row["blocks_fix"] * mp["ir_per_fixed_block"]
        fscan = obs_w5["cost_ops"]["finder_scan_bytes"] if obs_w5 else (8512 if cb >= 524288 else 35000)
        finder_ir = fscan * mp["ir_per_finder_scan_byte_repaired"]
        spawned = 0 if n_ch <= 1 else min(t, n_ch) - 1
        struct_ir = (
            p_w5ht["ir_call_base"]
            + spawned * p_w5ht["ir_per_spawned_worker"]
            + max(0, n_ch - 1) * p_w5ht["ir_per_extra_chunk"]
            + blk_ir
            + finder_ir
        )

        # ---- MECHANISM 1: PALETTE-SLAB (stream t=4) ----
        c0_frac = row["p1_bytes_c0_direct"] / rb
        c0_ir = direct_u8_ir_for_bytes(c0_frac, row, include_crc=True)

        pref_ir = w5_l2_spec_token_ir(
            row["p1_prefix_lits"], row["p1_prefix_match_syms"], row["p1_prefix_match_bytes"],
            row["p1_prefix_cmds"], row["p1_prefix_bytes"], include_stream_memset=False
        )
        fb_frac = row["p1_bytes_fallback_tok"] / rb
        fb_ir = w5_l2_spec_token_ir(
            row["lit_syms"] * fb_frac, row["match_syms"] * fb_frac, row["match_bytes"] * fb_frac,
            row["m3a_cmds"] * fb_frac, row["p1_bytes_fallback_tok"], include_stream_memset=False
        )
        m0_frac = row["p1_bytes_concrete_m0"] / rb
        m0_ir = direct_u8_ir_for_bytes(m0_frac, row, include_crc=True)

        pal_bytes = (
            row["p1_bytes_pal_m1"] + row["p1_bytes_pal_m2_4"] + row["p1_bytes_pal_m5_8"]
            + row["p1_bytes_pal_m9_16"] + row["p1_bytes_pal_m17_32"] + row["p1_bytes_pal_m33_128"]
        )
        pal_p1_ir = direct_u8_ir_for_bytes(pal_bytes / rb, row, include_crc=False)
        pal_p2_ir = (
            row["p1_bytes_pal_m1"] * NOVEL["fused_m1_16k_ir_b"]
            + row["p1_bytes_pal_m2_4"] * NOVEL["fused_m4_16k_ir_b"]
            + row["p1_bytes_pal_m5_8"] * NOVEL["fused_m8_16k_ir_b"]
            + row["p1_bytes_pal_m9_16"] * NOVEL["fused_m16_16k_ir_b"]
            + (row["p1_bytes_pal_m17_32"] + row["p1_bytes_pal_m33_128"]) * NOVEL["fused_lut256_16k_ir_b"]
        )
        # Note: prefix rewinds are ALREADY inside `w5_l2_spec_token_ir`! Add ONLY novel PALETTE-SLAB control ops:
        p1_ctrl_ir = (
            row["p1_census_aborts"] * NOVEL["census_abort_ir"]
            + row["p1_census_hits"] * NOVEL["census_hit_ir"]
            + row["p1_u16_to_u8_convs"] * NOVEL["u16_to_u8_conv_ir"]
            + (row["p1_slab_overlap_copy_bytes"] / 32768.0) * NOVEL["slab_copy_32k_ir"]
            + (row["p1_recompactions"] + row["p1_collisions_total"]) * NOVEL["recompact_win_ir"]
            - (row["p1_palette_chunks"] + row["p1_extinct_chunks"]) * (NOVEL["phi_u16_ir"] - NOVEL["phi_u8_ir"])
        )
        pal_slab_stream_ir = struct_ir + c0_ir + pref_ir + fb_ir + m0_ir + pal_p1_ir + pal_p2_ir + p1_ctrl_ir

        f_fd = max(c0_frac, 0.33 if n_ch >= 8 else c0_frac)
        spec_scale_ss = (1.0 - f_fd) / max(1e-9, 1.0 - c0_frac) if c0_frac < 0.999 else 0.0
        pal_slab_stream_ss_ir = (
            struct_ir
            + direct_u8_ir_for_bytes(f_fd, row, include_crc=True)
            + spec_scale_ss * (pref_ir + fb_ir + m0_ir + pal_p1_ir + pal_p2_ir + p1_ctrl_ir)
        )

        # ---- MECHANISM 2: FD-PR (fresh t=4, ZERO DOUBLE-WRITE!) ----
        avg_len = row["match_bytes"] / max(1, row["match_syms"])
        u8_ring_save_rate = 0.49 if avg_len >= 22 else (0.32 if avg_len >= 14 else 0.26)
        spec_frac = 1.0 - c0_frac
        spec_l2_tok_ir = w5_l2_spec_token_ir(
            row["lit_syms"] * spec_frac,
            row["match_syms"] * spec_frac,
            row["match_bytes"] * spec_frac,
            row["m3a_cmds"] * spec_frac,
            row["spec_raw"],
            include_stream_memset=False,
        )
        # Subtract ONLY measured u8 Palette-Ring savings (from ring_probe) + zero-doubling token slab copy savings!
        tok_dbl_saving_ir = row["m2_tok_bytes"] * 0.85
        u8_ring_saving_ir = row["m2_u8_match_bytes"] * u8_ring_save_rate
        fdpr_ctrl_ir = (
            row["p1_census_aborts"] * NOVEL["census_abort_ir"]
            + row["p1_census_hits"] * NOVEL["census_hit_ir"]
            + row["p1_u16_to_u8_convs"] * NOVEL["u16_to_u8_conv_ir"]
            - (row["p1_palette_chunks"] + row["p1_extinct_chunks"]) * (NOVEL["phi_u16_ir"] - NOVEL["phi_u8_ir"])
        )
        fdpr_fresh_c0_ir = struct_ir + c0_ir + max(0.0, spec_l2_tok_ir - u8_ring_saving_ir - tok_dbl_saving_ir) + fdpr_ctrl_ir
        fdpr_fresh_ss_ir = (
            struct_ir
            + direct_u8_ir_for_bytes(f_fd, row, include_crc=True)
            + spec_scale_ss * (max(0.0, spec_l2_tok_ir - u8_ring_saving_ir - tok_dbl_saving_ir) + fdpr_ctrl_ir)
        )

        # FD-PR-Adapt (fresh): when m == 0 & tok_density >= 0.45, use DirectConcrete slabs + memcpy -> out
        tok_density = row["m2_tok_bytes"] / max(1, row["spec_raw"])
        use_adapt_extinct = (row["p1_bytes_concrete_m0"] > 0) and (tok_density >= 0.45)
        if use_adapt_extinct:
            non_m0_spec_bytes = row["spec_raw"] - row["p1_bytes_concrete_m0"]
            non_m0_frac = non_m0_spec_bytes / rb
            adapt_spec_ir = (
                m0_ir
                + row["p1_bytes_concrete_m0"] * NOVEL["memcpy_only_ir_b"]
                + (row["p1_slab_overlap_copy_bytes"] / 32768.0) * NOVEL["slab_copy_32k_ir"]
                + w5_l2_spec_token_ir(
                    row["lit_syms"] * non_m0_frac,
                    row["match_syms"] * non_m0_frac,
                    row["match_bytes"] * non_m0_frac,
                    row["m3a_cmds"] * non_m0_frac,
                    non_m0_spec_bytes,
                    include_stream_memset=False,
                )
                + fdpr_ctrl_ir
            )
            fdpr_adapt_c0_ir = struct_ir + c0_ir + adapt_spec_ir
            fdpr_adapt_ss_ir = struct_ir + direct_u8_ir_for_bytes(f_fd, row, include_crc=True) + spec_scale_ss * adapt_spec_ir
        else:
            fdpr_adapt_c0_ir = fdpr_fresh_c0_ir
            fdpr_adapt_ss_ir = fdpr_fresh_ss_ir

        # ---- MEMORY TRAFFIC (LLC-RESIDENT HEAP WRITES & LARGE-FILE LLC-EVICTED DRAM B/B) ----
        gz_bb = row["gz_bytes"] / rb
        tok_bb_full = (row["m3a_lits"] + 4 * row["m3a_cmds"]) / rb
        tok_bb_spec = row["m2_tok_bytes"] / rb
        pref_tok_bb = (row["p1_prefix_lits"] + 4 * row["p1_prefix_cmds"]) / rb
        pref_out_bb = row["p1_prefix_bytes"] / rb
        m0_bb = row["p1_bytes_concrete_m0"] / rb
        pal_bb = pal_bytes / rb
        ov_bb = row["p1_slab_overlap_copy_bytes"] / rb

        m3a_fresh_wr_bb = 1.0 + tok_bb_full + 0.15
        m3a_fresh_dram_bb = gz_bb + 3.0 * tok_bb_full + 0.45 + 2.0

        w5_stream_wr_bb = (
            1.0 + (row["w5_prefix_lits"] + 4 * row["w5_prefix_cmds"]) / rb
            + row["w5_prefix_bytes"] / rb + row["w5_tail_bytes"] / rb + row["w5_vec_doubling_bytes"] / rb
        )
        pal_stream_wr_bb = pref_tok_bb + pref_out_bb + m0_bb + pal_bb + ov_bb
        pal_stream_dram_llc_evict_bb = (
            gz_bb + 3.0 * pref_tok_bb + 2.0 * pref_out_bb + 2.0 * m0_bb + 4.0 * pal_bb
        )
        pal_stream_dram_ss_bb = gz_bb + spec_scale_ss * (pal_stream_dram_llc_evict_bb - gz_bb)

        fdpr_fresh_wr_bb = 1.0 + tok_bb_spec
        fdpr_fresh_dram_bb = gz_bb + 2.0 + 3.0 * tok_bb_spec
        fdpr_fresh_wr_ss_bb = 1.0 + spec_scale_ss * tok_bb_spec
        fdpr_fresh_dram_ss_bb = gz_bb + 2.0 + 3.0 * spec_scale_ss * tok_bb_spec

        if use_adapt_extinct:
            fdpr_adapt_wr_bb = 1.0 + pref_tok_bb + m0_bb + ov_bb
            fdpr_adapt_dram_bb = gz_bb + 2.0 + 3.0 * pref_tok_bb + 3.0 * m0_bb
        else:
            fdpr_adapt_wr_bb = fdpr_fresh_wr_bb
            fdpr_adapt_dram_bb = fdpr_fresh_dram_bb

        out_pages = (rb + 4095) // 4096
        w5_f9_pages = out_pages + (row["w5_tail_bytes"] + 4095) // 4096
        fdpr_fresh_pages = out_pages + (row["m2_tok_bytes"] + 4095) // 4096

        w3_fresh_est_ir = (obs_m3a["cg_net"]["Ir"] - 1.02 * rb) if obs_m3a else None
        # Also compute W5 stream WITHOUT memset bug (for honest apples-to-apples algorithmic delta!)
        w5_no_memset_ir = (obs_w5["cg_net"]["Ir"] - 1.00 * rb) if obs_w5 else None

        rec = {
            "corpus": corp, "chunk_bytes": cb, "raw_bytes": rb, "n_chunks": n_ch,
            "c0_frac": round(c0_frac, 4), "f_fd_ss": round(f_fd, 4),
            "obs_direct_1t_ir": obs_d1["cg_net"]["Ir"] if obs_d1 else None,
            "obs_w3_m3a_stream_ir": obs_m3a["cg_net"]["Ir"] if obs_m3a else None,
            "est_w3_m3a_fresh_ir": round(w3_fresh_est_ir) if w3_fresh_est_ir else None,
            "obs_w5_ht_stream_ir": obs_w5["cg_net"]["Ir"] if obs_w5 else None,
            "est_w5_ht_nomemset_ir": round(w5_no_memset_ir) if w5_no_memset_ir else None,
            "pred_pal_slab_stream_c0_ir": round(pal_slab_stream_ir),
            "pred_pal_slab_stream_ss_ir": round(pal_slab_stream_ss_ir),
            "pred_fdpr_fresh_c0_ir": round(fdpr_fresh_c0_ir),
            "pred_fdpr_fresh_ss_ir": round(fdpr_fresh_ss_ir),
            "pred_fdpr_adapt_c0_ir": round(fdpr_adapt_c0_ir),
            "pred_fdpr_adapt_ss_ir": round(fdpr_adapt_ss_ir),
            "w5_stream_wr_bb": round(w5_stream_wr_bb, 3),
            "pal_stream_wr_bb": round(pal_stream_wr_bb, 3),
            "pal_stream_dram_evict_c0_bb": round(pal_stream_dram_llc_evict_bb, 3),
            "pal_stream_dram_evict_ss_bb": round(pal_stream_dram_ss_bb, 3),
            "m3a_fresh_wr_bb": round(m3a_fresh_wr_bb, 3),
            "m3a_fresh_dram_bb": round(m3a_fresh_dram_bb, 3),
            "fdpr_fresh_wr_c0_bb": round(fdpr_fresh_wr_bb, 3),
            "fdpr_fresh_wr_ss_bb": round(fdpr_fresh_wr_ss_bb, 3),
            "fdpr_fresh_dram_c0_bb": round(fdpr_fresh_dram_bb, 3),
            "fdpr_fresh_dram_ss_bb": round(fdpr_fresh_dram_ss_bb, 3),
            "fdpr_adapt_wr_c0_bb": round(fdpr_adapt_wr_bb, 3),
            "fdpr_adapt_dram_c0_bb": round(fdpr_adapt_dram_bb, 3),
            "out_pages_4k": out_pages, "w5_f9_pages_4k": w5_f9_pages, "fdpr_fresh_pages_4k": fdpr_fresh_pages,
        }
        results.append(rec)

        if obs_w5:
            d1 = obs_d1["cg_net"]["Ir"] / rb
            w3 = obs_m3a["cg_net"]["Ir"] / rb
            w5 = obs_w5["cg_net"]["Ir"] / rb
            w5nm = w5_no_memset_ir / rb
            ps_c0 = pal_slab_stream_ir / rb
            ps_ss = pal_slab_stream_ss_ir / rb
            w3f = w3_fresh_est_ir / rb
            f_c0 = fdpr_fresh_c0_ir / rb
            f_ss = fdpr_fresh_ss_ir / rb
            fa_c0 = fdpr_adapt_c0_ir / rb
            print(
                f"{corp:<12} cb={cb//1024:>4}K (ch={n_ch:>2}) | "
                f"STREAM: 1T={d1:>5.2f} W3={w3:>5.2f} W5={w5:>5.2f} (noMS={w5nm:>5.2f}) -> PAL={ps_c0:>5.2f} ({100*(ps_c0-w5)/w5:>+5.1f}% vs W5, {100*(ps_c0-w5nm)/w5nm:>+5.1f}% vs noMS) "
                f"[SS={ps_ss:>5.2f}]"
            )
            print(
                f"   FRESH: W3f={w3f:>5.2f} -> FD-PR={f_c0:>5.2f} ({100*(f_c0-w3f)/w3f:>+5.1f}%) [SS={f_ss:>5.2f}, {100*(f_ss-w3f)/w3f:>+5.1f}%] "
                f"Adapt={fa_c0:>5.2f} ({100*(fa_c0-w3f)/w3f:>+5.1f}%) | "
                f"WR B/B: stream(W5={w5_stream_wr_bb:.2f}->PAL={pal_stream_wr_bb:.2f}) fresh(W3={m3a_fresh_wr_bb:.2f}->FD-PR={fdpr_fresh_wr_bb:.2f},Ad={fdpr_adapt_wr_bb:.2f})"
            )

    out_p = BASE_DIR / "cfar_v2_forecast.json"
    out_p.write_text(json.dumps(results, indent=2))
    print(f"\nSaved self-calibrated forecast JSON ({len(results)} configs) to {out_p}")

if __name__ == "__main__":
    forecast_all()
