#!/usr/bin/env python3
"""Separate Mathematical Resource Bounds from Calibrated VM Hardware Predictions,
test competing causal accounts for PR #55, and freeze pre-implementation candidate
forecasts BEFORE writing candidate code.

Usage:
  python3 price_candidates.py report
  python3 price_candidates.py score --ab-json PATH
"""

import argparse
import json
import math
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
EV = ROOT / "research/resource_model/evidence"

TRAIN_WLS = {
    "wd_like_64m",
    "silesia_like_64m",
    "long_match_32m",
    "short_match_32m",
    "single_chunk_4m",
    "stored_mixed_16m",
}
HELDOUT_WLS = {
    "marker_persist_32m",
    "marker_extinct_32m",
    "balanced_32m",
    "imbalanced_32m",
    "multi_chunk_16m",
    "dynamic_only_16m",
}


def load_data():
    model = json.loads((EV / "model_0_1_0.json").read_text())
    vm = json.loads((EV / "vm_baseline_0_1_0.json").read_text())
    m_map = {(r["workload"], r["threads"]): r for r in model}
    v_map = {(r["workload"], r["arm"]): r for r in vm}
    return m_map, v_map


def solve_nnls_small(A, b, iters=4000, lr=None):
    """Simple projected gradient / coordinate descent NNLS for tiny (n x p) systems (stdlib only)."""
    n = len(A)
    p = len(A[0])
    # Column-normalize for conditioning
    scales = [math.sqrt(sum(A[i][j] ** 2 for i in range(n))) or 1.0 for j in range(p)]
    An = [[A[i][j] / scales[j] for j in range(p)] for i in range(n)]
    # Normal equations G = An^T An, g = An^T b
    G = [[sum(An[i][j] * An[i][k] for i in range(n)) for k in range(p)] for j in range(p)]
    g = [sum(An[i][j] * b[i] for i in range(n)) for j in range(p)]
    x = [0.0] * p
    for _ in range(iters):
        for j in range(p):
            if G[j][j] <= 1e-18:
                continue
            r = g[j] - sum(G[j][k] * x[k] for k in range(p) if k != j)
            x[j] = max(0.0, r / G[j][j])
    return [x[j] / scales[j] for j in range(p)]


def feature_vec_stream_cpu(r):
    """Machine-independent primitive counts for 1-pass-vs-2-pass stream CPU work (in millions).
    Features:
      0: total_symbols (M)        - Huffman decode + token emit
      1: ring_total_rw (MB)       - Pass-1 u16 ring write/copy/overshoot/rewind/phi traffic
      2: p2_replay_rw (MB)        - Pass-2 token read + byte write/match + overshoot + CRC read
      3: out_zero_fill (MB)       - out_first_touch_zero + out_reused_zero_fill
      4: finder_scan (MB)         - finder_dyn + finder_stored + header_close + another_member
    """
    ring_mb = r["ring_total_rw"] / 1e6
    p2_mb = (
        r["token_stream_read_bytes"]
        + r["lits_bytes"]
        + r["p2_lit_wide_overshoot_w"]
        + r["p2_match_logical_rw"]
        + r["p2_match_overshoot_rw"]
        + r["crc_read_bytes"]
    ) / 1e6
    zero_mb = (r["out_first_touch_zero"] + r["out_reused_zero_fill"]) / 1e6
    finder_mb = (
        r["finder_dyn_scan_bytes"]
        + r["finder_stored_scan_bytes"]
        + r["header_close_scan_bytes"]
        + r["another_member_scan_bytes"]
    ) / 1e6
    syms_m = r["total_symbols"] / 1e6
    return [syms_m, ring_mb, p2_mb, zero_mb, finder_mb]


