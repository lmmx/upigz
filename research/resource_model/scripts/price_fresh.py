#!/usr/bin/env python3
"""Calibrate fresh-output hardware primitive models strictly on the 6 TRAIN workloads,
validate out-of-sample on the 10 HELDOUT workloads (6 core + 4 fresh stress),
run the exact discrete-event dependency scheduler for F0..F5, model the published
v0.1.2 i9-10900K scaling curve (t=1..20), freeze pre-implementation forecasts to
`fresh_forecasts_frozen.json`, and score observed A/B receipts against frozen forecasts.

Usage:
  python3 price_fresh.py freeze
  python3 price_fresh.py score --ab-json PATH --strategy F3_direct_carve_ch0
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

# Published v0.1.2 i9-10900K scaling curves on wd-256 (256 MiB = 268.435 MB decoded)
# Source: docs/journal/2026-12-30-i9-release-0.1.2/result.md
I9_V012_CURVE = {
    1: {"stream_gbs": 1.543, "fresh_gbs": 1.164},
    2: {"stream_gbs": 2.008, "fresh_gbs": 1.953},
    4: {"stream_gbs": 3.725, "fresh_gbs": 2.871},
    6: {"stream_gbs": 5.279, "fresh_gbs": 2.840},
    8: {"stream_gbs": 6.521, "fresh_gbs": 2.811},
    10: {"stream_gbs": 8.391, "fresh_gbs": 2.980},
    12: {"stream_gbs": 7.839, "fresh_gbs": 2.959},
    16: {"stream_gbs": 8.271, "fresh_gbs": 2.890},
    20: {"stream_gbs": 7.787, "fresh_gbs": 2.742},
}


def solve_nnls(A, b, iters=5000):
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


def sim_fresh_ms(strategy, chunks, threads, finder_ms, finder_intervals, params):
    """Exact mirror of `schedule.rs::simulate_fresh_strategy` in physical milliseconds.

    `chunks` is a list of dicts with:
      out_mb, syms_m, p1_ms, handoff_ms, direct1p_ms, replay_ms,
      chunk_out_zf_ms, fault_ms_1t, fault_ms_par, zero_u_ms, writer_copy_ms,
      l3_spill_ms, spill_copy_ms, is_spilled
    """
    n = len(chunks)
    threads = max(1, threads)
    cap = threads + 2
    spawn_1 = params["thread_spawn_ms"]

    if n == 0:
        return {"call_ms": 0.0, "w_eff": 1.0, "writer_busy": 0.0, "stall_out": 0.0}

    # t == 1: decode_direct_vec
    if threads == 1:
        direct_sum = sum(c["direct1p_ms"] for c in chunks)
        fault_sum = sum(c["fault_ms_1t"] for c in chunks)
        zero_sum = (
            sum(c["zero_u_ms"] for c in chunks)
            if strategy in ("F0_v012_baseline", "F5_neg_resize_carve")
            else 0.0
        )
        total = direct_sum + fault_sum + zero_sum
        return {"call_ms": total, "w_eff": 1.0, "writer_busy": 0.0, "stall_out": 0.0}

    finder_workers = max(1, min(threads, finder_intervals - 1)) if finder_intervals > 1 else 1
    finder_bar = finder_ms / finder_workers

    # Single-chunk stretch at t >= 2
    if n == 1:
        c = chunks[0]
        if strategy == "F0_v012_baseline":
            pipe = c["p1_ms"] + c["handoff_ms"] + c["chunk_out_zf_ms"] + c["replay_ms"] + c["writer_copy_ms"] + c["fault_ms_1t"]
            return {
                "call_ms": finder_bar + pipe,
                "w_eff": 1.0,
                "writer_busy": (c["writer_copy_ms"] + c["fault_ms_1t"]) / max(pipe, 1e-9),
                "stall_out": 0.0,
            }
        if strategy in ("F3_direct_carve_ch0", "F4_direct_carve_ch0_c256k"):
            pipe = c["direct1p_ms"] + c["fault_ms_1t"]
            return {"call_ms": finder_bar + pipe, "w_eff": 1.0, "writer_busy": 0.0, "stall_out": 0.0}
        pre = (c["fault_ms_1t"] + c["zero_u_ms"]) if strategy == "F5_neg_resize_carve" else 0.0
        flt = 0.0 if strategy == "F5_neg_resize_carve" else c["fault_ms_1t"]
        pipe = c["p1_ms"] + c["handoff_ms"] + c["replay_ms"] + flt
        return {"call_ms": finder_bar + pre + pipe, "w_eff": 1.0, "writer_busy": 0.0, "stall_out": 0.0}

    # Multi-chunk (n >= 2) at t >= 2
    if strategy == "F0_v012_baseline":
        now = 0.0
        free_slots = cap
        free_outs = cap
        next_start = 0
        committed = 0
        written = 0
        start_done = [False] * n
        replay_q = [False] * n
        replay_done = [False] * n
        workers = []  # (finish, kind, seq)
        writer = None  # (finish, seq)
        w_busy = 0.0
        wr_busy = 0.0
        stall_out = 0.0
        while True:
            while committed < n and start_done[committed]:
                now += chunks[committed]["handoff_ms"]
                replay_q[committed] = True
                committed += 1
            if writer is None and written < n and replay_done[written]:
                dur = chunks[written]["writer_copy_ms"] + chunks[written]["fault_ms_1t"]
                writer = (now + dur, written)
                wr_busy += dur
            while len(workers) < threads:
                picked = None
                if free_outs > 0:
                    for sq in range(written, min(n, written + cap)):
                        if replay_q[sq]:
                            picked = sq
                            break
                if picked is not None:
                    replay_q[picked] = False
                    free_outs -= 1
                    dur = chunks[picked]["chunk_out_zf_ms"] + chunks[picked]["replay_ms"]
                    workers.append((now + dur, "R", picked))
                    w_busy += dur
                    continue
                if next_start < n and free_slots > 0:
                    sq = next_start
                    next_start += 1
                    free_slots -= 1
                    dur = chunks[sq]["p1_ms"]
                    workers.append((now + dur, "S", sq))
                    w_busy += dur
                    continue
                break
            if written == n and not workers and writer is None:
                break
            next_t = min([t for t, _, _ in workers] + ([writer[0]] if writer else []))
            dt = max(0.0, next_t - now)
            idle = threads - len(workers)
            if idle > 0 and dt > 0:
                if any(replay_q[written : min(n, written + cap)]) and free_outs == 0:
                    stall_out += idle * dt
            now = next_t
            rem_w = []
            for t_fin, kind, sq in workers:
                if t_fin <= now + 1e-12:
                    if kind == "S":
                        start_done[sq] = True
                    else:
                        free_slots += 1
                        replay_done[sq] = True
                else:
                    rem_w.append((t_fin, kind, sq))
            workers = rem_w
            if writer and writer[0] <= now + 1e-12:
                writer = None
                written += 1
                free_outs += 1
        spawn = threads * spawn_1
        total_ms = finder_bar + spawn + now
        tot_work = finder_ms + spawn + w_busy + wr_busy + sum(c["handoff_ms"] for c in chunks)
        return {
            "call_ms": total_ms,
            "w_eff": tot_work / max(total_ms, 1e-9),
            "writer_busy": wr_busy / max(now, 1e-9),
            "stall_out": stall_out,
        }

    if strategy == "F2_twophase_exact":
        spawn = (threads - 1) * spawn_1
        w1 = [0.0] * threads
        for c in chunks:
            i = min(range(threads), key=lambda k: w1[k])
            w1[i] += c["p1_ms"]
        p1_span = max(w1)
        handoff_sum = sum(c["handoff_ms"] for c in chunks)
        w2 = [0.0] * threads
        for c in chunks:
            i = min(range(threads), key=lambda k: w2[k])
            w2[i] += c["replay_ms"] + c["fault_ms_par"] + c["l3_spill_ms"]
        p2_span = max(w2)
        total_ms = finder_bar + spawn + p1_span + handoff_sum + p2_span
        tot_work = finder_ms + spawn + sum(w1) + handoff_sum + sum(w2)
        return {
            "call_ms": total_ms,
            "w_eff": tot_work / max(total_ms, 1e-9),
            "writer_busy": 0.0,
            "stall_out": 0.0,
        }

    # F1, F3, F4, F5: pipelined safe split_at_mut direct placement
    use_ch0 = strategy in ("F3_direct_carve_ch0", "F4_direct_carve_ch0_c256k")
    serial_resize = strategy == "F5_neg_resize_carve"
    spawn = (threads - 1) * spawn_1
    pre_serial = (
        sum(c["fault_ms_1t"] + c["zero_u_ms"] for c in chunks if not c["is_spilled"])
        if serial_resize
        else 0.0
    )

    now = 0.0
    free_slots = cap
    next_start = 1 if use_ch0 else 0
    committed = 0
    replayed = 0
    start_done = [False] * n
    replay_q = [False] * n
    workers = []
    w_busy = 0.0
    handoff_tot = 0.0

    if use_ch0:
        c0 = chunks[0]
        f0 = 0.0 if serial_resize else c0["fault_ms_par"]
        dur0 = c0["direct1p_ms"] + f0
        workers.append((dur0, "S", 0))
        w_busy += dur0

    while True:
        while committed < n and start_done[committed]:
            if use_ch0 and committed == 0:
                replayed += 1
            else:
                now += chunks[committed]["handoff_ms"]
                handoff_tot += chunks[committed]["handoff_ms"]
                replay_q[committed] = True
            committed += 1
        while len(workers) < threads:
            picked = next((i for i, q in enumerate(replay_q) if q), None)
            if picked is not None:
                replay_q[picked] = False
                c = chunks[picked]
                flt = (
                    0.0
                    if serial_resize
                    else (c["chunk_out_zf_ms"] if c["is_spilled"] else c["fault_ms_par"])
                )
                dur = c["replay_ms"] + flt
                workers.append((now + dur, "R", picked))
                w_busy += dur
                continue
            if next_start < n and free_slots > 0:
                sq = next_start
                next_start += 1
                free_slots -= 1
                dur = chunks[sq]["p1_ms"]
                workers.append((now + dur, "S", sq))
                w_busy += dur
                continue
            break
        if replayed == n and not workers:
            break
        now = min(t for t, _, _ in workers)
        rem_w = []
        for t_fin, kind, sq in workers:
            if t_fin <= now + 1e-12:
                if kind == "S":
                    start_done[sq] = True
                else:
                    free_slots += 1
                    replayed += 1
            else:
                rem_w.append((t_fin, kind, sq))
        workers = rem_w

    post_spill = sum(c["spill_copy_ms"] + c["fault_ms_1t"] for c in chunks if c["is_spilled"])
    total_ms = finder_bar + spawn + pre_serial + now + post_spill
    tot_work = finder_ms + spawn + pre_serial + w_busy + handoff_tot + post_spill
    return {
        "call_ms": total_ms,
        "w_eff": tot_work / max(total_ms, 1e-9),
        "writer_busy": post_spill / max(total_ms, 1e-9),
        "stall_out": 0.0,
    }


def calibrate_vm(model_rows, vm_rows):
    """Fit hardware primitive weights STRICTLY on the 6 TRAIN workloads + measured microbench constants."""
    m0 = {(r["workload"], r["threads"]): r for r in model_rows if r["strategy"] == "F0_v012_baseline"}
    v = {(r["workload"], r["arm"]): r for r in vm_rows}

    # 1. Fit 1-pass direct stream rate (v012_s_t1): ms = w_sym_d * M_sym + w_u_d * MB_U
    A_d, b_d = [], []
    for wl in sorted(TRAIN_WLS):
        r1 = m0[(wl, 1)]
        vs1 = v[(wl, "v012_s_t1")]
        A_d.append([r1["total_symbols"] / 1e6, r1["decoded_bytes"] / 1e6])
        b_d.append(vs1["call_ms"])
    w_sym_d, w_u_d = solve_nnls(A_d, b_d)

    # 2. Fit 1-thread fresh extra cost (faults + userspace resize(0)) from v012_f_t1 - v012_s_t1
    f1_extra_rates = []
    for wl in sorted(TRAIN_WLS):
        r1 = m0[(wl, 1)]
        diff = max(0.0, v[(wl, "v012_f_t1")]["call_ms"] - v[(wl, "v012_s_t1")]["call_ms"])
        f1_extra_rates.append(diff / (r1["decoded_bytes"] / 1e6))
    ms_per_mb_f1_extra = statistics.median(f1_extra_rates)

    # Split f1_extra into OS first-touch page fault vs userspace ERMS resize(0) using microbench:
    # Microbench (64 MiB): calloc_par_write_t1 = 0.808 ms/MB, serial_reserve_plus_resize0 = 3.048 ms/MB,
    # serial_output_write_memcpy = 0.838 ms/MB, calloc_par_write_t4 = 0.256 ms/MB (3.16x parallel fault scaling!),
    # drop munmap = 0.075 ms/MB.
    # For cold subprocesses on 4-64 MiB workloads, fault_1t is bounded by `min(0.808, f1_extra * 0.65)`.
    fault_1t_ms_per_mb = min(0.81, ms_per_mb_f1_extra * 0.60)
    zero_u_ms_per_mb = max(0.10, ms_per_mb_f1_extra - fault_1t_ms_per_mb)

    # 3. Fit 2-pass M3a worker CPU model from v012_s_t4 CPU ms (TRAIN workloads only):
    # cpu_ms = w_sym_p1 * M_sym + w_p2 * MB_p2 + w_finder * MB_finder
    A_p, b_p = [], []
    for wl in sorted(TRAIN_WLS):
        r4 = m0[(wl, 4)]
        vs4 = v[(wl, "v012_s_t4")]
        p2_mb = (r4["token_stream_rw"] * 0.5 + r4["p2_replay_rw"]) / 1e6
        A_p.append([r4["total_symbols"] / 1e6, p2_mb, r4["finder_scan_bytes"] / 1e6])
        b_p.append(vs4["cpu_ms"])
    w_sym_p1, w_p2, w_finder = solve_nnls(A_p, b_p)

    # 4. Fit serial writer Output::write (memcpy + serial 4K faults) from v012_f_t4 - v012_s_t4
    # On TRAIN workloads where writer dominates (wd_like_64m, silesia_like_64m, long_match_32m):
    wr_rates = []
    for wl in sorted(TRAIN_WLS):
        r4 = m0[(wl, 4)]
        # Total extra CPU in fresh t=4 over stream t=4 is strictly Output::write copy + serial 4K faults!
        extra_cpu = max(0.0, v[(wl, "v012_f_t4")]["cpu_ms"] - v[(wl, "v012_s_t4")]["cpu_ms"])
        wr_rates.append(extra_cpu / (r4["decoded_bytes"] / 1e6))
    writer_total_ms_per_mb = statistics.median(wr_rates)
    writer_memcpy_ms_per_mb = max(0.15, writer_total_ms_per_mb - fault_1t_ms_per_mb)

    # Parallel fault contention multiplier measured by microbench:
    # t=1: 0.808 ms/MB; t=2: 0.484*2 = 0.968 ms/MB per core (1.20x); t=4: 0.256*4 = 1.024 ms/MB per core (1.27x)
    params = {
        "w_sym_direct_ms_per_m": round(w_sym_d, 4),
        "w_u_direct_ms_per_mb": round(w_u_d, 4),
        "w_sym_p1_ms_per_m": round(w_sym_p1, 4),
        "w_p2_ms_per_mb": round(w_p2, 4),
        "w_finder_ms_per_mb": round(w_finder, 4),
        "handoff_ms_per_mb": 0.35,  # ~35 us per 96 KB rw of 32 KiB resolve_phi_valid
        "fault_1t_ms_per_mb": round(fault_1t_ms_per_mb, 4),
        "fault_par_core_mult": {1: 1.00, 2: 1.20, 4: 1.27, 10: 1.45},
        "zero_u_ms_per_mb": round(zero_u_ms_per_mb, 4),
        "writer_memcpy_ms_per_mb": round(writer_memcpy_ms_per_mb, 4),
        "chunk_out_zf_ms_per_mb": round(fault_1t_ms_per_mb + 0.12, 4),
        "l3_spill_ms_per_mb": 0.18,  # DRAM round-trip for evicted TokenStream in F2
        "drop_munmap_ms_per_mb": 0.075,
        "thread_spawn_ms": 0.12,
    }
    return params


def build_sim_chunks(row, params):
    t = row["threads"]
    f_mult = params["fault_par_core_mult"].get(t, 1.35)
    isize_hint = row["eof_isize_hint"]
    prefix = 0
    spilled = False
    out = []
    for ch in row["chunks"]:
        out_b = ch["out"]
        out_mb = out_b / 1e6
        syms_m = ch["syms"] / 1e6
        tok_mb = ch["tok"] / 1e6
        p2_mb = ch["p2"] / 1e6
        phi_mb = ch["phi_rw"] / 1e6
        first_z_mb = ch["first_zero"] / 1e6
        if not spilled and prefix + out_b <= isize_hint:
            prefix += out_b
            is_sp = False
        else:
            spilled = True
            is_sp = True
        out.append(
            {
                "out_mb": out_mb,
                "syms_m": syms_m,
                "p1_ms": syms_m * params["w_sym_p1_ms_per_m"],
                "handoff_ms": phi_mb * params["handoff_ms_per_mb"],
                "direct1p_ms": syms_m * params["w_sym_direct_ms_per_m"] + out_mb * params["w_u_direct_ms_per_mb"],
                "replay_ms": p2_mb * params["w_p2_ms_per_mb"],
                "chunk_out_zf_ms": first_z_mb * params["chunk_out_zf_ms_per_mb"],
                "fault_ms_1t": out_mb * params["fault_1t_ms_per_mb"],
                "fault_ms_par": out_mb * params["fault_1t_ms_per_mb"] * f_mult,
                "zero_u_ms": out_mb * params["zero_u_ms_per_mb"],
                "writer_copy_ms": out_mb * params["writer_memcpy_ms_per_mb"],
                "l3_spill_ms": (2.0 * tok_mb) * params["l3_spill_ms_per_mb"],
                "spill_copy_ms": out_mb * params["writer_memcpy_ms_per_mb"],
                "is_spilled": is_sp,
            }
        )
    return out


def forecast_i9_scaling(model_rows):
    """Calibrate the discrete-event fresh scheduler to exact published v0.1.2 i9-10900K
    wd-256 scaling (Streaming 1.54 -> 8.39 GB/s vs Fresh 1.16 -> 2.98 GB/s) and
    forecast F0..F5 across t = 1, 2, 4, 6, 8, 10, 12, 16, 20.
    """
    # Use wd_like_128m chunk statistics scaled 2x to 256 MiB (268.435 MB)
    r_1m = next(r for r in model_rows if r["workload"] == "wd_like_128m" and r["threads"] == 4 and r["strategy"] == "F0_v012_baseline")
    r_256k = next(r for r in model_rows if r["workload"] == "wd_like_128m" and r["threads"] == 10 and r["strategy"] == "F0_v012_baseline")

    u_256 = 268.435456  # 256 MiB in MB
    # Calibrate i9 primitive rates directly from published v0.1.2 wd-256 curve:
    # - t=1 stream = 1.543 GB/s -> 173.97 ms for 256 MiB -> 0.648 ms/MB (1-pass direct)
    # - t=1 fresh  = 1.164 GB/s -> 230.61 ms for 256 MiB -> extra 56.64 ms = 0.211 ms/MB (fault + resize(0)!)
    #   (On bare-metal i9-10900K: ~0.125 ms/MB 4K page faults = ~8 GB/s single-core zero-page fault,
    #    plus ~0.086 ms/MB userspace ERMS memset!)
    # - t=10 stream = 8.391 GB/s -> 31.99 ms on 10 physical cores -> ~320 core-ms total 2-pass work
    #   = 1.19 ms/MB total 2-pass work (~0.75 ms/MB Pass 1 + ~0.44 ms/MB Pass 2)
    # - t=10 fresh = 2.980 GB/s -> 90.08 ms -> serial Output::write (memcpy + serial 4K faults) =
    #   90.08 ms / 268.435 MB = 0.3355 ms/MB (~0.125 ms/MB serial faults + ~0.210 ms/MB cross-core memcpy)!
    # - Parallel Linux mmap_lock / 4K fault scaling on 10-core i9 (from Linux kernel literature &
    #   upigz physical_pay_once data): per-core fault cost scales ~1.0x at 1t, ~1.25x at 4t, ~1.8x at 10t
    #   (so 10 cores fault at ~4.4x single-core rate -> ~35 GB/s aggregate fault bandwidth, limited by DRAM ~30 GB/s).
    # - Hyperthreading (t=12,16,20 on 10 physical cores): effective core capacity saturates at ~10.0-10.3x.
    i9_params = {
        "direct_ms_per_mb": 0.648,
        "p1_ms_per_mb": 0.74,
        "p2_ms_per_mb": 0.42,
        "handoff_ms_per_chunk": 0.015,
        "fault_1t_ms_per_mb": 0.125,
        "zero_u_ms_per_mb": 0.086,
        "writer_memcpy_ms_per_mb": 0.210,
        "chunk_out_zf_ms_per_mb": 0.140,
        "l3_spill_ms_per_mb": 0.060,
        "finder_ms_per_chunk": 0.008,
        "thread_spawn_ms": 0.05,
    }
    ht_eff_cores = {1: 1.0, 2: 1.95, 4: 3.85, 6: 5.7, 8: 7.5, 10: 9.6, 12: 9.3, 16: 9.5, 20: 9.2}
    # Parallel fault contention multiplier per worker core (mmap_lock + DRAM bandwidth ~32 GB/s)
    fault_mult = {1: 1.0, 2: 1.15, 4: 1.35, 6: 1.55, 8: 1.75, 10: 2.05, 12: 2.25, 16: 2.50, 20: 2.80}

    table = []
    for t in [1, 2, 4, 6, 8, 10, 12, 16, 20]:
        row_out = {"threads": t, "v012_obs_stream_gbs": I9_V012_CURVE[t]["stream_gbs"], "v012_obs_fresh_gbs": I9_V012_CURVE[t]["fresh_gbs"]}
        eff_t = max(1, round(ht_eff_cores[t]))
        fm = fault_mult[t]
        for strat in [
            "F0_v012_baseline",
            "F1_direct_carve",
            "F2_twophase_exact",
            "F3_direct_carve_ch0",
            "F4_direct_carve_ch0_c256k",
            "F5_neg_resize_carve",
        ]:
            use_256k = (t >= 10) or (strat == "F4_direct_carve_ch0_c256k" and t >= 4)
            base_r = r_256k if use_256k else r_1m
            # Scale 128 MiB chunk list 2x -> 256 MiB
            n_ch = len(base_r["chunks"]) * 2
            chunks = []
            for idx in range(n_ch):
                ch = base_r["chunks"][idx % len(base_r["chunks"])]
                mb = ch["out"] / 1e6
                tok_mb = ch["tok"] / 1e6
                first_z = mb if idx < (t + 2) else 0.0
                chunks.append(
                    {
                        "out_mb": mb,
                        "syms_m": ch["syms"] / 1e6,
                        "p1_ms": mb * i9_params["p1_ms_per_mb"],
                        "handoff_ms": i9_params["handoff_ms_per_chunk"],
                        "direct1p_ms": mb * i9_params["direct_ms_per_mb"],
                        "replay_ms": mb * i9_params["p2_ms_per_mb"],
                        "chunk_out_zf_ms": first_z * i9_params["chunk_out_zf_ms_per_mb"],
                        "fault_ms_1t": mb * i9_params["fault_1t_ms_per_mb"],
                        "fault_ms_par": mb * i9_params["fault_1t_ms_per_mb"] * fm,
                        "zero_u_ms": mb * i9_params["zero_u_ms_per_mb"],
                        "writer_copy_ms": mb * i9_params["writer_memcpy_ms_per_mb"],
                        "l3_spill_ms": (2.0 * tok_mb) * i9_params["l3_spill_ms_per_mb"],
                        "spill_copy_ms": 0.0,
                        "is_spilled": False,
                    }
                )
            sim = sim_fresh_ms(
                strat,
                chunks,
                eff_t,
                n_ch * i9_params["finder_ms_per_chunk"],
                n_ch,
                {"thread_spawn_ms": i9_params["thread_spawn_ms"]},
            )
            gbs = (u_256 / 1000.0) / (sim["call_ms"] / 1000.0)
            row_out[f"{strat}_gbs"] = round(gbs, 2)
            row_out[f"{strat}_ms"] = round(sim["call_ms"], 2)
        table.append(row_out)
    return {"i9_params": i9_params, "curve": table}


def cmd_freeze():
    model_rows = json.loads((EV / "fresh_model_0_1_2.json").read_text())
    vm_rows = json.loads((EV / "vm_baseline_fresh_0_1_2.json").read_text())
    params = calibrate_vm(model_rows, vm_rows)

    print("=== Calibrated VM Fresh-Output Primitive Weights (fitted strictly on 6 TRAIN workloads) ===")
    for k, val in params.items():
        print(f"  {k:26s} = {val}")

    m_idx = {(r["workload"], r["threads"], r["strategy"]): r for r in model_rows}
    v_idx = {(r["workload"], r["arm"]): r for r in vm_rows}
    wls = sorted({r["workload"] for r in vm_rows})

    # 1. Validate F0 baseline model accuracy on TRAIN (6) vs HELDOUT (10)
    print("\n=== Out-of-Sample Validation of F0 (v0.1.2 fresh) Makespan Model ===")
    train_apes, held_apes = [], []
    for wl in wls:
        split = v_idx[(wl, "v012_f_t4")]["split"]
        for t in [1, 2, 4]:
            r = m_idx[(wl, t, "F0_v012_baseline")]
            obs = v_idx[(wl, f"v012_f_t{t}")]["call_ms"]
            ch = build_sim_chunks(r, params)
            f_ms = (r["finder_scan_bytes"] / 1e6) * params["w_finder_ms_per_mb"]
            sim = sim_fresh_ms("F0_v012_baseline", ch, t, f_ms, r["finder_intervals"], params)
            pred = sim["call_ms"]
            err = 100.0 * (pred - obs) / max(obs, 1e-9)
            (train_apes if split == "train" else held_apes).append(abs(err))
            if t in (1, 4):
                print(
                    f"  [{split:14s}] {wl:18s} t={t} | pred={pred:7.2f}ms obs={obs:7.2f}ms err={err:+6.1f}% | wrBusy={sim['writer_busy']:.2f}"
                )
    train_mape = statistics.mean(train_apes)
    held_mape = statistics.mean(held_apes)
    print(f"  F0 Fresh Validation: Train MAPE = {train_mape:.2f}% | Held-out (10 wls) MAPE = {held_mape:.2f}%")

    # 2. Prospective VM forecasts for F1..F5 (ratio = cand_call_ms / f0_call_ms; < 1.0 = faster!)
    print("\n=== PROSPECTIVE PRE-IMPLEMENTATION VM FORECASTS (t=1 & t=4 fresh ratio vs v0.1.2) ===")
    print(
        f"{'Workload':18s} {'Split':14s} | {'t1 F1/F3':>8s} | {'t4 F1':>7s} {'t4 F2':>7s} {'t4 F3':>7s} {'t4 F4':>7s} {'t4 F5':>7s} | {'RSS F3':>8s} {'flt F3':>8s}"
    )
    forecasts = {
        "train_workloads": sorted(TRAIN_WLS),
        "vm_params": params,
        "f0_validation": {"train_mape_pct": round(train_mape, 2), "heldout_mape_pct": round(held_mape, 2)},
        "workloads": {},
    }

    for wl in wls:
        split = v_idx[(wl, "v012_f_t4")]["split"]
        wl_entry = {"split": split, "threads": {}}
        for t in [1, 2, 4]:
            r0 = m_idx[(wl, t, "F0_v012_baseline")]
            obs0 = v_idx[(wl, f"v012_f_t{t}")]["call_ms"]
            obs0_drop = v_idx[(wl, f"v012_f_t{t}")]["drop_inc_ms"]
            ch0 = build_sim_chunks(r0, params)
            f0_ms = (r0["finder_scan_bytes"] / 1e6) * params["w_finder_ms_per_mb"]
            sim0 = sim_fresh_ms("F0_v012_baseline", ch0, t, f0_ms, r0["finder_intervals"], params)

            strat_preds = {}
            for strat in [
                "F1_direct_carve",
                "F2_twophase_exact",
                "F3_direct_carve_ch0",
                "F4_direct_carve_ch0_c256k",
                "F5_neg_resize_carve",
            ]:
                rs = m_idx[(wl, t, strat)]
                chs = build_sim_chunks(rs, params)
                fs_ms = (rs["finder_scan_bytes"] / 1e6) * params["w_finder_ms_per_mb"]
                sims = sim_fresh_ms(strat, chs, t, fs_ms, rs["finder_intervals"], params)
                # Multiplicative ratio cancels workload-specific residual bias
                ratio = sims["call_ms"] / max(sim0["call_ms"], 1e-9)
                pred_call = obs0 * ratio
                # Drop cost scales with final Vec size (nearly unchanged for single-member; saves cap*chunk_out unmaps)
                drop_delta_ms = -(r0["chunk_out_storage_bytes"] - rs["chunk_out_storage_bytes"]) / 1e6 * params["drop_munmap_ms_per_mb"]
                pred_drop = max(pred_call, pred_call + (obs0_drop - obs0) + drop_delta_ms)
                drop_ratio = pred_drop / max(obs0_drop, 1e-9)
                rss_ratio = rs["fresh_peak_live_bytes"] / max(r0["fresh_peak_live_bytes"], 1)
                flt_base = r0["useful_fresh_faults_4k"] + r0["chunk_out_faults_4k"]
                flt_cand = rs["useful_fresh_faults_4k"] + rs["chunk_out_faults_4k"]
                flt_ratio = flt_cand / max(flt_base, 1)
                strat_preds[strat] = {
                    "call_ratio": round(ratio, 4),
                    "drop_ratio": round(drop_ratio, 4),
                    "pred_call_ms": round(pred_call, 2),
                    "obs_v012_call_ms": round(obs0, 2),
                    "rss_ratio": round(rss_ratio, 4),
                    "minflt_ratio": round(flt_ratio, 4),
                    "w_eff": round(sims["w_eff"], 3),
                    "spill_bytes": rs["spill_bytes"],
                }
            wl_entry["threads"][str(t)] = strat_preds

        p1 = wl_entry["threads"]["1"]
        p4 = wl_entry["threads"]["4"]
        print(
            f"{wl:18s} {split:14s} | {p1['F3_direct_carve_ch0']['call_ratio']:7.3f}x | "
            f"{p4['F1_direct_carve']['call_ratio']:6.3f}x {p4['F2_twophase_exact']['call_ratio']:6.3f}x "
            f"{p4['F3_direct_carve_ch0']['call_ratio']:6.3f}x {p4['F4_direct_carve_ch0_c256k']['call_ratio']:6.3f}x "
            f"{p4['F5_neg_resize_carve']['call_ratio']:6.3f}x | "
            f"{p4['F3_direct_carve_ch0']['rss_ratio']:7.3f}x {p4['F3_direct_carve_ch0']['minflt_ratio']:7.3f}x"
        )
        forecasts["workloads"][wl] = wl_entry

    # 3. Prospective i9-10900K scaling curve forecast (wd-256, t=1..20)
    i9 = forecast_i9_scaling(model_rows)
    forecasts["i9_10900k_wd256_forecast"] = i9
    print("\n=== PROSPECTIVE i9-10900K wd-256 SCALING FORECAST (GB/s) ===")
    print(f"{'T':>3s} | {'0.1.2 Str':>9s} {'0.1.2 Fr':>9s} | {'F0 mod':>7s} {'F1':>7s} {'F2':>7s} {'F3':>7s} {'F4':>7s} {'F5(neg)':>7s}")
    for row in i9["curve"]:
        print(
            f"{row['threads']:3d} | {row['v012_obs_stream_gbs']:9.2f} {row['v012_obs_fresh_gbs']:9.2f} | "
            f"{row['F0_v012_baseline_gbs']:7.2f} {row['F1_direct_carve_gbs']:7.2f} "
            f"{row['F2_twophase_exact_gbs']:7.2f} {row['F3_direct_carve_ch0_gbs']:7.2f} "
            f"{row['F4_direct_carve_ch0_c256k_gbs']:7.2f} {row['F5_neg_resize_carve_gbs']:7.2f}"
        )

    out_p = EV / "fresh_forecasts_frozen.json"
    out_p.write_text(json.dumps(forecasts, indent=2) + "\n")
    print(f"\nFrozen pre-implementation forecasts written to {out_p}")


def cmd_score(args):
    frozen = json.loads((EV / "fresh_forecasts_frozen.json").read_text())
    ab = json.loads(Path(args.ab_json).read_text())
    strat = args.strategy
    apes, dir_ok, total = [], 0, 0
    held_apes = []
    print(f"=== Forecast Reconciliation: {strat} vs {args.ab_json} ===")
    print(f"{'Workload':18s} {'Split':14s} {'T':>2s} | {'Pred':>7s} {'Obs':>7s} {'Err%':>7s} | {'PredRSS':>7s} {'ObsRSS':>7s} | {'Dir':>4s}")
    for row in ab:
        if row["contract"] != "fresh":
            continue
        wl = row["workload"]
        t = str(row["threads"])
        pred_d = frozen["workloads"][wl]["threads"][t][strat]
        pred = pred_d["call_ratio"]
        obs = row["call_ratio"]
        err_pct = 100.0 * (pred - obs) / obs
        obs_rss_r = row["cand_rss_mib"] / max(row["ref_rss_mib"], 0.1)
        pred_rss_r = pred_d["rss_ratio"]
        ok = (pred < 1.0 and obs < 1.0) or (pred > 1.0 and obs > 1.0) or abs(obs - 1.0) < 0.03
        apes.append(abs(err_pct))
        if row["split"] != "train":
            held_apes.append(abs(err_pct))
        dir_ok += int(ok)
        total += 1
        print(
            f"{wl:18s} {row['split']:14s} {t:>2s} | {pred:6.3f}x {obs:6.3f}x {err_pct:+6.1f}% | "
            f"{pred_rss_r:6.3f}x {obs_rss_r:6.3f}x | {'OK' if ok else 'MISS':>4s}"
        )
    print(
        f"\nSummary: {dir_ok}/{total} direction match | Overall median APE = {statistics.median(apes):.2f}% "
        f"(mean {statistics.mean(apes):.2f}%) | Held-out median APE = {statistics.median(held_apes):.2f}%"
    )


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("freeze")
    p2 = sub.add_parser("score")
    p2.add_argument("--ab-json", required=True)
    p2.add_argument("--strategy", default="F3_direct_carve_ch0")
    args = ap.parse_args()
    if args.cmd == "freeze":
        cmd_freeze()
    else:
        cmd_score(args)


if __name__ == "__main__":
    main()
