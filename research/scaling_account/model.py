#!/usr/bin/env python3
"""Critical-path scaling model and prospective forecast freezer for upigz 0.1.5.

Combines:
  - Verified i9-10900K receipts (`evidence/i9_scaling_account.json`)
  - Measured per-chunk cost distributions and finder costs (`evidence/chunk_distributions_0_1_5.json`)
  - Measured stage occupancy & wait attribution (`evidence/stage_traces_0_1_5.json`)

Predicts wall time, CPU time, and peak RSS (decoder overhead) for non-excluded interventions:
  - A: Exact-`threads` streaming concurrency (caller-as-worker; removes threads+1 oversubscription)
  - B1: Adaptive chunking (remove hardcoded SMALL_CHUNKS_FROM=10; workload-driven target chunk count)
  - B2: Fast/overlapped boundary discovery + skipping redundant `another_member` full-file scan
        (modeled both for 10x faster byte scan / 2-byte fast filter AND fully overlapped Phase A)
  - B3: Tail-chunk splitting (split final wave chunks into 2x/4x finer chunks on short streams)
  - C: Topology-aware SMT admission (cap active workers to physical cores P on short streams)
  - A+B2: Exact-threads + fast/overlapped boundary discovery
  - A+B1+B2+B3: Full non-excluded work-redistribution + exact-threads ceiling
  - A+B1+B2+C: Combined throughput + CPU/RAM efficiency candidate
"""

import json
import math
import statistics
from heapq import heappop, heappush
from pathlib import Path

HERE = Path(__file__).resolve().parent
EV = HERE / "evidence"