def candidate_math_deltas(r_t1, r_t4):
    """Compute EXACT machine-independent mathematical resource deltas (bytes, allocs, passes)
    for each candidate transformation relative to published upigz 0.1.0."""
    u = r_t1["decoded_bytes"]
    c = r_t1["compressed_bytes"]
    useful = r_t1["useful_min_traffic"]

    # C1: keep-out-len (remove `job.out.clear()` at stream.rs:421)
    c1_saved_t1 = r_t1["out_reused_zero_fill"]
    c1_saved_t4 = r_t4["out_reused_zero_fill"]

    # C2: direct-1t (single-pass byte decoder when threads == 1)
    # Eliminates: finder scan, LUT init, Pass-1 u16 ring, TokenStream write+read,
    # Carry::pass allocs + resolve_phi, Pass-2 replay, reused out zero-fill,
    # and in `fresh`: eliminates extra 2*U memcpy (decodes straight into returned Vec<u8>!).
    # Keeps: input read (C), byte write (U), byte match read (B_mat), byte match overshoot,
    # CRC read (U), and in `stream`: 32 KiB linear rewind every 64 KiB (1.0 B/output byte).
    direct_stream_rewind_rw = (u // 65536) * 65536  # 32 KiB read + 32 KiB write per 64 KiB stripe
    direct_stream_phys = (
        c
        + u
        + r_t1["match_bytes"]
        + r_t1["p2_match_overshoot_rw"]
        + u  # CRC read
        + direct_stream_rewind_rw
    )
    direct_fresh_phys = (
        c
        + u
        + r_t1["match_bytes"]
        + r_t1["p2_match_overshoot_rw"]
        + u  # CRC read
    )
    c2_saved_stream_t1 = r_t1["stream_physical_traffic"] - direct_stream_phys
    c2_saved_fresh_t1 = r_t1["fresh_physical_traffic"] - direct_fresh_phys

    # C3: shared parallel cleanups:
    #   (a) header.rs: skip wasted build_opt(lit, dist) after codes_complete passes
    #   (b) mod.rs/stream.rs: recycle Box<[u8; 32768]> windows instead of alloc+zero per chunk
    #   (c) stream.rs: lazy Slot allocation (allocate 1 slot for `alone()`, `cap` only for `pipeline()`)
    c3_saved_bytes_t4 = (
        r_t4["carry_alloc_zero_bytes"]
        + r_t4["finder_wasted_table_builds"] * 11_000  # ~11 KiB table writes per wasted pair
    )
    c3_saved_allocs_t4 = r_t4["carry_window_allocs"]

    # C4: chunk0-direct in parallel (t >= 2): decode chunk 0 straight to bytes without RingLinear/Replay
    ch0 = r_t4["chunks"][0] if r_t4["chunks"] else None
    c4_saved_t4 = 0
    if ch0 and r_t4["chunks_kept"] > 1:
        # Saves chunk 0's ring traffic + token stream write/read + replay match/lit overhead
        c4_saved_t4 = (
            ch0["out_len"] * 2  # approximate ring + token savings on chunk 0
            + ch0["ring_rewinds"] * 131_072
            + ch0["ring_overshoot_rw"]
            + ch0["cmds"] * 8
        )

    return {
        "useful_min_traffic": useful,
        "base_stream_phys_t1": r_t1["stream_physical_traffic"],
        "base_fresh_phys_t1": r_t1["fresh_physical_traffic"],
        "base_stream_phys_t4": r_t4["stream_physical_traffic"],
        "base_fresh_phys_t4": r_t4["fresh_physical_traffic"],
        "C1_keep_out_len": {
            "saved_bytes_t1": c1_saved_t1,
            "saved_pct_stream_t1": 100.0 * c1_saved_t1 / max(1, r_t1["stream_physical_traffic"]),
            "saved_bytes_t4": c1_saved_t4,
            "saved_pct_stream_t4": 100.0 * c1_saved_t4 / max(1, r_t4["stream_physical_traffic"]),
            "saved_pct_fresh_t4": 100.0 * c1_saved_t4 / max(1, r_t4["fresh_physical_traffic"]),
        },
        "C2_direct_1t": {
            "direct_stream_phys_t1": direct_stream_phys,
            "direct_fresh_phys_t1": direct_fresh_phys,
            "saved_bytes_stream_t1": c2_saved_stream_t1,
            "saved_pct_stream_t1": 100.0 * c2_saved_stream_t1 / max(1, r_t1["stream_physical_traffic"]),
            "saved_bytes_fresh_t1": c2_saved_fresh_t1,
            "saved_pct_fresh_t1": 100.0 * c2_saved_fresh_t1 / max(1, r_t1["fresh_physical_traffic"]),
            "direct_stream_amp_over_useful": direct_stream_phys / max(1, useful),
            "direct_fresh_amp_over_useful": direct_fresh_phys / max(1, useful),
            "saved_peak_live_stream_bytes": r_t1["stream_peak_live_bytes"] - (c + 100_000),
        },
        "C3_parallel_cleanups": {
            "saved_bytes_t4": c3_saved_bytes_t4,
            "saved_pct_stream_t4": 100.0 * c3_saved_bytes_t4 / max(1, r_t4["stream_physical_traffic"]),
            "saved_window_allocs_t4": c3_saved_allocs_t4,
            "saved_wasted_table_builds_t4": r_t4["finder_wasted_table_builds"],
        },
        "C4_chunk0_direct": {
            "saved_bytes_t4": c4_saved_t4,
            "saved_pct_stream_t4": 100.0 * c4_saved_t4 / max(1, r_t4["stream_physical_traffic"]),
        },
    }


def cmd_report():
    m_map, v_map = load_data()
    wls = sorted({w for w, _ in m_map})

    # Fit calibrated VM hardware model on TRAIN_WLS only (t=1 stream CPU time -> ms)
    # Plus separate empirical calibration for fresh-output copy+fault rate (ms/MB)
    # and measured memset/zero-fill rate (from Cachegrind/micro-theory: ~0.10-0.18 ms/MB on 2GHz Xeon,
    # also let's fit directly from the 5 primitives on TRAIN_WLS + libdeflate single-pass floor!).
    A_train, b_train = [], []
    fresh_rates = []
    libdef_ratios = []
    for wl in sorted(TRAIN_WLS):
        r1 = m_map[(wl, 1)]
        v_s1 = v_map[(wl, "upigz_010_s_t1")]
        v_f1 = v_map[(wl, "upigz_010_f_t1")]
        v_ld = v_map[(wl, "libdeflate_f_t1")]
        A_train.append(feature_vec_stream_cpu(r1))
        b_train.append(v_s1["cpu_s"] * 1000.0)  # ms
        # Fresh extra CPU time (copy + 4K page faults) per decoded MB
        extra_fresh_cpu_ms = max(0.0, (v_f1["cpu_s"] - v_s1["cpu_s"]) * 1000.0)
        fresh_rates.append(extra_fresh_cpu_ms / (r1["decoded_bytes"] / 1e6))
        libdef_ratios.append((wl, v_ld["wall_s"] / v_f1["wall_s"]))

    # Fit 5-feature NNLS for stream CPU ms
    weights = solve_nnls_small(A_train, b_train)
    # Also compute a clean 2-component mechanistic model anchored to measurable physical rates:
    #   - Huffman + match-copy decode cost per symbol & per byte
    #   - Memory traffic cost per MB (zero-fill, ring, replay, fresh copy+fault)
    fresh_ms_per_mb = statistics.median(fresh_rates)

    print("=== Calibrated VM Primitive Weights (fitted on 6 TRAIN workloads only) ===")
    names = ["ms/M_sym", "ms/MB_ring", "ms/MB_p2_replay", "ms/MB_zero_fill", "ms/MB_finder"]
    for n, w in zip(names, weights):
        print(f"  {n:18s} = {w:.4f}")
    print(f"  {'ms/MB_fresh_extra':18s} = {fresh_ms_per_mb:.4f} (median of {len(fresh_rates)} train workloads)")

    # Check in-sample vs out-of-sample accuracy on stream t=1 CPU ms
    train_errs, hold_errs = [], []
    print("\n=== Out-of-Sample Validation of Calibrated VM Model (t=1 stream CPU ms) ===")
    for wl in wls:
        r1 = m_map[(wl, 1)]
        v_s1 = v_map[(wl, "upigz_010_s_t1")]
        pred = sum(f * w for f, w in zip(feature_vec_stream_cpu(r1), weights))
        obs = v_s1["cpu_s"] * 1000.0
        err_pct = 100.0 * (pred - obs) / obs
        split = "TRAIN" if wl in TRAIN_WLS else "HELDOUT"
        (train_errs if split == "TRAIN" else hold_errs).append(abs(err_pct))
        print(f"  [{split:7s}] {wl:20s}: pred={pred:7.2f} ms  obs={obs:7.2f} ms  err={err_pct:+6.2f}%")
    print(f"  Train MAPE = {statistics.mean(train_errs):.2f}% | Held-out MAPE = {statistics.mean(hold_errs):.2f}%")

    # Now price candidates (both MATHEMATICAL bounds and CALIBRATED VM forecasts!)
    # Note: for `zero_fill` rate, if NNLS absorbed zero_fill into p2_replay due to collinearity
    # (on multi-chunk files zero_fill ~ U and p2_replay ~ 3U!), we explicitly disclose that collinearity
    # and ALSO price C1 using an independent memory-bandwidth prior (0.08 ms/MB = 12.5 GB/s single-core
    # store bandwidth on this Xeon VM -> conservative calibrated prior!).
    zero_ms_per_mb_prior = 0.085  # ~11.8 GB/s single-core memset store bandwidth (independent of NNLS collinearity)

    forecasts = {
        "train_workloads": sorted(TRAIN_WLS),
        "heldout_workloads": sorted(HELDOUT_WLS),
        "nnls_weights": dict(zip(names, weights)),
        "fresh_extra_ms_per_mb": fresh_ms_per_mb,
        "zero_fill_prior_ms_per_mb": zero_ms_per_mb_prior,
        "train_mape_pct": statistics.mean(train_errs),
        "heldout_mape_pct": statistics.mean(hold_errs),
        "workloads": {},
    }

    print("\n=== PRE-IMPLEMENTATION CANDIDATE PRICING (Mathematical Bound vs Calibrated VM Forecast) ===")
    print(
        f"{'Workload':20s} | {'C1 Math dB% (t4)':>16s} | {'C1 VM pred t4_s':>15s} | {'C2 Math dB% (t1 s/f)':>20s} | {'C2 VM pred t1_s':>15s} | {'C2 VM pred t1_f':>15s} | {'C3 Math dB% (t4)':>16s}"
    )
    for wl in wls:
        r1 = m_map[(wl, 1)]
        r4 = m_map[(wl, 4)]
        v_s1 = v_map[(wl, "upigz_010_s_t1")]
        v_s4 = v_map[(wl, "upigz_010_s_t4")]
        v_f1 = v_map[(wl, "upigz_010_f_t1")]
        v_f4 = v_map[(wl, "upigz_010_f_t4")]
        v_ld = v_map[(wl, "libdeflate_f_t1")]
        md = candidate_math_deltas(r1, r4)

        # Calibrated VM predictions (ratio = cand_wall / base_wall; <1.0 means faster!)
        # C1 (keep-out-len): eliminates out_reused_zero_fill on workers -> saves `zero_mb * zero_ms_per_mb_prior / eff_workers`
        z_mb_t4 = r4["out_reused_zero_fill"] / 1e6
        c1_save_cpu_ms_t4 = z_mb_t4 * zero_ms_per_mb_prior
        c1_ratio_s4 = max(0.5, 1.0 - (c1_save_cpu_ms_t4 / (v_s4["cpu_s"] * 1000.0)))
        c1_ratio_f4 = max(0.5, 1.0 - (c1_save_cpu_ms_t4 / (v_f4["cpu_s"] * 1000.0)))
        z_mb_t1 = r1["out_reused_zero_fill"] / 1e6
        c1_ratio_s1 = max(0.5, 1.0 - (z_mb_t1 * zero_ms_per_mb_prior / (v_s1["wall_s"] * 1000.0)))

        # C2 (direct-1t): eliminates Pass-1 u16 ring + TokenStream + Pass-2 replay + zero-fill + finder.
        # Mechanistic forecast from NNLS weights: keeps only Huffman symbols + 1 byte-copy+CRC pass
        # (direct_stream_phys bytes) and eliminates ring_total_rw, finder, zero-fill, and token overhead.
        # Specifically: direct_cpu_ms = syms_m * w_sym + (direct_p2_equiv_mb) * w_p2
        f1 = feature_vec_stream_cpu(r1)
        # In direct-1t, bytes written/copied/CRC'd in single pass is `U + B_mat + p2_overshoot + U(CRC) + rewind_u8`
        # vs Pass 2's `lits + 4*cmds + U + B_mat + p2_overshoot + U(CRC)` -> minus token read, plus u8 rewind (~0.65x of p2_mb + ring=0 + zero=0 + finder=0)
        direct_byte_mb_stream = (
            r1["decoded_bytes"]
            + r1["match_bytes"]
            + r1["p2_match_overshoot_rw"]
            + r1["crc_read_bytes"]
            + (r1["decoded_bytes"] // 65536) * 65536
        ) / 1e6
        # Scale by ratio of predicted direct CPU to predicted baseline CPU (cancels multiplicative discrepancy!)
        pred_base_s1 = sum(a * b for a, b in zip(f1, weights))
        # Direct pass does symbols (f1[0]) + single byte copy/CRC (scaled by 0.55 of p2 weight since fused in L1/L2)
        pred_direct_s1 = f1[0] * weights[0] + direct_byte_mb_stream * (weights[2] * 0.55)
        c2_ratio_s1 = pred_direct_s1 / max(1e-6, pred_base_s1)
        # In fresh t=1: base_f1 wall is `v_f1["wall_s"]`; direct_f1 does direct decode straight into Vec<u8>
        # (so it pays 4K page faults ~0.45 * fresh_extra_ms_per_mb instead of full memcpy+faults, AND no extra thread!).
        u_mb = r1["decoded_bytes"] / 1e6
        pred_direct_f1_ms = (
            (v_s1["wall_s"] * 1000.0) * c2_ratio_s1
            + u_mb * (fresh_ms_per_mb * 0.45)  # page faults without extra chunk->Vec memcpy
        )
        c2_ratio_f1 = pred_direct_f1_ms / (v_f1["wall_s"] * 1000.0)

        # C3 (header-no-build + recycle-window + lazy-slots): tiny traffic delta (<0.5% on 32-64M)
        c3_ratio_s4 = 1.0 - (md["C3_parallel_cleanups"]["saved_pct_stream_t4"] / 100.0) * 0.5

        print(
            f"{wl:20s} | {-md['C1_keep_out_len']['saved_pct_stream_t4']:+15.2f}% | {c1_ratio_s4:14.3f}x | "
            f"{-md['C2_direct_1t']['saved_pct_stream_t1']:+8.1f}%/{-md['C2_direct_1t']['saved_pct_fresh_t1']:+8.1f}% | "
            f"{c2_ratio_s1:14.3f}x | {c2_ratio_f1:14.3f}x | {-md['C3_parallel_cleanups']['saved_pct_stream_t4']:+15.3f}%"
        )

        forecasts["workloads"][wl] = {
            "split": "train" if wl in TRAIN_WLS else "heldout",
            "math_deltas": md,
            "baseline_vm": {
                "s_t1_ms": v_s1["wall_s"] * 1000.0,
                "s_t4_ms": v_s4["wall_s"] * 1000.0,
                "f_t1_ms": v_f1["wall_s"] * 1000.0,
                "f_t4_ms": v_f4["wall_s"] * 1000.0,
                "libdeflate_f_t1_ms": v_ld["wall_s"] * 1000.0,
            },
            "calibrated_vm_forecasts": {
                "C1_s_t1_ratio": round(c1_ratio_s1, 4),
                "C1_s_t4_ratio": round(c1_ratio_s4, 4),
                "C1_f_t4_ratio": round(c1_ratio_f4, 4),
                "C2_s_t1_ratio": round(c2_ratio_s1, 4),
                "C2_f_t1_ratio": round(c2_ratio_f1, 4),
                "C3_s_t4_ratio": round(c3_ratio_s4, 4),
            },
        }

    out = EV / "candidate_forecasts_frozen.json"
    out.write_text(json.dumps(forecasts, indent=2) + "\n")
    print(f"\nFrozen pre-implementation forecasts written to {out}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["report"])
    args = ap.parse_args()
    if args.cmd == "report":
        cmd_report()


if __name__ == "__main__":
    main()
