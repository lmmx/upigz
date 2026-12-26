#!/usr/bin/env python3
"""CP1 calibrated i9-10900K analytical cost model and frozen 2T price bar evaluator.

Compares apples-to-apples against `m3a_lin_composed` at its optimal `1 MiB` chunk size
(fixing the chunk-size mismatch noticed in `baseline_profiles/ca4c8a7_cachegrind.json`, where
`cg_source-8` was profiled at 64 KiB and `cg_binary-8` at 256 KiB!).
Also reports the `baseline_profiles` numbers for complete transparency.
"""
import json
import os

DIR = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(DIR, "data")
BASE_CG = os.path.join(
    os.environ["UPIGZ_CORPORA"],
    "baseline_profiles",
    "ca4c8a7_cachegrind.json",
)

# True 1 MiB-chunk `m3a_lin_composed` totals (minus `none` from ca4c8a7_cachegrind.json),
# measured directly on `/tmp/w4-targets/baseline-ref/release/upigz_integration_candidate`.
M3A_1M_RAW = {
    "cg_wd-16": dict(Ir=213119635, Dr=55520389, Dw=49346934, D1mr=984558, D1mw=1438889, DLmr=50174, DLmw=336460, Bcm=1548039),
    "cg_source-8": dict(Ir=125529885, Dr=30780790, Dw=25967545, D1mr=539400, D1mw=728834, DLmr=39535, DLmw=186420, Bcm=683009),
    "cg_binary-8": dict(Ir=252012197, Dr=59128179, Dw=37049827, D1mr=742317, D1mw=816777, DLmr=85690, DLmw=206075, Bcm=1357614),
}

# Comet Lake-S (i9-10900K) analytical parameters:
# Central + Optimistic (favorable to decoupled) + Pessimistic (conservative)
MODELS = {
    "central": dict(ipc=2.8, bcm=17.0, d1mr=6.0, d1mw=1.5, coh_line=40.0, dlmr=160.0, dlmw=40.0, sync_cyc=180.0),
    "optimistic": dict(ipc=3.2, bcm=15.0, d1mr=4.0, d1mw=0.5, coh_line=25.0, dlmr=140.0, dlmw=20.0, sync_cyc=100.0),
    "pessimistic": dict(ipc=2.4, bcm=19.0, d1mr=8.0, d1mw=2.0, coh_line=55.0, dlmr=180.0, dlmw=60.0, sync_cyc=300.0),
}

# Matched-scheduler 2T/1T scaling factors on multi-chunk 1 MiB streams
M3A_2T_EFF = {
    "cg_wd-16": 1.918,
    "cg_source-8": 1.880,
    "cg_binary-8": 1.821,
}

SLICE_TO_FULL = {
    "cg_wd-16": "wd-64",
    "cg_source-8": "source-32",
    "cg_binary-8": "binary-32",
}


def cyc_per_byte(d, raw_bytes, m, extra_coh_bytes_per_b=0.0, slabs_per_b=0.0):
    ir = d["Ir"] / raw_bytes
    d1mr = max(0, d["D1mr"]) / raw_bytes
    d1mw = max(0, d["D1mw"]) / raw_bytes
    dlmr = max(0, d["DLmr"]) / raw_bytes
    dlmw = max(0, d["DLmw"]) / raw_bytes
    bcm = max(0, d["Bcm"]) / raw_bytes
    coh_lines = extra_coh_bytes_per_b / 64.0
    return (
        ir / m["ipc"]
        + m["bcm"] * bcm
        + m["d1mr"] * d1mr
        + m["d1mw"] * d1mw
        + m["coh_line"] * coh_lines
        + m["dlmr"] * dlmr
        + m["dlmw"] * dlmw
        + m["sync_cyc"] * slabs_per_b
    )