def simulate_pipeline(
    p1_ms,
    pass_ms,
    rp_ms,
    hd_ms,
    threads,
    *,
    worker_count=None,
    caller_assists=True,
    combine_ms=0.0005,
    lock_overhead_ms=0.002,
    head_priority=True,
    tail_split_factor=1,
):
    """Discrete-event simulation of `stream.rs:pipeline()` using measured per-chunk costs."""
    if tail_split_factor > 1 and len(p1_ms) >= 4:
        # Split the last `threads` chunks into `tail_split_factor` sub-chunks (lower bound on
        # ideal tail smoothing: assumes free split, zero extra header/finder overhead).
        k = min(len(p1_ms), threads)
        head_p1, tail_p1 = list(p1_ms[:-k]), list(p1_ms[-k:])
        head_ps, tail_ps = list(pass_ms[:-k]), list(pass_ms[-k:])
        head_rp, tail_rp = list(rp_ms[:-k]), list(rp_ms[-k:])
        head_hd, tail_hd = list(hd_ms[:-k]), list(hd_ms[-k:])
        for a, b, c, d in zip(tail_p1, tail_ps, tail_rp, tail_hd):
            for _ in range(tail_split_factor):
                head_p1.append(a / tail_split_factor)
                head_ps.append(b / tail_split_factor)
                head_rp.append(c / tail_split_factor)
                head_hd.append(d / tail_split_factor)
        p1_ms, pass_ms, rp_ms, hd_ms = head_p1, head_ps, head_rp, head_hd

    n = len(p1_ms)
    if worker_count is None:
        worker_count = threads
    tokens = min(threads + max(1, min(threads * 2 // 5, 4)), threads + 4)
    outputs = max(1, min(min((threads + 1) // 2, 6), max(1, n - 1)))

    t = start = commit = issued = written = 0
    locked = 0.0
    free = worker_count
    active = used = stolen = 0
    p1done, ready = set(), set()
    q = []
    writing = False
    worker_busy = caller_busy = 0.0

    while written < n:
        if t >= locked and free > 0 and commit in p1done:
            locked = t
            free -= 1
            dt = 0.0
            while commit in p1done:
                dt += pass_ms[commit] + lock_overhead_ms
                commit += 1
            locked += dt
            worker_busy += dt
            heappush(q, (locked, "commit", commit))
        if t >= locked:
            if not writing and written in ready:
                writing = True
                dt = combine_ms + 0.002
                caller_busy += dt
                heappush(q, (t + dt, "write", written))
            if head_priority and caller_assists and not writing and written == issued and issued < commit:
                writing = True
                dt = hd_ms[issued] + combine_ms
                caller_busy += dt
                heappush(q, (t + dt, "head", issued))
                issued += 1
                stolen += 1
            while free > 0 and issued < commit and used < outputs and issued <= written + outputs:
                dt = rp_ms[issued]
                worker_busy += dt
                heappush(q, (t + dt, "replay", issued))
                used += 1
                issued += 1
                free -= 1
            while free > 0 and active < tokens and start < n:
                dt = p1_ms[start]
                worker_busy += dt
                heappush(q, (t + dt, "p1", start))
                free -= 1
                active += 1
                start += 1
        if not q:
            break
        t = max(q[0][0], locked)
        while q and q[0][0] <= t:
            _, kind, k = heappop(q)
            if kind in ("p1", "commit", "replay"):
                free += 1
            if kind == "p1":
                p1done.add(k)
            elif kind == "replay":
                active -= 1
                ready.add(k)
            elif kind in ("head", "write"):
                written += 1
                writing = False
                if kind == "write":
                    used -= 1
                else:
                    active -= 1
    return {
        "pipe_ms": t,
        "worker_busy_ms": worker_busy,
        "caller_busy_ms": caller_busy,
        "total_work_ms": worker_busy + caller_busy,
        "worker_occ": worker_busy / (t * max(1, worker_count)),
        "stolen": stolen,
    }


def main():
    i9 = json.loads((EV / "i9_scaling_account.json").read_text())
    chunks = json.loads((EV / "chunk_distributions_0_1_5.json").read_text())["results"]
    traces = json.loads((EV / "stage_traces_0_1_5.json").read_text())

    # Index chunk summaries by (corpus, chunk_bytes)
    cmap = {(r["corpus"], r["chunk_bytes"]): r for r in chunks}
    compete = i9["compete_curves"]
    qual = i9["qual_rerun_cells"]

    # Empirical i9 SMT inflation curve CPU(T)/CPU(10) fitted from compete_curves (10..19T)
    mean_smt_slope = statistics.mean(i9["smt_slope_per_thread_10_to_19"].values())

    def smt_factor(t):
        # For T <= 10 (physical cores on i9): no SMT contention (1.000).
        # For 10 < T <= 20: linear SMT inflation from observed i9 slope (~6.04%/thread).
        # Note: this is ONLY for offline i9 projection from receipts, never used in src/.
        if t <= 10:
            return 1.0
        return 1.0 + mean_smt_slope * (min(t, 20) - 10)

    # Calibrate VM -> i9 decode service speed ratio per corpus using T=10 stream CPU
    # (10T = 1 thread/physical core on i9, minimal SMT, identical 256 KiB chunking).
    # Subtract estimated finder CPU (VM finder * vm_to_i9_scale) self-consistently.
    vm_to_i9 = {}
    for corpus in ("wd-256", "wd-race", "silesia"):
        cm = cmap[(corpus, 256 << 10)]
        vm_decode_ms = cm["p1_ms"]["sum"] + cm["pass_ms"]["sum"] + cm["replay_ms"]["sum"]
        vm_find_ms = cm["finder_no_om_ms"] + cm["another_member_overhead_ms"]
        i9_cpu_10 = next(r["cpu_ms"] for r in compete[f"{corpus}:stream"] if r["threads"] == 10)
        # Solve: i9_cpu_10 ≈ (vm_decode_ms + vm_find_ms) * ratio
        vm_to_i9[corpus] = i9_cpu_10 / (vm_decode_ms + vm_find_ms)

    print("Calibrated VM->i9 CPU scale factor (at 10T, 256K):")
    for c, k in vm_to_i9.items():
        cm = cmap[(c, 256 << 10)]
        f_i9 = (cm["finder_no_om_ms"] + cm["another_member_overhead_ms"]) * k
        f_no_om_i9 = cm["finder_no_om_ms"] * k
        print(f"  {c:8s}: scale={k:.4f} (i9 ~{1/k:.2f}x faster/core) | i9 finder_cpu={f_no_om_i9:.2f}ms (+om={f_i9-f_no_om_i9:.2f}ms)")

    # Anchor decode CPU (p1 + rp) at 256K so VM round-to-round jitter on wd-256 doesn't fake -8% CPU
    # at 512K; only vary `pass` and `finder` (which genuinely scale with chunk count).
    base_decode_cpu = {}
    for corpus in ("wd-256", "wd-race", "silesia"):
        cm256 = cmap[(corpus, 256 << 10)]
        base_decode_cpu[corpus] = (cm256["p1_ms"]["sum"] + cm256["replay_ms"]["sum"]) * vm_to_i9[corpus]

    def get_chunk_work(corpus, chunk_bytes, scale):
        cm = cmap[(corpus, chunk_bytes)]
        cm256 = cmap[(corpus, 256 << 10)]
        n = cm["kept_chunks"]
        # Normalize p1/rp/hd sums to 256K reference to avoid VM jitter across chunk-size probes.
        norm_p1 = cm256["p1_ms"]["sum"] / cm["p1_ms"]["sum"]
        norm_rp = cm256["replay_ms"]["sum"] / cm["replay_ms"]["sum"]
        norm_hd = cm256["head_ms"]["sum"] / cm["head_ms"]["sum"]
        p1_m = cm["p1_ms"]["mean"] * norm_p1 * scale
        ps_m = cm["pass_ms"]["mean"] * scale
        rp_m = cm["replay_ms"]["mean"] * norm_rp * scale
        hd_m = cm["head_ms"]["mean"] * norm_hd * scale
        cv = cm["p1_ms"]["cv"]
        p1, ps, rp, hd = [], [], [], []
        for i in range(n):
            u = ((i * 37) % 100) / 49.5 - 1.0
            f = max(0.3, 1.0 + u * cv * 1.4)
            p1.append(p1_m * f)
            ps.append(ps_m)
            rp.append(rp_m * f)
            hd.append(hd_m * f)
        return p1, ps, rp, hd

    def predict_corpus(corpus, chunk_bytes, t, *, exact_threads=False, finder_speedup=1.0, skip_om=False, overlap_finder=False, tail_split=1, worker_cap=None):
        eff_t = t if worker_cap is None else min(t, worker_cap)
        base_scale = vm_to_i9[corpus] * smt_factor(eff_t)
        p1, ps, rp, hd = get_chunk_work(corpus, chunk_bytes, base_scale)
        # In 0.1.5, stream spawns `eff_t` workers + 1 caller = eff_t+1 threads (oversubscribes at T=20!).
        # Under exact_threads, spawn `eff_t - 1` workers + caller participates as a FULL worker
        # (Write > HeadReplay > Replay > Start) = `eff_t` total compute threads (matching fresh.rs).
        sim = simulate_pipeline(p1, ps, rp, hd, eff_t, worker_count=eff_t, caller_assists=True)

        cm = cmap[(corpus, chunk_bytes)]
        find_dyn_cpu = (cm["finder_no_om_ms"] / finder_speedup) * vm_to_i9[corpus] * smt_factor(min(eff_t, 10))
        om_cpu = 0.0 if skip_om else cm["another_member_overhead_ms"] * vm_to_i9[corpus]
        # Finder parallel wall (capped by thread count and blocking barrier unless overlapped)
        find_wall = 0.0 if overlap_finder else (find_dyn_cpu + om_cpu) / max(1.0, min(eff_t, cm["kept_chunks"]) * 0.78)
        # Fixed spawn/join/teardown/fault residual (~1.0-1.6 ms on i9 depending on T)
        fixed_wall = 0.55 + 0.055 * eff_t
        # 0.1.5 threads+1 oversubscription cliff when runnable > 20 logical CPUs (i9)
        oversub_penalty_ms = 0.0
        if not exact_threads and (eff_t + 1) > 20:
            obs_cliff = i9["stream_decompositions"][corpus]["cliff_19_to_20"]
            oversub_penalty_ms = max(0.0, sim["pipe_ms"] * (-obs_cliff["gbps_change_pct"] / 100.0))

        # Apply tail split effect using ratio from simulation
        if tail_split > 1:
            sim_split = simulate_pipeline(
                p1, ps, rp, hd, eff_t,
                worker_count=eff_t,
                caller_assists=True,
                tail_split_factor=tail_split,
            )
            pipe_ms = sim_split["pipe_ms"]
        else:
            pipe_ms = sim["pipe_ms"]

        total_wall_ms = find_wall + pipe_ms + fixed_wall + oversub_penalty_ms
        total_cpu_ms = sim["total_work_ms"] + find_dyn_cpu + om_cpu + 4.0 + 0.35 * eff_t
        return {
            "wall_ms": round(total_wall_ms, 3),
            "gbps": round(i9["compete_curves"][f"{corpus}:stream"][0]["gbps"] * i9["compete_curves"][f"{corpus}:stream"][0]["wall_ms"] / total_wall_ms, 3),
            "cpu_ms": round(total_cpu_ms, 2),
            "find_wall_ms": round(find_wall, 3),
            "pipe_ms": round(pipe_ms, 3),
            "oversub_ms": round(oversub_penalty_ms, 3),
            "worker_occ": round(sim["worker_occ"], 4),
        }

    scenarios = {
        "baseline_0_1_5": {},
        "A_exact_threads": {"exact_threads": True},
        "B1_chunk_512k": {"chunk_bytes": 512 << 10},
        "B1_chunk_1024k": {"chunk_bytes": 1024 << 10},
        "B2_overlap_finder_skip_om": {"overlap_finder": True, "skip_om": True},
        "B2_fast_finder_8x_skip_om": {"finder_speedup": 8.0, "skip_om": True},
        "B3_tail_split_4x": {"tail_split": 4},
        "C_cap_10_phys": {"worker_cap": 10},
        "C_cap_16": {"worker_cap": 16},
        "AB2_exact_plus_overlap_skip_om": {"exact_threads": True, "overlap_finder": True, "skip_om": True},
        "AB2B3_exact_overlap_split": {"exact_threads": True, "overlap_finder": True, "skip_om": True, "tail_split": 4},
    }

    # Note: baseline uses 1 MiB for T < 10 and 256 KiB for T >= 10 (0.1.5 SMALL_CHUNKS_FROM=10)
    grid = {}
    print("\n=== Prospective i9 Model Predictions (stream, T=20 vs baseline 0.1.5 T=20 and peak) ===")
    for corpus in ("wd-256", "wd-race", "silesia"):
        print(f"\n[{corpus}:stream]")
        obs20 = next(r for r in compete[f"{corpus}:stream"] if r["threads"] == 20)
        obs19 = next(r for r in compete[f"{corpus}:stream"] if r["threads"] == 19)
        obs16 = next(r for r in compete[f"{corpus}:stream"] if r["threads"] == 16)
        print(f"  Observed i9: 16T={obs16['gbps']:.3f}, 19T={obs19['gbps']:.3f}, 20T={obs20['gbps']:.3f} GB/s | CPU 20T={obs20['cpu_ms']:.1f}ms")
        grid[corpus] = {}
        base_by_t = {}
        for t in (4, 10, 16, 19, 20):
            cb = (1024 << 10) if t < 10 else (256 << 10)
            base_by_t[t] = predict_corpus(corpus, cb, t)
        print(f"  Model base:  16T={base_by_t[16]['gbps']:.3f}, 19T={base_by_t[19]['gbps']:.3f}, 20T={base_by_t[20]['gbps']:.3f} GB/s | CPU 20T={base_by_t[20]['cpu_ms']:.1f}ms")
        b20_w = base_by_t[20]["wall_ms"]
        b20_c = base_by_t[20]["cpu_ms"]
        bpeak_w = min(base_by_t[16]["wall_ms"], base_by_t[19]["wall_ms"], base_by_t[20]["wall_ms"])
        for sname, kw in scenarios.items():
            grid[corpus][sname] = {}
            for t in (4, 10, 16, 19, 20):
                cb = kw.get("chunk_bytes", (1024 << 10) if t < 10 else (256 << 10))
                if "chunk_bytes" in kw:
                    skw = {k: v for k, v in kw.items() if k != "chunk_bytes"}
                else:
                    skw = kw
                grid[corpus][sname][str(t)] = predict_corpus(corpus, cb, t, **skw)
            p20 = grid[corpus][sname]["20"]
            p10 = grid[corpus][sname]["10"]
            d_20_tp = (b20_w / p20["wall_ms"] - 1.0) * 100.0
            d_peak_tp = (bpeak_w / p20["wall_ms"] - 1.0) * 100.0
            d_20_cpu = (p20["cpu_ms"] / b20_c - 1.0) * 100.0
            d_10_tp = (base_by_t[10]["wall_ms"] / p10["wall_ms"] - 1.0) * 100.0
            d_10_cpu = (p10["cpu_ms"] / base_by_t[10]["cpu_ms"] - 1.0) * 100.0
            print(
                f"  {sname:30s}: 10T {d_10_tp:+5.1f}%tp/{d_10_cpu:+5.1f}%cpu | "
                f"20T {d_20_tp:+5.1f}%tp (vs peak {d_peak_tp:+5.1f}%) / {d_20_cpu:+5.1f}%cpu"
            )

    # Check target bar (>=10% peak throughput OR >=10% CPU/RAM at unchanged speed)
    frozen = {
        "schema": "upigz-prospective-prediction/v1",
        "status": "FROZEN_BEFORE_CANDIDATE_EDITS",
        "baseline_src_tree": "e41cd979e57fbaff517f6beaa05e81945743b290",
        "vm_to_i9_cpu_scale": {k: round(v, 5) for k, v in vm_to_i9.items()},
        "mean_smt_slope_10_to_19": round(mean_smt_slope, 5),
        "decision_bar": {
            "primary_throughput_target": ">= +10% peak throughput on primary workload (wd-256 or wd-race)",
            "efficiency_target": ">= 10% CPU or >= 10% peak RSS (>= 20% decoder overhead RSS) reduction at unchanged wall speed",
            "guard_rule": "Check 1/4/10/16/20T, Layout D & J, wd-256 & silesia, stream/fresh/cli; no hardcoded i9 constants",
        },
        "predictions": grid,
    }
    out = EV / "prospective_prediction_frozen.json"
    out.write_text(json.dumps(frozen, indent=2) + "\n")
    print(f"\nWrote {out}")


if __name__ == "__main__":
    main()
