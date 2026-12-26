#!/usr/bin/env python3
"""CP1 analytical price model for Wave 4 Asymmetric Split-Direct Hybrid (t=2, 3, 4).

Reads deterministic Cachegrind component counts (i9-10900K geometry:
I1=32 KiB, D1=32 KiB, LL=20 MiB) from data/cp1_component_cg.json and
corpus/FP statistics from data/cp1_corpus_stats.json.

Zero hardcoded machine paths. Run from repository root or any cwd:
    python3 research/w4_asymmetric_split/price_model.py
"""

from __future__ import annotations

import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
CG_PATH = HERE / "data" / "cp1_component_cg.json"
STATS_PATH = HERE / "data" / "cp1_corpus_stats.json"

CAL_NAMES = ["wd-64", "source-32", "binary-32"]
HELD_NAMES = ["heldout-docs", "heldout-elf-l9", "heldout-logs-l1"]
ALL_NAMES = CAL_NAMES + HELD_NAMES

# Fixed costs measured under Cachegrind + conservative i9-10900K synchronization allowances.
RESOLVE_PHI_CYC = 200_000.0  # ~0.041 ms @ 4.9 GHz (412,704 Ir)
SYNC_CYC = 150_000.0         # ~0.031 ms thread spawn/join + handoff barrier + CRC combine
PHI_SNAP_CYC = 25_000.0      # one 64 KiB memcpy of phi_mid from RingLinear
F_FROZEN = 0.57              # minimax stream-agnostic split fraction (NO corpus sniffing)


def cyc_per_byte(
    a: dict[str, int],
    b: dict[str, int],
    raw: int,
    ipc: float = 2.6,
    bcm_pen: float = 18.0,
    d1mr_pen: float = 12.0,
    d1mw_pen: float = 2.0,
    dlmr_pen: float = 180.0,
    dlmw_pen: float = 30.0,
) -> float:
    d = {k: (a[k] - b[k]) / raw for k in ("Ir", "D1mr", "D1mw", "DLmr", "DLmw", "Bcm")}
    return (
        d["Ir"] / ipc
        + d["Bcm"] * bcm_pen
        + d["D1mr"] * d1mr_pen
        + d["D1mw"] * d1mw_pen
        + d["DLmr"] * dlmr_pen
        + d["DLmw"] * dlmw_pen
    )


def cyc_abs(
    a: dict[str, int],
    b: dict[str, int],
    ipc: float = 2.6,
    bcm_pen: float = 18.0,
    d1mr_pen: float = 12.0,
    d1mw_pen: float = 2.0,
    dlmr_pen: float = 180.0,
    dlmw_pen: float = 30.0,
) -> float:
    return (
        (a["Ir"] - b["Ir"]) / ipc
        + (a["Bcm"] - b["Bcm"]) * bcm_pen
        + (a["D1mr"] - b["D1mr"]) * d1mr_pen
        + (a["D1mw"] - b["D1mw"]) * d1mw_pen
        + (a["DLmr"] - b["DLmr"]) * dlmr_pen
        + (a["DLmw"] - b["DLmw"]) * dlmw_pen
    )


