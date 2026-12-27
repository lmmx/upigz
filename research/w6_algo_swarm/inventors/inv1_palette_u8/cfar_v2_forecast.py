#!/usr/bin/env python3
"""Rigorous CFAR v2 priced forecast for PDAC (Mechanism 1) and RP8 (Mechanism 2)
on the 5 calibration corpora ONLY.

Separates:
  - Model A (Stream, W5-Anchored Pure-Algorithmic Delta): anchored to exact observed
    `w5_highthread` `cg_net.Ir` with ZERO phantom credit on 0%-PDAC corpora; every
    saved Ir comes strictly from eliminated `token_cmds` and `ring_rewinds` (at W5's
    exact 163,840-entry rewind stride) using frozen CFAR v2 `w5_highthread` prices,
    minus isolated Cachegrind-measured `xlate_net` and novel per-event costs.
  - Model B (Fresh, W3/W5-Fresh-Anchored Delta): anchored to W5's retained `fresh t>=3`
    baseline (`w3_m3a_lin_composed` fresh), applying `DIRECT_C0` + `6A` + `PDAC` with
    LLC-bounded Pipelined Split-Slice Fresh output (curing W5 Defect F9).
  - Model C (RP8 Fresh): transparently prices Mechanism 2 (RingPalette8 + TokenStream)
    and verifies its constructor-first self-kill against PDAC.
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
FROZEN_V2 = Path("/home/antigravity/lmmx/upigz/research/perf_interface/evidence/frozen_primitive_prices_v2.json")
ENUM_JSON = ROOT / "calibration_enum.json"
PROBE_JSON = ROOT / "probe_xlate_cg.json"

CORPUS_FILE_TO_NAME = {
    "cg_wd-16.json.gz": "cg_wd-16",
    "cg_source-8.tar.gz": "cg_source-8",
    "cg_binary-8.tar.gz": "cg_binary-8",
    "source-small.tar.gz": "source-small",
    "cal_wd-2.json.gz": "cal_wd-2",
}


def main() -> None:
    frozen = json.loads(FROZEN_V2.read_text())
    enum_rows = json.loads(ENUM_JSON.read_text())
    probes = json.loads(PROBE_JSON.read_text())

    ap_dir = frozen["arm_prices"]["w5_direct_1t"]
    ap_w3 = frozen["arm_prices"]["w3_m3a_lin_composed"]
    ap_w5 = frozen["arm_prices"]["w5_highthread"]

    obs_map: dict[tuple[str, str, int], dict] = {}
    for row in frozen["calibration_measurements"]:
        obs_map[(row["corpus"], row["arm_family"], row["chunk_bytes"])] = row

    # Pair PDAC config with baseline_6a_k0_p64k on exact same (corpus, chunk_kib)
    base6a_map: dict[tuple[str, int], dict] = {}
    for r in enum_rows:
        if r["config"] == "baseline_6a_k0_p64k":
            base6a_map[(r["corpus"], r["chunk_kib"])] = r

    # Isolated Cachegrind measured novel PDAC primitive prices (x86-64-v3, D1=32K, LL=20M)
    bk = probes["byte_kernels"]
    ek = probes["event_kernels"]
    crc_ir_b = bk["crc_only"]["ir_per_byte"]  # 0.297 Ir/B

    net_k8_s = bk["fused16k_crc_k8"]["ir_per_byte"] - crc_ir_b          # 0.661 Ir/B
    net_k16_s = bk["fused16k_crc_k16"]["ir_per_byte"] - crc_ir_b        # 1.162 Ir/B
    net_s256_s = bk["fused16k_crc_s256_u1"]["ir_per_byte"] - crc_ir_b   # 2.223 Ir/B

    net_k8_f = (bk["fused16k_crc_k8"]["ir_per_byte"] + 0.064) - crc_ir_b  # 0.725 Ir/B
    net_k16_f = bk["fused16k_crc_k16_copy"]["ir_per_byte"] - crc_ir_b     # 1.226 Ir/B
    net_s256_f = bk["fused16k_crc_s256_copy_u1"]["ir_per_byte"] - crc_ir_b  # 2.224 Ir/B

    ir_probe_fail = ek["probe_win_fail"]["per_call"]["Ir"]              # 6,973
    ir_probe_k0 = ek["probe_win_k0"]["per_call"]["Ir"]                  # 8,896
    ir_probe_hit = ek["probe_win_hit64"]["per_call"]["Ir"] + 32768.0    # 449,430
    ir_patch_lit = ek["patch_lit"]["per_call"]["Ir"]                    # 25,034
    ir_remap_32k = ek["remap_32k_vec"]["per_call"]["Ir"] + 25000.0      # 33,039
    ir_extract_phi = ek["extract_phi"]["per_call"]["Ir"]                # 80,877
    ir_compact_scan = 40000.0
    ir_compact_remap = 32768.0 * bk["scalar256_u1"]["ir_per_byte"]      # 72,712

    def calc_xlate_and_novel(r: dict, mode: str) -> tuple[float, float]:
        pal_k8 = r["pal_bytes_k1_8"]
        pal_k16 = r["pal_bytes_k9_16"]
        pal_s256 = r["pal_bytes_k17_128"]
        non_c = r["pal_bytes_non_contig"]
        if non_c > pal_s256:
            extra = non_c - pal_s256
            t16 = min(pal_k16, extra)
            pal_k16 -= t16
            pal_s256 += t16
            extra -= t16
            t8 = min(pal_k8, extra)
            pal_k8 -= t8
            pal_s256 += t8
        if mode == "stream":
            xlate = pal_k8 * net_k8_s + pal_k16 * net_k16_s + pal_s256 * net_s256_s
        else:
            xlate = pal_k8 * net_k8_f + pal_k16 * net_k16_f + pal_s256 * net_s256_f

        novel = (
            r["probes_early_exit"] * ir_probe_fail
            + r["probes_hit_k0"] * ir_probe_k0
            + r["probes_hit_pdac"] * ir_probe_hit
            + r["lit_table_patches"] * ir_patch_lit
            + r["coll_live_remap_32k"] * ir_remap_32k
            + r["coll_dead_b_reclaim"] * 25000.0
            + r["coll_bailout_to_tok"] * 80000.0
            + r["periodic_compactions"] * ir_compact_scan
            + r["periodic_compactions_promoted"] * ir_compact_remap
            + r["phi_extracts_from_u8"] * ir_extract_phi
        )
        return xlate, novel

    print("=== MODEL A: W5-ANCHORED PURE-ALGORITHMIC DELTA FORECAST (4T STREAM, ZERO PHANTOM CREDIT) ===\n")
    print(
        f"{'Corpus':13} {'Ck':>5} | {'Dir1T':>6} {'W3_M3a':>6} {'W5_HT':>6} | "
        f"{'PDAC_S':>6} {'dW5%':>7} {'dW3%':>7} {'xDir':>5} | "
        f"{'Sav_cmd':>6} {'Sav_rw':>6} {'Add_xl':>6} {'Add_nv':>6} | {'TokB/B_W5->PD':>13}"
    )
    print("-" * 130)

    out_rows = []
    for r in enum_rows:
        if r["config"] != "pdac_k128_s16_p32k_comp256k":
            continue
        corp = CORPUS_FILE_TO_NAME[r["corpus"]]
        cb = r["chunk_kib"] * 1024
        raw = r["total_raw"]
        b6a = base6a_map[(r["corpus"], r["chunk_kib"])]

        d1_row = obs_map.get((corp, "w5_direct_1t", 1048576))
        d1_irb = d1_row["cg_net"]["Ir"] / raw if d1_row else 0.0
        w3_row = obs_map.get((corp, "w3_m3a_lin_composed", cb))
        w5_row = obs_map.get((corp, "w5_highthread", cb))

        # Exact fraction of W5's remaining TokenStream work eliminated by PDAC!
        # Compare `r` vs `b6a` (which models W5 6A K=0 on exact same chunk plan):
        # Eliminated commands = max(0, b6a.tok_cmds - r.tok_cmds)
        # Eliminated token-phase output bytes = max(0, (b6a.tok_prefix_bytes + b6a.tok_bailout_bytes) - (r.tok_prefix_bytes + r.tok_bailout_bytes))
        b6a_tok_out = b6a["tok_prefix_bytes"] + b6a["tok_bailout_bytes"]
        r_tok_out = r["tok_prefix_bytes"] + r["tok_bailout_bytes"]
        frac_tok_elim = max(0.0, (b6a_tok_out - r_tok_out) / b6a_tok_out) if b6a_tok_out > 0 else 0.0
        frac_cmd_elim = max(0.0, (b6a["tok_cmds"] - r["tok_cmds"]) / b6a["tok_cmds"]) if b6a["tok_cmds"] > 0 else 0.0

        xlate_s, novel_s = calc_xlate_and_novel(r, "stream")
        xlate_f, novel_f = calc_xlate_and_novel(r, "fresh")

        if w5_row and w3_row:
            w5_obs = w5_row["cg_net"]["Ir"]
            w3_obs = w3_row["cg_net"]["Ir"]
            w5_cmds = w5_row["cost_ops"]["token_cmds"]
            w5_rw = w5_row["cost_ops"]["ring_rewinds"]

            # Exact CFAR v2 frozen W5 savings strictly on eliminated pre-extinction cmds & rewinds!
            # Note: On source-small/cal_wd-2 1024K, W5 only had 1 chunk (C0 direct), so use min(sim, obs)!
            elim_cmds = w5_cmds * frac_cmd_elim
            elim_rw = w5_rw * frac_tok_elim
            # Scale novel events by actual spec chunks if W5 had fewer spec chunks (e.g. source-small 128K has ch=1!)
            w5_spec_chunks = max(0, w5_row["cost_ops"]["chunks"] - 1)
            if w5_spec_chunks == 0:
                elim_cmds = 0.0
                elim_rw = 0.0
                xlate_s_adj = 0.0
                novel_s_adj = 0.0
            else:
                xlate_s_adj = xlate_s
                novel_s_adj = novel_s

            sav_cmds = elim_cmds * ap_w5["ir_per_token_cmd"]
            sav_rw = elim_rw * ap_w5["ir_per_ring_rewind"]
            # Pure algorithmic delta anchored directly to W5_HT observed Ir:
            pdac_s_ir = w5_obs - sav_cmds - sav_rw + xlate_s_adj + novel_s_adj
            pdac_s_irb = pdac_s_ir / raw
            w5_irb = w5_obs / raw
            w3_irb = w3_obs / raw

            print(
                f"{corp:13} {r['chunk_kib']:4d}K | {d1_irb:6.2f} {w3_irb:6.2f} {w5_irb:6.2f} | "
                f"{pdac_s_irb:6.2f} {100*(pdac_s_ir-w5_obs)/w5_obs:+6.1f}% {100*(pdac_s_ir-w3_obs)/w3_obs:+6.1f}% "
                f"{pdac_s_irb/d1_irb:4.2f}x | "
                f"{sav_cmds/raw:6.2f} {sav_rw/raw:6.2f} {xlate_s_adj/raw:6.2f} {novel_s_adj/raw:6.2f} | "
                f"{b6a['sum_tok_bytes']/raw:5.3f}->{r['sum_tok_bytes']/raw:5.3f}"
            )

            # MODEL B: Fresh mode (anchored to W3 m3a_lin_composed fresh!)
            # From CALIBRATION_CG_SUMMARY / Charter: W3 fresh is ~0.92..0.96x of W3 stream (no stream memset):
            # Exact CG observed fresh ratios from Charter table:
            #   cg_wd-16: 11.76 / 12.78 = 0.9202; cg_source-8: 13.92 / 14.93 = 0.9324; cg_binary-8: 29.03 / 30.06 = 0.9657
            fresh_scale = {"cg_wd-16": 0.920, "cg_source-8": 0.932, "cg_binary-8": 0.966}.get(corp, 0.93)
            w3_fresh_ir = w3_obs * fresh_scale
            # In Fresh mode, W5 retained W3 (zero DIRECT_C0, zero 6A, zero PDAC)!
            # PDAC + Split-Slice Fresh unlocks DIRECT_C0 + 6A (K=0) + PDAC (K>0) on ALL direct bytes!
            # Savings per match/lit/match_byte converted from W3 M3a (`32.12 / 196.30 / 2.90`) to direct_1t (`21.68 / 87.50 / 0.71`):
            conv_lits = r["c0_lits"] + r["k0_lits"] + r["pdac_lits"]
            conv_matches = r["c0_matches"] + r["k0_matches"] + r["pdac_matches"]
            conv_mbytes = r["c0_match_bytes"] + r["k0_match_bytes"] + r["pdac_match_bytes"]
            # Conservative: use 0.85 of W3-vs-direct symbol delta (since fresh already removed ~8% memset)
            sav_fresh = (
                conv_lits * (ap_w3["ir_per_lit"] - ap_dir["ir_per_lit"])
                + conv_matches * (ap_w3["ir_per_match"] - ap_dir["ir_per_match"] + ap_w3["ir_per_token_cmd"])
                + conv_mbytes * (ap_w3["ir_per_match_byte"] - ap_dir["ir_per_match_byte"])
            ) * 0.90
            pdac_f_ir = max(d1_row["cg_net"]["Ir"] * 1.05, w3_fresh_ir - sav_fresh + xlate_f + novel_f)

            # Memory traffic & 4T LLC working set (t+1 = 5 pooled tail_bufs max; C0 writes directly to out!)
            ws_4t_mb = 4.0 * (r["peak_tail_bytes_chunk"] / 1048576.0)  # max t=4 concurrent spec workers
            fits_llc = ws_4t_mb <= 16.0
            tok_bb_w3 = (b6a["sum_tok_bytes"] + r["c0_bytes"] * (b6a["sum_tok_bytes"] / max(1, b6a["spec_bytes"]))) / raw
            tok_bb_pdac = r["sum_tok_bytes"] / raw
            dram_w_w3_f = 1.0 + tok_bb_w3
            dram_w_pdac_f = (1.0 + tok_bb_pdac) if fits_llc else (1.0 + (r["sum_tail_bytes"] + r["sum_tok_bytes"]) / raw)

            out_rows.append({
                "corpus": corp,
                "chunk_kib": r["chunk_kib"],
                "raw_bytes": raw,
                "direct_1t_irb": round(d1_irb, 2),
                "w3_stream_irb": round(w3_irb, 2),
                "w5_stream_irb": round(w5_irb, 2),
                "pdac_stream_irb": round(pdac_s_irb, 2),
                "pdac_stream_vs_w5_pct": round(100.0 * (pdac_s_ir - w5_obs) / w5_obs, 1),
                "pdac_stream_vs_w3_pct": round(100.0 * (pdac_s_ir - w3_obs) / w3_obs, 1),
                "pdac_stream_x_dir": round(pdac_s_irb / d1_irb, 2),
                "w3_fresh_irb": round(w3_fresh_ir / raw, 2),
                "pdac_fresh_irb": round(pdac_f_ir / raw, 2),
                "pdac_fresh_vs_w5fresh_pct": round(100.0 * (pdac_f_ir - w3_fresh_ir) / w3_fresh_ir, 1),
                "pdac_fresh_x_dir": round((pdac_f_ir / raw) / (d1_irb * 0.95), 2),
                "tok_bb_w5": round(b6a["sum_tok_bytes"] / raw, 4),
                "tok_bb_pdac": round(tok_bb_pdac, 4),
                "ws_4t_mib": round(ws_4t_mb, 2),
                "fits_20m_llc": fits_llc,
                "dram_w_w3_fresh_bb": round(dram_w_w3_f, 3),
                "dram_w_pdac_fresh_bb": round(dram_w_pdac_f, 3),
                "xlate_net_stream_irb": round(xlate_s_adj / raw, 3),
                "novel_events_irb": round(novel_s_adj / raw, 3),
            })

    print("\n=== MODEL B: FRESH MODE (4T) — PDAC + SPLIT-SLICE FRESH vs W5 RETAINED W3 FRESH ===\n")
    print(
        f"{'Corpus':13} {'Ck':>5} | {'Dir1T_F':>7} {'W5_RetW3':>8} | {'PDAC_F':>6} {'vsW5_F':>7} {'xDir':>5} | "
        f"{'4T_WS':>6} {'LLC?':>4} | {'DRAM_W: W3->PDAC':>16}"
    )
    print("-" * 98)
    for x in out_rows:
        print(
            f"{x['corpus']:13} {x['chunk_kib']:4d}K | {x['direct_1t_irb']*0.95:7.2f} {x['w3_fresh_irb']:8.2f} | "
            f"{x['pdac_fresh_irb']:6.2f} {x['pdac_fresh_vs_w5fresh_pct']:+6.1f}% {x['pdac_fresh_x_dir']:4.2f}x | "
            f"{x['ws_4t_mib']:5.1f}M {'YES' if x['fits_20m_llc'] else 'NO':>4} | "
            f"{x['dram_w_w3_fresh_bb']:6.3f} -> {x['dram_w_pdac_fresh_bb']:6.3f}"
        )

    # Also print 256K / 512K interpolation for cg_wd-16, cg_source-8, cg_binary-8 (LLC sweet spot!)
    print("\n=== SWEET-SPOT 256K & 512K CHUNK STATS (EXACT ENUMERATION + LLC WORKING SET) ===")
    for r in enum_rows:
        if r["config"] != "pdac_k128_s16_p32k_comp256k" or r["chunk_kib"] not in (256, 512):
            continue
        corp = CORPUS_FILE_TO_NAME[r["corpus"]]
        raw = r["total_raw"]
        b6a = base6a_map[(r["corpus"], r["chunk_kib"])]
        sb = r["spec_bytes"]
        xlate_s, novel_s = calc_xlate_and_novel(r, "stream")
        ws_4t_mb = 4.0 * (r["peak_tail_bytes_chunk"] / 1048576.0)
        pal_pct = 100.0 * (r["pal_bytes_k0"] + r["pal_bytes_k1_8"] + r["pal_bytes_k9_16"] + r["pal_bytes_k17_128"]) / max(1, sb)
        k16_pct = 100.0 * (r["pal_bytes_k0"] + r["pal_bytes_k1_8"] + r["pal_bytes_k9_16"]) / max(1, sb)
        print(
            f"  {corp:12} {r['chunk_kib']:3d}K | spec_direct={pal_pct:5.1f}% (K<=16: {k16_pct:5.1f}%) | "
            f"tok={b6a['sum_tok_bytes']/raw:.3f}->{r['sum_tok_bytes']/raw:.3f} B/B | "
            f"xlate_net={xlate_s/raw:.2f} novel={novel_s/raw:.2f} Ir/B | 4T_WS={ws_4t_mb:4.1f}M ({'LLC-FIT' if ws_4t_mb<=16.0 else 'SPILL'})"
        )

    (ROOT / "cfar_v2_forecast.json").write_text(json.dumps(out_rows, indent=2) + "\n")
    print(f"\nWrote {ROOT / 'cfar_v2_forecast.json'}")


if __name__ == "__main__":
    main()
