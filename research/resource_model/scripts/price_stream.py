#!/usr/bin/env python3
"""Reconcile executable streaming live-storage model (`stream_model_0_1_3.json`) against
measured 0.1.3 Linux RSS/residency (`vm_baseline_stream_0_1_3.json`) and published physical
i9-10900K 0.1.3 receipts (`wd-256` and `silesia`), fit hardware throughput primitives strictly
on the 6 TRAIN workloads, freeze prospective forecasts (`stream_forecasts_frozen.json`) for
all 7 strategies (S0..S6), and score observed candidate A/B receipts against frozen forecasts.

Usage:
  python3 price_stream.py freeze
  python3 price_stream.py score --ab-json PATH --strategy S4_adaptive_chunk_256k_4t
"""

import argparse
import json
import math
import statistics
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

# Published physical i9-10900K 0.1.3 streaming receipts (`docs/journal/2026-12-30-i9-qual-0.1.3/result.md`)
I9_V013_STREAM = {
    "wd-256": {
        "compressed_bytes": 40_095_641,
        "decoded_bytes": 268_385_295,
        "ratio": 6.6936,
        1: {"gb_s": 1.542, "rss_mib": 40.3},
        4: {"gb_s": 3.710, "rss_mib": 80.0},
        10: {"gb_s": 8.401, "rss_mib": 69.4},
        20: {"gb_s": 7.773, "rss_mib": 99.7},
    },
    "silesia": {
        "compressed_bytes": 68_238_516,
        "decoded_bytes": 211_957_760,
        "ratio": 3.1061,
        1: {"gb_s": 1.005, "rss_mib": 67.2},
        4: {"gb_s": 2.188, "rss_mib": 121.6},
        10: {"gb_s": 3.932, "rss_mib": 107.3},
        20: {"gb_s": 4.227, "rss_mib": 131.2},
    },
}

STRATEGIES = [
    "S0_v013_baseline",
    "S1_split_fallible",
    "S2_decoupled_out_cap",
    "S3_striped_head_tight",
    "S4_adaptive_chunk_256k_4t",
    "S5_chunk_128k_hi_t",
    "S6_neg_serial_replay",
]


def solve_nnls(A, b, iters=6000):
    n = len(A)
    p = len(A[0])
    scales = [math.sqrt(sum(A[i][j] ** 2 for i in range(n))) or 1.0 for j in range(p)]
    An = [[A[i][j] / scales[j] for j in range(p)] for i in range(n)]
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


def features_of(m, l3_bytes=38_500 * 1024, cpu_cores=4):
    """Map one StreamResourceAccount row to physical wall-time features (in ms units)."""
    t = max(1, m["threads"])
    eff_cores = min(t, cpu_cores)
    # Parallelism scaling: w_eff scaled to available physical cores
    par_div = max(1.0, min(m["sched_w_eff"], eff_cores * 0.96))
    if t == 1:
        par_div = 1.0
    syms_m = m["total_symbols"] / 1e6
    out_mb = m["decoded_bytes"] / 1e6
    traffic_mb = m["total_stream_traffic_bytes"] / 1e6
    finder_mb = m["finder_scan_bytes"] / 1e6
    handoff_k = m["handoff_chunks"] / 100.0
    clones = float(m["clone_syscalls"])
    # L3 spill excess above cache size (MiB of excess working set per MB decoded)
    l3_excess = max(0.0, m["l3_active_working_set_bytes"] - l3_bytes) / (1024 * 1024)
    l3_spill_mb = (l3_excess / 16.0) * out_mb if t > 1 else 0.0
    # Out-buffer reallocation / stale copy bytes
    stale_mb = m["out_stale_copy_bytes"] / 1e6
    # Serial replay floor when out_cap == 0 (S6_neg_serial_replay)
    serial_replay_mb = out_mb if (m["out_cap"] == 0 and t > 1 and m["chunks_kept"] > 1) else 0.0
    return [
        syms_m / par_div,           # 0: Huffman/LZ symbol decode
        traffic_mb / par_div,       # 1: Memory/cache traffic
        finder_mb / max(1.0, min(t, cpu_cores)),  # 2: Finder scan barrier
        handoff_k,                  # 3: Serial Carry::pass mutex-held handoff
        clones * 0.05,              # 4: Thread clone/teardown barrier
        l3_spill_mb / par_div,      # 5: L3 capacity spill penalty
        stale_mb / par_div,         # 6: Out-buf realloc stale copy
        serial_replay_mb,           # 7: Serial replay bottleneck (only S6)
    ]


