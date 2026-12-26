#!/usr/bin/env python3
"""CP1 analytical forecast for Wave 5 Low-Thread Composition (1T & 2T).

Computes:
1. L2-shifted optimal split ratio f* = p1 / (d + p1) for Split-Direct 2T,
   both without 6A extinction (no-6A) and with 6A extinction on Core 1's suffix.
2. Minimax sweep over f in {0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67}.
3. Analytical B(2) size-based bypass crossover over compressed_bytes in
   {32K, 64K, 128K, 256K, 512K, 1M, 2M} for direct_1t (L2+L4) vs split_direct_2t.
4. Decoupled-SPSC 2T forecast with bounded-spin atomic ring vs Split-Direct 2T.

All baseline component numbers are transcribed verbatim from verified W4
Cachegrind JSONs (I1=32K, D1=32K, LL=20M, x86-64-v3, lto=fat, cgu=1).
"""

from __future__ import annotations

import json
import math
from pathlib import Path

# Verified W4 component deltas per uncompressed byte (nominal i9-10900K model):
#   cyc = Ir/2.6 + 18*Bcm + 12*D1mr + 2*D1mw + 180*DLmr + 30*DLmw
# Sources:
#   - w4-asymmetric-split: data/cp1_component_cg.json (d0, p1, p2, f1_ir, ratio)
#   - w4-safe-kernel-bce:  data/cachegrind_matrix_final.json (l2_Ir_fac, l2_cyc_fac)
#   - w4-hybrid-extinction-m3a: data/cachegrind.json (m3a_6a_ir_fac)
#   - w4-decoupled-pipeline: data/cp3_cachegrind.json (prod_ir, cons_ir, prod_bcm, cons_bcm_cp1)
COMPONENTS = {
    "cg_wd-16": {
        "split": "cal",
        "raw_bytes": 16_706_190,
        "ratio": 6.9635,
        "d0_cyc": 4.083,
        "p1_cyc": 5.247,
        "p2_cyc": 2.386,
        "d0_ir": 5.900,
        "p1_ir": 8.757,
        "p2_ir": 2.716,
        "l2_ir_fac": 0.8770,
        "l2_cyc_fac": 0.9272,
        "p2_l2_fac": 0.90,
        "f1_ir": 2_320_000,      # includes Lut16Nibble::new() = 2.13M on cold start
        "f1_warm_ir": 190_000,   # amortized OnceLock<Lut16Nibble>
        "six_a_ir_fac": 0.8631,
        "six_a_p1_fac": 0.90,
        "six_a_p2_fac": 0.65,
        "dec_prod_ir": 5.28,
        "dec_cons_ir": 4.16,
        "dec_prod_bcm": 0.0417,
        "dec_cons_bcm": 0.0220,
    },
    "cg_source-8": {
        "split": "cal",
        "raw_bytes": 8_388_608,
        "ratio": 6.2924,
        "d0_cyc": 4.272,
        "p1_cyc": 5.501,
        "p2_cyc": 2.920,
        "d0_ir": 6.718,
        "p1_ir": 9.554,
        "p2_ir": 3.922,
        "l2_ir_fac": 0.8285,
        "l2_cyc_fac": 0.8890,
        "p2_l2_fac": 0.85,
        "f1_ir": 4_710_000,
        "f1_warm_ir": 2_570_000,
        "six_a_ir_fac": 0.7097,
        "six_a_p1_fac": 0.76,
        "six_a_p2_fac": 0.45,
        "dec_prod_ir": 5.64,
        "dec_cons_ir": 5.85,
        "dec_prod_bcm": 0.0345,
        "dec_cons_bcm": 0.0167,
    },
    "cg_binary-8": {
        "split": "cal",
        "raw_bytes": 8_388_608,
        "ratio": 2.3961,
        "d0_cyc": 8.998,
        "p1_cyc": 11.342,
        "p2_cyc": 4.801,
        "d0_ir": 14.939,
        "p1_ir": 20.766,
        "p2_ir": 7.357,
        "l2_ir_fac": 0.8506,
        "l2_cyc_fac": 0.9017,
        "p2_l2_fac": 0.86,
        "f1_ir": 6_820_000,
        "f1_warm_ir": 4_680_000,
        "six_a_ir_fac": 0.7029,
        "six_a_p1_fac": 0.74,
        "six_a_p2_fac": 0.35,
        "dec_prod_ir": 13.84,
        "dec_cons_ir": 10.60,
        "dec_prod_bcm": 0.1137,
        "dec_cons_bcm": 0.0225,
    },
    "cg_heldout-docs-8": {
        "split": "heldout",
        "raw_bytes": 8_388_608,
        "ratio": 2.4150,
        "d0_cyc": 5.128,
        "p1_cyc": 7.111,
        "p2_cyc": 3.300,
        "d0_ir": 9.049,
        "p1_ir": 13.956,
        "p2_ir": 3.122,
        "l2_ir_fac": 0.8970,
        "l2_cyc_fac": 0.9223,
        "p2_l2_fac": 0.90,
        "f1_ir": 4_630_000,
        "f1_warm_ir": 2_500_000,
        "six_a_ir_fac": 0.7168,
        "six_a_p1_fac": 0.76,
        "six_a_p2_fac": 0.35,
        "dec_prod_ir": 9.21,
        "dec_cons_ir": 4.68,
        "dec_prod_bcm": 0.0337,
        "dec_cons_bcm": 0.0200,
    },
    "cg_heldout-elf-l9-8": {
        "split": "heldout",
        "raw_bytes": 8_388_608,
        "ratio": 3.3302,
        "d0_cyc": 6.150,
        "p1_cyc": 7.878,
        "p2_cyc": 3.580,
        "d0_ir": 10.364,
        "p1_ir": 14.964,
        "p2_ir": 4.548,
        "l2_ir_fac": 0.9006,
        "l2_cyc_fac": 0.9305,
        "p2_l2_fac": 0.90,
        "f1_ir": 2_910_000,
        "f1_warm_ir": 780_000,
        "six_a_ir_fac": 0.7045,
        "six_a_p1_fac": 0.75,
        "six_a_p2_fac": 0.35,
        "dec_prod_ir": 9.82,
        "dec_cons_ir": 6.57,
        "dec_prod_bcm": 0.0591,
        "dec_cons_bcm": 0.0220,
    },
    "cg_heldout-logs-l1-8": {
        "split": "heldout",
        "raw_bytes": 8_388_608,
        "ratio": 3.9855,
        "d0_cyc": 6.008,
        "p1_cyc": 8.187,
        "p2_cyc": 4.262,
        "d0_ir": 11.281,
        "p1_ir": 15.422,
        "p2_ir": 6.758,
        "l2_ir_fac": 0.8160,
        "l2_cyc_fac": 0.8592,
        "p2_l2_fac": 0.85,
        "f1_ir": 12_500_000,
        "f1_warm_ir": 10_370_000,
        "six_a_ir_fac": 0.8164,
        "six_a_p1_fac": 0.86,
        "six_a_p2_fac": 0.55,
        "dec_prod_ir": 9.74,
        "dec_cons_ir": 9.91,
        "dec_prod_bcm": 0.0331,
        "dec_cons_bcm": 0.0220,
    },
}