def evaluate(
    cg: dict,
    stats: dict,
    f: float = F_FROZEN,
    ipc: float = 2.6,
    bcm_pen: float = 18.0,
    d1mr_pen: float = 12.0,
    d1mw_pen: float = 2.0,
    dlmr_pen: float = 180.0,
    dlmw_pen: float = 30.0,
    cold_lut: bool = False,
    window_gz_mb: float | None = None,
) -> dict[str, dict[str, float]]:
    lut_new_ir = stats["fixed_ir"]["lut16_nibble_new"]
    lut_c = lut_new_ir / ipc
    out: dict[str, dict[str, float]] = {}

    for name in ALL_NAMES:
        meta = stats["corpora"][name]
        cgn = meta["cg_slice"]
        r = meta["cg_raw_bytes"]
        fgz = meta["gz_bytes"]
        fraw = meta["raw_bytes"]
        cb = meta["ca4c8a7_chunk_bytes"]
        tok_bb = meta["tok_bb"]
        base = cg[cgn]["none"]

        d = cyc_per_byte(cg[cgn]["direct_crc"], base, r, ipc, bcm_pen, d1mr_pen, d1mw_pen, dlmr_pen, dlmw_pen)
        p1 = cyc_per_byte(cg[cgn]["p1"], base, r, ipc, bcm_pen, d1mr_pen, d1mw_pen, dlmr_pen, dlmw_pen)
        p2 = cyc_per_byte(cg[cgn]["p2"], cg[cgn]["p1"], r, ipc, bcm_pen, d1mr_pen, d1mw_pen, dlmr_pen, dlmw_pen)

        f1_raw = cyc_abs(cg[cgn]["finder_1pt"], base, ipc, bcm_pen, d1mr_pen, d1mw_pen, dlmr_pen, dlmw_pen)
        f1 = f1_raw if cold_lut else max(50_000.0, f1_raw - lut_c)
        fm_slice = max(50_000.0, cyc_abs(cg[cgn]["finder_multi"], base, ipc, bcm_pen, d1mr_pen, d1mw_pen, dlmr_pen, dlmw_pen) - lut_c)
        fm_full = fm_slice * (fgz / meta["cg_gz_bytes"])

        # Per-window amortization for bounded super-chunk streaming.
        if window_gz_mb is None:
            eff_raw = float(fraw)
        else:
            w_gz = min(window_gz_mb * 1024 * 1024, float(fgz))
            eff_raw = w_gz * (fraw / fgz)

        t_a = max(f * d, (f1 + PHI_SNAP_CYC) / eff_raw + (1.0 - f) * p1)
        t_b = 0.5 * (1.0 - f) * p2 + (RESOLVE_PHI_CYC + SYNC_CYC) / eff_raw
        t_sd = t_a + t_b

        n_ch = max(1, round(fgz / cb))
        t_m3a = (0.5 * fm_full + 0.5 * n_ch * RESOLVE_PHI_CYC + SYNC_CYC) / fraw + 0.5 * (p1 + p2)

        fm_1m = fm_full * min(1.0, cb / 1_048_576.0)
        n_ch_1m = max(1, round(fgz / 1_048_576.0))
        t_m3a_1m = (0.5 * fm_1m + 0.5 * n_ch_1m * RESOLVE_PHI_CYC + SYNC_CYC) / fraw + 0.5 * (p1 + p2)

        ratio = fraw / fgz
        dram_sd = (1.0 / ratio) + 1.0 + 2.0 * (1.0 - f) * tok_bb
        dram_m3a = (1.0 / ratio) + 1.0 + 2.0 * tok_bb

        r1 = p1 / d
        r2 = p2 / d
        f_opt = p1 / (d + p1)
        out[name] = {
            "d": d,
            "p1": p1,
            "p2": p2,
            "r1": r1,
            "r2": r2,
            "f_opt": f_opt,
            "f1_kc": f1 / 1e3,
            "fm_kc": fm_full / 1e3,
            "t_sd": t_sd,
            "sd_over_d": t_sd / d,
            "t_m3a": t_m3a,
            "sd_over_m3a": t_sd / t_m3a,
            "t_m3a_1m": t_m3a_1m,
            "sd_over_m3a_1m": t_sd / t_m3a_1m,
            "dram_sd": dram_sd,
            "dram_m3a": dram_m3a,
        }
    return out


def main() -> None:
    cg = json.loads(CG_PATH.read_text())
    stats = json.loads(STATS_PATH.read_text())

    nom = evaluate(cg, stats, f=F_FROZEN)
    print(f"=== Frozen Stream-Agnostic f* = {F_FROZEN:.2f} (Nominal i9-10900K Model, Whole-Member) ===")
    print(f"{'corpus':16s} {'d':>6s} {'p1':>6s} {'p2':>6s} {'r1':>5s} {'r2':>5s} {'f_opt':>5s} {'SD':>6s} {'SD/d':>6s} {'m3a':>6s} {'SD/m3a':>7s} {'SD/1M':>6s} {'DRAM':>6s}")
    for name in ALL_NAMES:
        v = nom[name]
        print(
            f"{name:16s} {v['d']:6.3f} {v['p1']:6.3f} {v['p2']:6.3f} {v['r1']:5.3f} {v['r2']:5.3f} "
            f"{v['f_opt']:5.3f} {v['t_sd']:6.3f} {v['sd_over_d']:6.3f} {v['t_m3a']:6.3f} "
            f"{v['sd_over_m3a']:7.3f} {v['sd_over_m3a_1m']:6.3f} {v['dram_sd']:6.3f}"
        )

    # Check frozen 2T price bar gates:
    gate_dir = all(nom[n]["sd_over_d"] <= 0.78 for n in CAL_NAMES)
    gate_src = nom["source-32"]["sd_over_m3a"] <= 0.88
    gate_bin = nom["binary-32"]["sd_over_m3a"] <= 0.88
    gate_wd = nom["wd-64"]["sd_over_m3a"] <= 1.03
    gate_dram = all(nom[n]["dram_sd"] <= 2.2 for n in ALL_NAMES)
    print("\n=== Frozen 2T Price Bar Check ===")
    print(f"  SD/1T_direct <= 0.78 on {{wd-64, source-32, binary-32}}: {'PASS' if gate_dir else 'FAIL'}")
    print(f"  SD/m3a_2T <= 0.88 on source-32 ({nom['source-32']['sd_over_m3a']:.3f}): {'PASS' if gate_src else 'FAIL'}")
    print(f"  SD/m3a_2T <= 0.88 on binary-32 ({nom['binary-32']['sd_over_m3a']:.3f}): {'PASS' if gate_bin else 'FAIL'}")
    print(f"  SD/m3a_2T <= 1.03 on wd-64     ({nom['wd-64']['sd_over_m3a']:.3f}): {'PASS' if gate_wd else 'FAIL'}")
    print(f"  Streaming cold-DRAM <= 2.2 B/B on all 6 corpora:      {'PASS' if gate_dram else 'FAIL'}")
    verdict = "GO" if (gate_dir and gate_src and gate_bin and gate_wd and gate_dram) else "STOP"
    print(f"  VERDICT: {verdict}")


if __name__ == "__main__":
    main()