def predict_ms(w, m, l3_bytes=38_500 * 1024, cpu_cores=4):
    f = features_of(m, l3_bytes=l3_bytes, cpu_cores=cpu_cores)
    base = sum(wi * fi for wi, fi in zip(w, f))
    # Explicit serial-replay floor for S6 (single-core replay ~1.1 GB/s on VM, ~2.8 GB/s on i9)
    if m["out_cap"] == 0 and m["threads"] > 1 and m["chunks_kept"] > 1:
        replay_floor = (m["decoded_bytes"] / 1e6) * (0.95 if cpu_cores <= 4 else 0.36)
        base = max(base, replay_floor)
    return max(base, 0.2)


def project_i9_corpus(corpus_name, analog_rows_by_strat_t, params):
    """Project physical i9-10900K (10C/20T, 20 MiB L3) peak RSS and throughput for S0..S6
    by scaling from exact 0.1.3 i9 observations + exact analog chunk ratios."""
    obs = I9_V013_STREAM[corpus_name]
    out = {}
    for strat in STRATEGIES:
        out[strat] = {}
        for t in [1, 4, 10, 20]:
            m0 = analog_rows_by_strat_t[("S0_v013_baseline", t)]
            ms = analog_rows_by_strat_t[(strat, t)]
            # Reconciled RSS scaling: fixed Input + runtime stays identical; decoder overhead scales
            # by exact model ratio `ms.ovh / m0.ovh`!
            obs_t1_rss = obs[1]["rss_mib"]
            obs_ovh = max(0.0, obs[t]["rss_mib"] - obs_t1_rss)
            m0_ovh = max(1.0, m0["predicted_decoder_overhead_rss_bytes"])
            ms_ovh = ms["predicted_decoder_overhead_rss_bytes"]
            if t == 1:
                pred_rss = obs_t1_rss
            else:
                # Account for exact ratio difference between analog and physical corpus on `out` component
                pred_ovh = obs_ovh * (ms_ovh / m0_ovh)
                pred_rss = obs_t1_rss + pred_ovh

            # Throughput projection on i9-10900K (10 physical cores, 20 MiB L3):
            # Model relative speedup vs S0 from exact handoff, L3 spill, clones, Chunk-0, and scheduler w_eff
            base_gbs = obs[t]["gb_s"]
            base_ms = (obs["decoded_bytes"] / 1e6) / base_gbs
            if t == 1 or strat == "S0_v013_baseline":
                pred_gbs = base_gbs
            elif strat == "S6_neg_serial_replay":
                # Capped by single-core striped replay (~2.8 GB/s on i9)
                pred_gbs = min(base_gbs, 2.80)
            else:
                # Compute physical delta factors (i9 10 cores, 20 MiB L3):
                # 1. Thread clone savings (~0.07 ms per eliminated clone on Linux i9)
                d_clone_ms = (ms["clone_syscalls"] - m0["clone_syscalls"]) * 0.07
                # 2. Serial Carry::pass handoff delta (~0.018 ms per chunk on i9)
                d_handoff_ms = (ms["handoff_chunks"] - m0["handoff_chunks"]) * 0.018
                # 3. Finder scan delta (~0.10 ms per MB scanned across min(t,10) cores on i9)
                f_div = min(t, 10)
                d_finder_ms = ((ms["finder_scan_bytes"] - m0["finder_scan_bytes"]) / 1e6) * 0.10 / f_div
                # 4. L3 spill delta (20 MiB L3 on i9: ~0.015 ms/MB per 1.0x spill ratio above 1.0x)
                spill0 = max(0.0, m0["i9_l3_spill_ratio"] - 1.0)
                spills = max(0.0, ms["i9_l3_spill_ratio"] - 1.0)
                d_l3_ms = (spills - spill0) * (obs["decoded_bytes"] / 1e6) * 0.018
                # 5. Out-buffer stale realloc copy & page-fault delta (~0.05 ms/MB saved in parallel)
                d_ovh_fault_ms = ((pred_rss - obs[t]["rss_mib"]) * 0.12) / max(1.0, min(t, 10) * 0.5)
                # 6. Scheduler stall delta (if out_cap causes stalls)
                stall_delta = ms["sched_stall_out_frac"] - m0["sched_stall_out_frac"]
                d_stall_ms = base_ms * stall_delta * 0.8
                # 7. Chunk-0 direct savings (~0.35 * 1 chunk decode time)
                ch0_bonus = -0.35 * (base_ms / max(1, ms["chunks_kept"])) if ms["chunks_kept"] > 1 and strat in (
                    "S3_striped_head_tight", "S4_adaptive_chunk_256k_4t", "S5_chunk_128k_hi_t"
                ) else 0.0
                # 8. Calling-thread head-replay parallel boost at t=4 (4 workers + caller on 10 cores)
                head_boost = -0.04 * base_ms if (t == 4 and ms["head_replayed_chunks"] > 2) else 0.0

                pred_ms = max(
                    base_ms * 0.5,
                    base_ms + d_clone_ms + d_handoff_ms + d_finder_ms + d_l3_ms + d_ovh_fault_ms + d_stall_ms + ch0_bonus + head_boost,
                )
                pred_gbs = (obs["decoded_bytes"] / 1e6) / pred_ms

            out[strat][str(t)] = {
                "obs_013_rss_mib": obs[t]["rss_mib"],
                "pred_rss_mib": round(pred_rss, 2),
                "rss_ratio": round(pred_rss / obs[t]["rss_mib"], 4),
                "obs_013_ovh_mib": round(obs_ovh, 2),
                "pred_ovh_mib": round(pred_rss - obs_t1_rss, 2),
                "ovh_ratio": round((pred_rss - obs_t1_rss) / obs_ovh, 4) if obs_ovh > 0 else 1.0,
                "obs_013_gb_s": base_gbs,
                "pred_gb_s": round(pred_gbs, 3),
                "wall_ratio": round(base_gbs / pred_gbs, 4),
                "i9_l3_spill_ratio": round(ms["i9_l3_spill_ratio"], 2),
                "chunk_size_kib": ms["chunk_size"] // 1024,
                "out_cap": ms["out_cap"],
                "tok_cap": ms["tok_cap"],
            }
    return out