F_GRID = [0.48, 0.52, 0.55, 0.57, 0.60, 0.63, 0.67]
B2_SIZES = [
    ("32K", 32 * 1024),
    ("64K", 64 * 1024),
    ("128K", 128 * 1024),
    ("256K", 256 * 1024),
    ("512K", 512 * 1024),
    ("1M", 1024 * 1024),
    ("2M", 2 * 1024 * 1024),
]

# Fixed costs in cycles at nominal i9-10900K (4.9 GHz, IPC=2.6 for finder/resolve)
LUT_INIT_CYC = 2_130_411 / 2.6         # ~819k cyc (amortized via OnceLock in warm)
RESOLVE_PHI_CYC = 412_704 / 2.6        # ~159k cyc (~0.032 ms)
SPAWN_SYNC_CYC = 150_000               # 1 persistent worker spawn + handoff + combine (~0.031 ms)
PHI_SNAP_CYC = 15_000                  # 64 KiB snapshot copy
FINDER_IPC = 2.0                       # lut16_nib has high Bcm (~0.03/B on scan)


def sd_ratio(d_c: float, p1_c: float, p2_c: float, f: float, n_bytes: float, f1_cyc: float, sync_cyc: float) -> float:
    ta = max(f * d_c, (f1_cyc + PHI_SNAP_CYC) / n_bytes + (1.0 - f) * p1_c)
    tb = 0.5 * (1.0 - f) * p2_c + (RESOLVE_PHI_CYC + sync_cyc) / n_bytes
    return (ta + tb) / d_c