def main():
    ts = json.load(open(os.path.join(DATA, "cp1_token_stats.json")))
    cg = json.load(open(os.path.join(DATA, "cp1_cachegrind_deltas.json")))
    base = json.load(open(BASE_CG))

    print("=" * 106)
    print("1. PER-BYTE CACHEGRIND COMPONENT BREAKDOWN (apples-to-apples 1 MiB chunks for m3a)")
    print("=" * 106)
    m3a_1m_deltas = {}
    for sl in ["cg_wd-16", "cg_source-8", "cg_binary-8"]:
        raw = ts[sl]["raw_bytes"]
        n0 = base[sl]["none"]
        m3a_d = {
            "Ir": M3A_1M_RAW[sl]["Ir"] - n0["Irefs"],
            "Dr": M3A_1M_RAW[sl]["Dr"] - n0["Drefs_rd"],
            "Dw": M3A_1M_RAW[sl]["Dw"] - n0["Drefs_wr"],
            "D1mr": M3A_1M_RAW[sl]["D1mr"] - n0["D1misses_rd"],
            "D1mw": M3A_1M_RAW[sl]["D1mw"] - n0["D1misses_wr"],
            "DLmr": M3A_1M_RAW[sl]["DLmr"] - n0["LLdmisses_rd"],
            "DLmw": M3A_1M_RAW[sl]["DLmw"] - n0["LLdmisses_wr"],
            "Bcm": M3A_1M_RAW[sl]["Bcm"] - n0["Mispredicts"],
        }
        m3a_1m_deltas[sl] = m3a_d
        print(f"\n--- {sl} (raw={raw:,} B, ratio={ts[sl]['ratio']:.3f}, tokB/B={ts[sl]['tok_bytes_per_raw']:.4f}) ---")
        print(f"{'component':<22} {'Ir/B':>6} {'Dr/B':>6} {'Dw/B':>6} {'D1mr/B':>7} {'D1mw/B':>7} {'DLmr/B':>7} {'DLmw/B':>7} {'Bcm/B':>7}")
        for lbl, d in [
            ("direct_u8", cg[sl]["direct_u8"]),
            ("direct_u8_crc", cg[sl]["direct_u8_crc"]),
            ("crc_only", cg[sl]["crc_only"]),
            ("parse_vec", cg[sl]["parse_vec"]),
            ("parse_slab_16k", cg[sl]["parse_slab_16k"]),
            ("parse_slab_64k", cg[sl]["parse_slab_64k"]),
            ("parse_slab_128k", cg[sl]["parse_slab_128k"]),
            ("replay_16k", cg[sl]["replay_16k"]),
            ("replay_64k", cg[sl]["replay_64k"]),
            ("replay_128k", cg[sl]["replay_128k"]),
            ("m3a_finder_1M", cg[sl]["m3a_finder"]),
            ("m3a_p1_1M", cg[sl]["m3a_p1"]),
            ("m3a_p2_1M", cg[sl]["m3a_p2"]),
            ("m3a_lin_comp_1M_tot", m3a_d),
        ]:
            print(
                f"{lbl:<22} {d['Ir']/raw:6.2f} {d['Dr']/raw:6.2f} {d['Dw']/raw:6.2f} "
                f"{d['D1mr']/raw:7.4f} {d['D1mw']/raw:7.4f} "
                f"{d['DLmr']/raw:7.5f} {d['DLmw']/raw:7.5f} {d['Bcm']/raw:7.4f}"
            )

    print("\n" + "=" * 106)
    print("2. CALIBRATED i9-10900K MODEL vs TRUE 1 MiB 2T m3a_lin_composed & 1T direct_u8_crc")
    print("=" * 106)
    summary = {"note": "m3a_lin_composed normalized to optimal 1 MiB chunks on all 3 slices"}
    for model_name in ["central", "optimistic", "pessimistic"]:
        m = MODELS[model_name]
        summary[model_name] = {}
        print(f"\n### Model: {model_name} {m}")
        print(
            f"{'slice':<12} {'slab':<5} {'1T_dir':>6} {'2T_m3a':>6} {'T_p':>6} {'T_r':>6} "
            f"{'2T_dec':>6} {'dec/dir':>7} {'dec/m3a':>7} {'2T_crc':>6} {'crc/dir':>7} {'DRAM_1x':>7} {'DRAM_2x':>7} {'bar?'}"
        )
        for sl in ["cg_wd-16", "cg_source-8", "cg_binary-8"]:
            raw = ts[sl]["raw_bytes"]
            full_name = SLICE_TO_FULL[sl]
            tok_b = ts[full_name]["tok_bytes_per_raw"]
            ratio = ts[full_name]["ratio"]

            c_dir = cyc_per_byte(cg[sl]["direct_u8_crc"], raw, m)
            c_m3a_1t = cyc_per_byte(m3a_1m_deltas[sl], raw, m)
            c_m3a_2t = c_m3a_1t / M3A_2T_EFF[sl]
            c_m3a_2t_ideal = c_m3a_1t / 2.0

            slabs_crc = 1.0 / 65536.0
            c_crc_c0 = cyc_per_byte(cg[sl]["direct_u8"], raw, m, extra_coh_bytes_per_b=0.0, slabs_per_b=slabs_crc)
            c_crc_c1 = cyc_per_byte(cg[sl]["crc_only"], raw, m, extra_coh_bytes_per_b=1.0, slabs_per_b=slabs_crc)
            c_crc_2t = max(c_crc_c0, c_crc_c1)

            summary[model_name][sl] = {
                "full_corpus": full_name,
                "c_1t_direct_u8_crc": round(c_dir, 4),
                "c_1t_m3a_1m": round(c_m3a_1t, 4),
                "c_2t_m3a_1m": round(c_m3a_2t, 4),
                "c_2t_m3a_1m_ideal": round(c_m3a_2t_ideal, 4),
                "c_2t_crc_offload": round(c_crc_2t, 4),
                "slabs": {},
            }

            for tag, cmds_cap in [("16k", 16384), ("64k", 65536), ("128k", 131072)]:
                lits_cap = cmds_cap * 4
                slabs_per_b = max(
                    ts[full_name]["cmds_per_raw"] / cmds_cap,
                    ts[full_name]["lits_per_raw"] / lits_cap,
                )
                meta_b = slabs_per_b * 64.0
                l2_spill_factor = 1.0 if tag == "16k" else (1.5 if tag == "64k" else 2.0)
                t_p = cyc_per_byte(
                    cg[sl][f"parse_slab_{tag}"],
                    raw,
                    m,
                    extra_coh_bytes_per_b=0.0 if tag == "16k" else tok_b * (l2_spill_factor - 1.0),
                    slabs_per_b=slabs_per_b,
                )
                t_r = cyc_per_byte(
                    cg[sl][f"replay_{tag}"],
                    raw,
                    m,
                    extra_coh_bytes_per_b=tok_b + meta_b,
                    slabs_per_b=slabs_per_b,
                )
                c_dec_2t = max(t_p, t_r)
                r_dir = c_dec_2t / c_dir
                r_m3a = c_dec_2t / c_m3a_2t
                dram_1x = (1.0 / ratio) + 1.0 + tok_b + meta_b
                dram_2x = (1.0 / ratio) + 1.0 + 2.0 * (tok_b + meta_b)
                pass_bar = (
                    r_dir <= 0.78
                    and dram_1x <= 2.2
                    and ((sl == "cg_wd-16" and r_m3a <= 1.03) or (sl != "cg_wd-16" and r_m3a <= 0.88))
                )
                print(
                    f"{sl:<12} {tag:<5} {c_dir:6.2f} {c_m3a_2t:6.2f} {t_p:6.2f} {t_r:6.2f} "
                    f"{c_dec_2t:6.2f} {r_dir:6.3f}x {r_m3a:6.3f}x {c_crc_2t:6.2f} {c_crc_2t/c_dir:6.3f}x "
                    f"{dram_1x:7.3f} {dram_2x:7.3f} {'PASS' if pass_bar else 'FAIL'}"
                )
                summary[model_name][sl]["slabs"][tag] = {
                    "t_parse": round(t_p, 4),
                    "t_replay_crc": round(t_r, 4),
                    "c_2t_decoupled": round(c_dec_2t, 4),
                    "ratio_vs_1t_direct": round(r_dir, 4),
                    "ratio_vs_2t_m3a": round(r_m3a, 4),
                    "ratio_vs_2t_m3a_ideal": round(c_dec_2t / c_m3a_2t_ideal, 4),
                    "dram_1x_hitm": round(dram_1x, 4),
                    "dram_2x_rt": round(dram_2x, 4),
                    "pass_bar": pass_bar,
                    "bottleneck": "producer" if t_p >= t_r else "consumer",
                }

    print("\n" + "=" * 106)
    print("3. PRODUCER ABLATION: Vec::push vs Pre-sized 16K Slab (central model)")
    print("=" * 106)
    for sl in ["cg_wd-16", "cg_source-8", "cg_binary-8"]:
        raw = ts[sl]["raw_bytes"]
        dv = cg[sl]["parse_vec"]
        ds = cg[sl]["parse_slab_16k"]
        cv = cyc_per_byte(dv, raw, MODELS["central"])
        cs = cyc_per_byte(ds, raw, MODELS["central"])
        print(
            f"  {sl:<12} vec: {dv['Ir']/raw:6.2f} Ir/B, {dv['D1mr']/raw:.4f} D1mr/B, {dv['DLmw']/raw:.5f} DLmw/B, {cv:5.2f} cyc/B | "
            f"slab16k: {ds['Ir']/raw:6.2f} Ir/B, {ds['D1mr']/raw:.4f} D1mr/B, {ds['DLmw']/raw:.5f} DLmw/B, {cs:5.2f} cyc/B | "
            f"delta={(cs/cv - 1)*100:+.1f}%"
        )

    print("\n" + "=" * 106)
    print("4. CROSSOVER ANALYSIS: Stream-agnostic parameter `tokB/B` (and avg match len)")
    print("=" * 106)
    for sl in ["cg_wd-16", "cg_source-8", "cg_binary-8"]:
        fn = SLICE_TO_FULL[sl]
        c = summary["central"][sl]
        s16 = c["slabs"]["16k"]
        print(
            f"  {fn:<10} ratio={ts[fn]['ratio']:.2f} avg_mlen={ts[fn]['avg_match_len']:5.2f} tokB/B={ts[fn]['tok_bytes_per_raw']:.4f} | "
            f"2T_dec/1T_dir={s16['ratio_vs_1t_direct']:.3f}x  2T_dec/2T_m3a={s16['ratio_vs_2t_m3a']:.3f}x  "
            f"DRAM_1x={s16['dram_1x_hitm']:.3f}  DRAM_2x={s16['dram_2x_rt']:.3f}  bn={s16['bottleneck']}"
        )

    print("\n" + "=" * 106)
    print("5. FROZEN 2T PRICE BAR VERDICT (central i9-10900K model vs 1 MiB m3a_lin_composed)")
    print("=" * 106)
    any_pass_all = False
    for tag in ["16k", "64k", "128k"]:
        ok_wd = summary["central"]["cg_wd-16"]["slabs"][tag]["pass_bar"]
        ok_src = summary["central"]["cg_source-8"]["slabs"][tag]["pass_bar"]
        ok_bin = summary["central"]["cg_binary-8"]["slabs"][tag]["pass_bar"]
        all_ok = ok_wd and ok_src and ok_bin
        any_pass_all = any_pass_all or all_ok
        print(
            f"  slab={tag:<4} wd-16={'PASS' if ok_wd else 'FAIL'}  "
            f"source-8={'PASS' if ok_src else 'FAIL'}  "
            f"binary-8={'PASS' if ok_bin else 'FAIL'}  => {'ALL PASS' if all_ok else 'FAIL'}"
        )

    verdict = "GO" if any_pass_all else "STOP"
    print(f"\n>>> CP1 VERDICT: {verdict} <<<")
    summary["verdict"] = verdict
    with open(os.path.join(DATA, "cp1_price_model.json"), "w") as f:
        json.dump(summary, f, indent=2)


if __name__ == "__main__":
    main()