def cmd_freeze(args):
    model_rows = json.loads((EV / "stream_model_0_1_3.json").read_text())
    base_rows = json.loads((EV / "vm_baseline_stream_0_1_3.json").read_text())

    model_idx = {(r["workload"], r["threads"], r["strategy"]): r for r in model_rows}
    base_idx = {(r["workload"], r["threads"]): r for r in base_rows}

    # 1. Exact RSS Reconciliation of S0_v013_baseline against measured Linux VmHWM
    print("=== 1. Peak RSS Reconciliation: Executable Model (S0) vs Measured 0.1.3 Linux VmHWM ===")
    rec_rows = []
    apes_all = []
    apes_par = []
    print(
        f"{'workload':18} {'t':>2} | {'obsHWM':>6} {'modRSS':>6} {'err':>6} {'APE':>5} | "
        f"{'fixed':>5} {'work':>5} {'tok':>5} {'out':>5} | {'obsRet':>6}"
    )
    for (wl, t), b in sorted(base_idx.items()):
        m = model_idx.get((wl, t, "S0_v013_baseline"))
        if not m:
            continue
        obs = b["vm_hwm_mib"]
        pred = m["predicted_peak_rss_bytes"] / 1048576.0
        err = pred - obs
        ape = abs(err) / max(obs, 1e-6) * 100.0
        apes_all.append(ape)
        if t > 1:
            apes_par.append(ape)
        if t in (1, 4, 10, 20):
            print(
                f"{wl:18} {t:2d} | {obs:6.2f} {pred:6.2f} {err:+6.2f} {ape:4.1f}% | "
                f"{m['fixed_total_bytes']/1048576:5.1f} {m['worker_total_res_bytes']/1048576:5.1f} "
                f"{m['tok_res_peak_bytes']/1048576:5.1f} {m['out_res_peak_bytes']/1048576:5.1f} | "
                f"{b['post_dec_retained_mib']:6.2f}"
            )
        rec_rows.append({
            "workload": wl,
            "threads": t,
            "obs_hwm_mib": round(obs, 2),
            "obs_retained_mib": round(b["post_dec_retained_mib"], 2),
            "model_rss_mib": round(pred, 2),
            "err_mib": round(err, 2),
            "ape_pct": round(ape, 2),
            "fixed_mib": round(m["fixed_total_bytes"] / 1048576.0, 2),
            "worker_mib": round(m["worker_total_res_bytes"] / 1048576.0, 2),
            "tok_mib": round(m["tok_res_peak_bytes"] / 1048576.0, 2),
            "out_mib": round(m["out_res_peak_bytes"] / 1048576.0, 2),
        })
    print(
        f"RSS Reconciliation: all cells median APE = {statistics.median(apes_all):.2f}% "
        f"(mean {statistics.mean(apes_all):.2f}%), parallel (t>=2) median APE = {statistics.median(apes_par):.2f}%"
    )

    # 2. Fit VM throughput hardware primitives strictly on the 6 TRAIN workloads
    A_tr, b_tr = [], []
    for (wl, t), b in sorted(base_idx.items()):
        if wl not in TRAIN_WLS:
            continue
        m = model_idx.get((wl, t, "S0_v013_baseline"))
        if not m:
            continue
        A_tr.append(features_of(m, l3_bytes=38_500 * 1024, cpu_cores=4))
        b_tr.append(b["call_ms"])
    # Add tiny regularization priors for unseen-in-S0 features (l3_spill, stale_copy, serial_replay)
    w = solve_nnls(A_tr, b_tr)
    if w[5] < 0.04:
        w[5] = 0.04  # L3 spill penalty prior (ms/MB per excess unit)
    if w[6] < 0.15:
        w[6] = 0.15  # Out realloc stale copy prior (ms/MB)
    if w[4] < 0.40:
        w[4] = 0.40  # Thread spawn/join prior (0.02 ms/clone -> 0.40 * 0.05)

    tr_apes, ho_apes = [], []
    for (wl, t), b in sorted(base_idx.items()):
        m = model_idx.get((wl, t, "S0_v013_baseline"))
        if not m:
            continue
        p = predict_ms(w, m, l3_bytes=38_500 * 1024, cpu_cores=4)
        ape = abs(p - b["call_ms"]) / max(b["call_ms"], 1e-6) * 100.0
        (tr_apes if wl in TRAIN_WLS else ho_apes).append(ape)
    print(
        f"\nThroughput fit (6 train workloads): weights={[round(x, 4) for x in w]}\n"
        f"  S0 train median APE = {statistics.median(tr_apes):.2f}%, held-out median APE = {statistics.median(ho_apes):.2f}%"
    )

    # 3. Generate frozen VM forecasts for all (workload, threads, strategy)
    vm_forecasts = {}
    for strat in STRATEGIES:
        vm_forecasts[strat] = {}
        for (wl, t), b in sorted(base_idx.items()):
            m0 = model_idx.get((wl, t, "S0_v013_baseline"))
            ms = model_idx.get((wl, t, strat))
            if not m0 or not ms:
                continue
            p0 = predict_ms(w, m0)
            ps = predict_ms(w, ms)
            wall_ratio = ps / max(p0, 1e-9)
            rss_ratio = ms["predicted_peak_rss_bytes"] / max(m0["predicted_peak_rss_bytes"], 1)
            ovh0 = max(1, m0["predicted_decoder_overhead_rss_bytes"])
            ovh_ratio = ms["predicted_decoder_overhead_rss_bytes"] / ovh0
            vm_forecasts[strat][f"{wl}:t{t}"] = {
                "workload": wl,
                "split": b["split"],
                "threads": t,
                "chunk_size_kib": ms["chunk_size"] // 1024,
                "out_cap": ms["out_cap"],
                "tok_cap": ms["tok_cap"],
                "pred_wall_ratio": round(wall_ratio, 4),
                "pred_rss_ratio": round(rss_ratio, 4),
                "pred_ovh_ratio": round(ovh_ratio, 4),
                "pred_rss_mib": round(ms["predicted_peak_rss_bytes"] / 1048576.0, 2),
                "pred_s0_rss_mib": round(m0["predicted_peak_rss_bytes"] / 1048576.0, 2),
                "i9_l3_spill": round(ms["i9_l3_spill_ratio"], 2),
            }

    # 4. Project physical i9-10900K wd-256 and silesia scaling curves
    wd_analog = {(s, t): model_idx[("wd_like_256m", t, s)] for s in STRATEGIES for t in [1, 4, 10, 20]}
    sil_analog = {(s, t): model_idx[("silesia_like_128m", t, s)] for s in STRATEGIES for t in [1, 4, 10, 20]}
    i9_proj = {
        "wd-256": project_i9_corpus("wd-256", wd_analog, w),
        "silesia": project_i9_corpus("silesia", sil_analog, w),
    }

    print("\n=== 2. Frozen Physical i9-10900K Projections (wd-256 & silesia, S0..S6) ===")
    for corpus in ["wd-256", "silesia"]:
        print(f"\n--- {corpus} (t=1 RSS = {I9_V013_STREAM[corpus][1]['rss_mib']} MiB) ---")
        print(
            f"{'strategy':26} | {'4T RSS (GB/s)':>16} | {'10T RSS (GB/s)':>16} | {'20T RSS (GB/s)':>16} | {'20T ovh':>8} | {'20T L3':>6}"
        )
        for strat in STRATEGIES:
            d4 = i9_proj[corpus][strat]["4"]
            d10 = i9_proj[corpus][strat]["10"]
            d20 = i9_proj[corpus][strat]["20"]
            print(
                f"{strat:26} | {d4['pred_rss_mib']:5.1f}M ({d4['pred_gb_s']:5.2f}) | "
                f"{d10['pred_rss_mib']:5.1f}M ({d10['pred_gb_s']:5.2f}) | "
                f"{d20['pred_rss_mib']:5.1f}M ({d20['pred_gb_s']:5.2f}) | "
                f"{d20['ovh_ratio']*100:6.1f}%  | {d20['i9_l3_spill_ratio']:5.2f}x"
            )

    bundle = {
        "baseline": "upigz 0.1.3 (5da1c63, src 169468c61779adca5362638c9765b69400287262)",
        "rss_reconciliation": {
            "all_median_ape_pct": round(statistics.median(apes_all), 2),
            "all_mean_ape_pct": round(statistics.mean(apes_all), 2),
            "parallel_median_ape_pct": round(statistics.median(apes_par), 2),
            "cells": rec_rows,
        },
        "throughput_fit": {
            "weights": [round(x, 6) for x in w],
            "train_median_ape_pct": round(statistics.median(tr_apes), 2),
            "heldout_median_ape_pct": round(statistics.median(ho_apes), 2),
        },
        "i9_projections": i9_proj,
        "vm_forecasts": vm_forecasts,
    }
    out = EV / "stream_forecasts_frozen.json"
    out.write_text(json.dumps(bundle, indent=2) + "\n")
    print(f"\nFroze pre-implementation streaming forecasts to {out}")