def main() -> None:
    print("=== 1. L2-Shifted f* & 6A-Shifted f* (Asymptotic, Large N) ===")
    print(f"{'Slice':22s} {'f_W4':>6s} {'f_L2':>6s} {'f_L2+6A':>8s} {'SD/d(W4)':>9s} {'SD/d(L2)':>9s} {'SD/d(6A)':>9s}")
    f_l2_list, f_6a_list = [], []
    for name, c in COMPONENTS.items():
        d0, p1, p2 = c["d0_cyc"], c["p1_cyc"], c["p2_cyc"]
        d_l2 = d0 * c["l2_cyc_fac"]
        p2_l2 = p2 * c["p2_l2_fac"]
        p1_6a = p1 * c["six_a_p1_fac"]
        p2_6a = p2_l2 * c["six_a_p2_fac"]

        f_w4 = p1 / (d0 + p1)
        f_l2 = p1 / (d_l2 + p1)
        f_6a = p1_6a / (d_l2 + p1_6a)
        f_l2_list.append(f_l2)
        f_6a_list.append(f_6a)

        r_w4 = f_w4 * (1.0 + 0.5 * p2 / d0)
        r_l2 = f_l2 * (1.0 + 0.5 * p2_l2 / d_l2)
        r_6a = f_6a * (1.0 + 0.5 * p2_6a / d_l2)
        print(f"{name:22s} {f_w4:6.3f} {f_l2:6.3f} {f_6a:8.3f} {r_w4:9.3f} {r_l2:9.3f} {r_6a:9.3f}")

    print(f"Mean f_L2    = {sum(f_l2_list)/len(f_l2_list):.3f} (range {min(f_l2_list):.3f}..{max(f_l2_list):.3f})")
    print(f"Mean f_L2+6A = {sum(f_6a_list)/len(f_6a_list):.3f} (range {min(f_6a_list):.3f}..{max(f_6a_list):.3f})")

    print("\n=== 2. Minimax f Sweep (8 MiB gz super-chunk, warm OnceLock LUT) ===")
    for mode in ("L2_no6A", "L2_with6A"):
        print(f"\nMode: {mode}")
        header = f"{'f':>5s} " + " ".join(f"{n.replace('cg_','').replace('-8',''):>10s}" for n in COMPONENTS) + " |   max    GM"
        print(header)
        for f in F_GRID:
            vals = []
            for name, c in COMPONENTS.items():
                d_l2 = c["d0_cyc"] * c["l2_cyc_fac"]
                p1 = c["p1_cyc"] if mode == "L2_no6A" else c["p1_cyc"] * c["six_a_p1_fac"]
                p2 = c["p2_cyc"] * c["p2_l2_fac"] * (1.0 if mode == "L2_no6A" else c["six_a_p2_fac"])
                n_bytes = (8 * 1024 * 1024) * c["ratio"]
                f1_cyc = c["f1_warm_ir"] / FINDER_IPC
                vals.append(sd_ratio(d_l2, p1, p2, f, n_bytes, f1_cyc, SPAWN_SYNC_CYC))
            gm = math.exp(sum(math.log(v) for v in vals) / len(vals))
            print(f"{f:5.2f} " + " ".join(f"{v:10.3f}" for v in vals) + f" | {max(vals):5.3f} {gm:5.3f}")

    print("\n=== 3. Analytical B(2) Crossover (SD_2T / direct_1t_L2, f=0.59, warm LUT) ===")
    header = f"{'gz_sz':>6s} " + " ".join(f"{n.replace('cg_','').replace('-8',''):>10s}" for n in COMPONENTS) + " |  max   GM"
    print(header)
    for label, gz_sz in B2_SIZES:
        vals = []
        for name, c in COMPONENTS.items():
            d_l2 = c["d0_cyc"] * c["l2_cyc_fac"]
            p1 = c["p1_cyc"]
            p2 = c["p2_cyc"] * c["p2_l2_fac"]
            n_bytes = gz_sz * c["ratio"]
            f1_cyc = c["f1_warm_ir"] / FINDER_IPC
            vals.append(sd_ratio(d_l2, p1, p2, 0.59, n_bytes, f1_cyc, SPAWN_SYNC_CYC))
        gm = math.exp(sum(math.log(v) for v in vals) / len(vals))
        print(f"{label:>6s} " + " ".join(f"{v:10.3f}" for v in vals) + f" | {max(vals):5.3f} {gm:5.3f}")

    print("\n=== 4. Decoupled-SPSC 2T vs Split-Direct 2T (Bounded-Spin Atomic Ring) ===")
    print("Note: Bounded-spin SPSC drops Mutex+Condvar ~5,000-12,000 cyc/slab wakeup to ~200 cyc/slab.")
    for name, c in COMPONENTS.items():
        d_l2 = c["d0_cyc"] * c["l2_cyc_fac"]
        # Producer (TokensOnlyParser) + 200 cyc/slab sync (16k cmds ~ 120K raw -> 0.002 cyc/B)
        prod_cyc = c["dec_prod_ir"] / 2.6 + 18.0 * c["dec_prod_bcm"] + 0.05
        # Consumer (ReplayWindow + L2 copy + CRC)
        cons_cyc = (c["dec_cons_ir"] * 0.88) / 2.6 + 18.0 * c["dec_cons_bcm"] + 0.45
        dec_crit = max(prod_cyc, cons_cyc)
        sd_crit = (c["p1_cyc"] / (d_l2 + c["p1_cyc"])) * (d_l2 + 0.5 * c["p2_cyc"] * c["p2_l2_fac"])
        print(f"{name:22s} d_L2={d_l2:5.2f}  SD_L2={sd_crit:5.2f} ({sd_crit/d_l2:.3f}x)  DEC_spin={dec_crit:5.2f} ({dec_crit/d_l2:.3f}x)  [prod={prod_cyc:.2f}, cons={cons_cyc:.2f}]")

    out = {
        "model": "W5 CP1 analytical forecast (x86-64-v3, nominal i9-10900K)",
        "f_grid": F_GRID,
        "b2_sizes": [x[0] for x in B2_SIZES],
        "mean_f_l2_no6a": round(sum(f_l2_list) / len(f_l2_list), 4),
        "mean_f_l2_with6a": round(sum(f_6a_list) / len(f_6a_list), 4),
        "recommended_cp2_default_f": 0.59,
        "recommended_empirical_sweep": F_GRID,
        "recommended_b2_sweep": [x[0] for x in B2_SIZES],
        "components": COMPONENTS,
    }
    out_path = Path(__file__).parent / "data" / "cp1_forecast.json"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(out, indent=2) + "\n")
    print(f"\nWrote {out_path}")


if __name__ == "__main__":
    main()