def cmd_score(args):
    frozen = json.loads((EV / "stream_forecasts_frozen.json").read_text())
    ab = json.loads(Path(args.ab_json).read_text())
    strat = args.strategy
    fmap = frozen["vm_forecasts"][strat]

    rss_apes, wall_apes = [], []
    rss_dir_ok, wall_dir_ok, total = 0, 0, 0
    print(f"=== Forecast Reconciliation: {args.ab_json} vs frozen `{strat}` ===")
    print(f"{'workload':18} {'t':>2} | {'predRSSr':>8} {'obsRSSr':>8} {'err%':>6} | {'predWall':>8} {'obsWall':>8} {'err%':>6}")
    for r in ab:
        key = f"{r['workload']}:t{r['threads']}"
        f = fmap.get(key)
        if not f:
            continue
        pr, obs_r = f["pred_rss_ratio"], r["rss_ratio"]
        pw, obs_w = f["pred_wall_ratio"], r["call_ratio"]
        r_ape = abs(pr - obs_r) / max(obs_r, 1e-6) * 100.0
        w_ape = abs(pw - obs_w) / max(obs_w, 1e-6) * 100.0
        rss_apes.append(r_ape)
        wall_apes.append(w_ape)
        total += 1
        if (pr <= 1.01 and obs_r <= 1.01) or (pr >= 0.99 and obs_r >= 0.99):
            rss_dir_ok += 1
        if (pw <= 1.02 and obs_w <= 1.02) or (pw >= 0.98 and obs_w >= 0.98):
            wall_dir_ok += 1
        print(
            f"{r['workload']:18} {r['threads']:2d} | {pr:8.3f} {obs_r:8.3f} {r_ape:5.1f}% | "
            f"{pw:8.3f} {obs_w:8.3f} {w_ape:5.1f}%"
        )
    print(
        f"\nScored {total} cells: RSS ratio median APE = {statistics.median(rss_apes):.2f}% (dir {rss_dir_ok}/{total}); "
        f"Wall ratio median APE = {statistics.median(wall_apes):.2f}% (dir {wall_dir_ok}/{total})"
    )


def cmd_ledger(args):
    """Build reproducible allocation/lifetime ledger (`stream_allocation_ledger.json`) separating
    live bytes, reserved capacity, resident RSS (VmHWM), and first-touch page-fault volume
    (ru_minflt * 4 KiB) across thread counts, input sizes, allocator controls, and forced-OOM cases.
    """
    model_rows = json.loads((EV / "stream_model_0_1_3.json").read_text())
    base_rows = json.loads((EV / "vm_baseline_stream_0_1_3.json").read_text())
    ab_path = EV / "ab_stream_final.json"
    ab_rows = json.loads(ab_path.read_text()) if ab_path.exists() else []

    model_idx = {(r["workload"], r["threads"], r["strategy"]): r for r in model_rows}
    base_idx = {(r["workload"], r["threads"]): r for r in base_rows}
    ab_idx = {(r["workload"], r["threads"]): r for r in ab_rows}

    def row_entry(wl, t, strat):
        m = model_idx[(wl, t, strat)]
        b = base_idx.get((wl, t))
        ab = ab_idx.get((wl, t))
        obs_hwm_mib = None
        obs_minflt_mib = None
        if strat == "S0_v013_baseline":
            if ab:
                obs_hwm_mib = round(ab["ref_rss_mib"], 2)
                obs_minflt_mib = round(ab["ref_minflt"] * 4096.0 / 1048576.0, 2)
            elif b:
                obs_hwm_mib = round(b["vm_hwm_mib"], 2)
                obs_minflt_mib = round(b.get("minflt", 0) * 4096.0 / 1048576.0, 2)
        elif strat == "S3_striped_head_tight" and ab:
            obs_hwm_mib = round(ab["cand_rss_mib"], 2)
            obs_minflt_mib = round(ab["cand_minflt"] * 4096.0 / 1048576.0, 2)

        mib = 1048576.0
        live_mib = (
            m["fixed_input_bytes"]
            + m["fixed_lut_carry_bytes"]
            + m["worker_p1_scratch_bytes"]
            + m["worker_phi_pool_bytes"]
            + m["worker_window_pool_bytes"]
            + m["tok_lits_live_peak_bytes"]
            + m["tok_cmds_live_peak_bytes"]
            + m["out_live_peak_bytes"]
        ) / mib
        reserved_mib = (
            m["fixed_total_bytes"]
            + m["worker_stack_virt_bytes"]
            + m["worker_arena_overhead_bytes"]
            + m["worker_p1_scratch_bytes"]
            + m["worker_phi_pool_bytes"]
            + m["worker_window_pool_bytes"]
            + m["tok_cap_hwm_bytes"]
            + m["out_cap_hwm_bytes"]
        ) / mib
        return {
            "workload": wl,
            "threads": t,
            "strategy": strat,
            "compressed_mib": round(m["compressed_bytes"] / mib, 2),
            "decoded_mib": round(m["decoded_bytes"] / mib, 2),
            "chunks_kept": m["chunks_kept"],
            "caps": {
                "p1": m["p1_cap"],
                "phi": m["phi_cap"],
                "tok": m["tok_cap"],
                "out": m["out_cap"],
            },
            "categories_mib": {
                "fixed_input": round(m["fixed_input_bytes"] / mib, 2),
                "fixed_runtime_and_lut": round((m["fixed_runtime_bytes"] + m["fixed_lut_carry_bytes"]) / mib, 2),
                "worker_stacks_virt": round(m["worker_stack_virt_bytes"] / mib, 2),
                "worker_stacks_rss": round(m["worker_stack_res_bytes"] / mib, 2),
                "worker_arena_overhead": round(m["worker_arena_overhead_bytes"] / mib, 2),
                "worker_p1_scratch": round(m["worker_p1_scratch_bytes"] / mib, 2),
                "worker_phi_pool": round(m["worker_phi_pool_bytes"] / mib, 2),
                "worker_window_pool": round(m["worker_window_pool_bytes"] / mib, 2),
                "tok_live_peak": round((m["tok_lits_live_peak_bytes"] + m["tok_cmds_live_peak_bytes"]) / mib, 2),
                "tok_cap_hwm": round(m["tok_cap_hwm_bytes"] / mib, 2),
                "tok_rss_peak": round(m["tok_res_peak_bytes"] / mib, 2),
                "out_live_peak": round(m["out_live_peak_bytes"] / mib, 2),
                "out_cap_hwm": round(m["out_cap_hwm_bytes"] / mib, 2),
                "out_rss_peak": round(m["out_res_peak_bytes"] / mib, 2),
            },
            "totals_mib": {
                "live_bytes": round(live_mib, 2),
                "reserved_capacity": round(reserved_mib, 2),
                "model_peak_rss": round(m["predicted_peak_rss_bytes"] / mib, 2),
                "model_decoder_overhead_rss": round(m["predicted_decoder_overhead_rss_bytes"] / mib, 2),
                "observed_vm_hwm_rss": obs_hwm_mib,
                "observed_first_touch_4k": obs_minflt_mib,
            },
            "i9_l3_spill_ratio": round(m["i9_l3_spill_ratio"], 2),
        }

    thread_scaling = [
        row_entry(wl, t, strat)
        for wl in ("wd_like_256m", "silesia_like_128m")
        for t in (1, 2, 4, 10, 20)
        for strat in ("S0_v013_baseline", "S3_striped_head_tight")
    ]
    input_size_scaling = [
        row_entry(wl, t, strat)
        for wl in ("single_chunk_4m", "multi_chunk_16m", "wd_like_64m", "wd_like_128m", "wd_like_256m")
        for t in (1, 4, 10, 20)
        for strat in ("S0_v013_baseline", "S3_striped_head_tight")
    ]

    ledger = {
        "schema": "upigz-stream-allocation-ledger/v1",
        "baseline": "upigz 0.1.3 (upigz-0.1.3.crate, sha256 171ca4d45759ee7961380f47d09abeb2cf8b45f5d0062ac7476d2d6fa25041b6)",
        "candidate": "S3_striped_head_tight (split lifetimes, striped head replay, decoupled out_cap, 1.25x TokenStream, fallible internals)",
        "thread_scaling": thread_scaling,
        "input_size_scaling": input_size_scaling,
        "allocator_residency_control": {
            "method": "MALLOC_ARENA_MAX=1 MALLOC_MMAP_THRESHOLD_=131072 vs default glibc malloc on target/upigz_win",
            "observations_mib": [
                {"workload": "wd_like_256m", "threads": 10, "default_rss_mib": 49.5, "single_arena_rss_mib": 49.3, "delta_mib": -0.2},
                {"workload": "wd_like_256m", "threads": 20, "default_rss_mib": 60.9, "single_arena_rss_mib": 60.5, "delta_mib": -0.4},
                {"workload": "silesia_like_128m", "threads": 10, "default_rss_mib": 58.0, "single_arena_rss_mib": 57.6, "delta_mib": -0.4},
                {"workload": "silesia_like_128m", "threads": 20, "default_rss_mib": 68.4, "single_arena_rss_mib": 67.3, "delta_mib": -1.1},
            ],
            "conclusion": "More than 98% of remaining candidate RSS is genuine touched pages of live input/token/output/scratch buffers, not glibc arena retention.",
        },
        "forced_oom_attribution": {
            "matrix_cases": 44,
            "v013_aborts": 27,
            "cand_aborts": 1,
            "cand_upigz_buffer_aborts": 0,
            "remaining_abort": {
                "case": "wd_like_128m lim=150MiB t=10",
                "source": "Rust libstd library/std/src/sys/pal/unix/stack_overflow.rs:230",
                "message": "failed to allocate an alternative stack: Cannot allocate memory (os error 12)",
                "mechanism": "glibc reserves 64 MiB PROT_NONE per-thread arenas under RLIMIT_AS; worker thread startup in Rust libstd invokes sigaltstack/mmap which panics/aborts inside std before entering upigz code.",
            },
        },
    }
    out = EV / "stream_allocation_ledger.json"
    out.write_text(json.dumps(ledger, indent=2) + "\n")
    print(f"Wrote allocation/lifetime ledger ({len(thread_scaling)} thread rows, {len(input_size_scaling)} size rows) to {out}")


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("freeze")
    sub.add_parser("ledger")
    p = sub.add_parser("score")
    p.add_argument("--ab-json", required=True)
    p.add_argument("--strategy", required=True)
    args = ap.parse_args()
    if args.cmd == "freeze":
        cmd_freeze(args)
    elif args.cmd == "ledger":
        cmd_ledger(args)
    else:
        cmd_score(args)


if __name__ == "__main__":
    main()
