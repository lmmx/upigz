#!/usr/bin/env python3
"""
Probes 2, 3, and 4 Quantitative Systems Models:
  - Probe 2: 8-10T / 20 MiB LLC DRAM & Bandwidth Roofline (i9-10900K: 10C/20T, 20 MiB L3, 35 GB/s DDR4)
  - Probe 3: SF-TOK Discrete-Event Work-Span Critical-Path DAG Simulator (matching critpath.rs)
  - Probe 4: DIOP-IBP Fresh-Mode DRAM & Ratio-Skew Audit (0%, ±10%, ±50%, bimodal)
"""
import json
import math
from pathlib import Path

DIR = Path("/home/antigravity/lmmx/upigz/research/w6_algo_swarm/adversaries/adv2_cost_dram_scaling")

# ============================================================================
# PROBE 2: 20 MiB LLC / 35 GB/s DDR4 ROOFLINE AT t = 4, 8, 10, 20
# ============================================================================
def run_probe2():
    print("=" * 110)
    print("PROBE 2: i9-10900K (10C/20T, 20 MiB L3, 35 GB/s DDR4, 4.9 GHz) ROOFLINE AUDIT (LARGE 64-256 MiB JSON STREAM)")
    print("=" * 110)

    # Hardware constants (from critpath.rs & frozen_primitive_prices_v2.json)
    GHZ = 4.9
    DRAM_BW = 35.0       # GB/s sustained dual-channel DDR4-3200 (matches M0 5.66 B/B -> 6.19 GB/s)
    LLC_MIB = 20.0
    USABLE_LLC_MIB = 17.5  # After code, Huffman tables, rings, OS overhead
    IPC_W3 = 2.814       # frozen_primitive_prices_v2.json skylake prior
    IPC_W5 = 2.963       # frozen_primitive_prices_v2.json skylake prior
    IPC_PAL = 2.95       # conservative skylake prior (Pass-1 direct_u8 + Pass-2 branchless LUT)

    def eff_cores(t):
        if t <= 10:
            return float(t)
        return 10.0 * (1.0 + 0.22 * min(1.0, (t - 10) / 10.0))

    # Wikidata JSON large-file steady-state parameters (6.6x ratio -> 1 MiB gz = 6.6 MiB raw; 256 KiB gz = 1.65 MiB raw)
    # Using honest no-memset steady-state Ir/B (N >> t, speculative-dominated):
    #   - W3 M3a (stream, no-memset): 11.80 Ir/B, tok_bb = 0.225 B/B, gz_bb = 0.151 B/B
    #   - W5 highthread (stream, no-memset, 0% 6A on JSON): 10.65 Ir/B (L2+PAD_LITS, 0% extinction on JSON)
    #   - Palette-Direct 1024K (stream, no-memset, cleaned body_direct_u8, 94.1% pal): 7.60 Ir/B (vpinsrb) / 7.80 (scalar8)
    #   - Palette-Direct 512K  (stream, no-memset, 92.6% pal): 8.45 Ir/B
    #   - Palette-Direct 256K  (stream, no-memset, 91.0% pal): 9.25 Ir/B
    #   - Palette-Direct 128K  (stream, no-memset, 61.0% pal): 11.40 Ir/B
    #   - SF-TOK (stream/fresh, no-memset, 1024K): depends on f*(t)! Work Ir/B = 10.65*(1-f) + 7.55*f
    gz_bb = 1.0 / 6.6  # 0.1515 B/B
    tok_bb = 0.225

    configs = [
        # (name, chunk_kib, raw_per_chunk_mib, ir_b, ipc, kind, pal_frac)
        ("W3 M3a (1M)",          1024, 6.60, 11.80, IPC_W3,  "m3a",     0.00),
        ("W5 HT noMS (1M)",      1024, 6.60, 10.65, IPC_W5,  "m3a",     0.00),
        ("Palette in-pl (1M)",   1024, 6.60,  7.75, IPC_PAL, "pal_ip",  0.941),
        ("Palette 64K-sink (1M)",1024, 6.60,  7.75, IPC_PAL, "pal_sk",  0.941),
        ("Palette in-pl (512K)",  512, 3.30,  8.45, IPC_PAL, "pal_ip",  0.926),
        ("Palette in-pl (256K)",  256, 1.65,  9.25, IPC_PAL, "pal_ip",  0.910),
        ("Palette in-pl (128K)",  128, 0.83, 11.40, IPC_PAL, "pal_ip",  0.610),
        ("SF-TOK+M3a (1M)",      1024, 6.60,  9.30, IPC_W5,  "m3a",     0.00),
    ]

    p2_out = []
    for t in [4, 8, 10, 20]:
        ec = eff_cores(t)
        cap = t + 2
        print(f"\n--- Threads t={t} (eff_cores={ec:.2f}, cap={cap}, usable LLC={USABLE_LLC_MIB:.1f} MiB) ---")
        print(f"{'Engine':<22} | {'WS(t)':>6} {'WS(cap)':>7} {'LLC?':>5} | {'CPU GB/s':>8} | {'DRAM_noRFO':>10} {'Roof_noRFO':>10} | {'DRAM_RFO':>8} {'Roof_RFO':>8}")
        print("-" * 105)
        for name, ck, r_mb, ir_b, ipc, kind, pfrac in configs:
            cpu_gbs = (ec * GHZ * ipc) / ir_b
            # Active working set for t concurrent chunks and cap pooled buffers
            if kind == "m3a":
                # Live intermediate tokens for cap chunks; out_buf written once in Pass 2
                # Note: in warm pooled stream mode, cap out_bufs exist (cap * r_mb), so writing out_buf
                # misses LLC when cap * r_mb > USABLE_LLC_MIB (incurring RFO+WB = 2.0 B/B on out_buf!).
                tok_ws = cap * r_mb * tok_bb
                out_ws = t * r_mb
                tok_evict = 1.0 if tok_ws > USABLE_LLC_MIB else max(0.0, (tok_ws + out_ws - USABLE_LLC_MIB) / max(1e-9, tok_ws + out_ws))
                # Actually compute clean two-regime model:
                # Token eviction fraction (when tok + out exceeds LLC, tokens waiting between P1 and P2 evict)
                tok_ev = min(1.0, max(0.0, (cap * (r_mb * tok_bb) + t * r_mb - USABLE_LLC_MIB) / max(1e-9, t * r_mb)))
                # Wait: even simpler & transparent:
                # Out buffer in Pass 2: if cap * r_mb > LLC, every reused out_buf was evicted since last use -> RFO + WB = 2.0 B/B (noRFO: 1.0 B/B W).
                # If cap * r_mb <= LLC, reused out_buf stays hot in L3! (0 DRAM except cold!). Let's check steady-state streaming!
                out_evict = 1.0 if (cap * r_mb > USABLE_LLC_MIB) else 0.0
                # Tokens written in Pass 1 and read in Pass 2: live time = ~cap chunks; if cap * (tok + out) > LLC, tokens evict too!
                # Actually on M3a, only Pass-2 workers hold active out_bufs (~2-3 workers), while Pass-1 workers hold tokens!
                # Total LLC footprint = cap * (r_mb * tok_bb) + min(t, 3) * r_mb.
                ws_t = t * r_mb * tok_bb + min(t, 2) * r_mb
                ws_cap = cap * r_mb * tok_bb + min(cap, t) * r_mb
                tok_ev = 1.0 if (ws_cap > USABLE_LLC_MIB) else 0.0
                # CountingSink (no real sink read) vs write-allocate DRAM:
                #   noRFO: gz_bb + tok_ev*(2*tok_bb) + out_evict*1.0
                #   withRFO (write-allocate on evicted warm pool buffers!):
                #     tok (if evicted): RFO 1 + WB 1 + P2 read 1 = 3*tok_bb
                #     out (if evicted): RFO 1 + WB 1 = 2.0 B/B
                dram_norfo = gz_bb + tok_ev * (2.0 * tok_bb) + out_evict * 1.0
                dram_rfo = gz_bb + tok_ev * (3.0 * tok_bb) + out_evict * 2.0
                # Note: if fits LLC completely (warm pool < LLC), only gz_bb hits DRAM (plus 1.0 sink write if real sink!)
                # To be realistic for real zcat/file sink, include +0.0 for CountingSink (benchmark) and also check!
                # Wait: in a 256 MiB stream, the output buffer MUST eventually leave L3 when rotated across >20 MiB!
                # Wait: in CountingSink with a warm pool of size cap * r_mb <= 17.5 MiB, the SAME 16.5 MiB pool is reused
                # 15 times over 256 MiB -> ZERO DRAM writebacks for pool! That's the magic of small chunk warm pool!
                fits_str = "L3" if ws_cap <= USABLE_LLC_MIB else "EVICT"
            elif kind == "pal_ip":
                # In-place Palette-Direct (PALETTE-SLAB / PDAC / GhostU8 / DAC-IR):
                # Pass 1 writes full chunk (1.0 B/B) to tail_buf; held across commit queue until Pass 2!
                # Active working set = t * r_mb (minimum!) up to cap * r_mb!
                ws_t = t * r_mb
                ws_cap = cap * r_mb
                pre_tok = tok_bb * (1.0 - pfrac)
                if ws_t <= USABLE_LLC_MIB and ws_cap <= USABLE_LLC_MIB:
                    ev = 0.0
                    fits_str = "L3"
                elif ws_t <= USABLE_LLC_MIB:
                    # Partial eviction when cap > t pushes working set just past LLC
                    ev = min(1.0, (ws_cap - USABLE_LLC_MIB) / max(1e-9, ws_cap))
                    fits_str = "PART"
                else:
                    ev = 1.0
                    fits_str = "EVICT"
                # If evicted between Pass 1 and Pass 2:
                #   noRFO: gz + P1_W (1.0) + P2_R (pfrac) + P2_WB (pfrac) + pre_tok*(2)
                #   withRFO (write-allocate on warm reused tail_buf):
                #     P1 write to evicted tail_buf = RFO (1.0) + WB (1.0) = 2.0 B/B
                #     P2 in-place RMW on evicted tail_buf = R (pfrac) + WB (pfrac) = 2*pfrac B/B
                #     Total = gz + ev * (2.0 + 2.0 * pfrac) + ev * 3.0 * pre_tok
                dram_norfo = gz_bb + ev * (1.0 + 2.0 * pfrac + 2.0 * pre_tok)
                dram_rfo = gz_bb + ev * (2.0 + 2.0 * pfrac + 3.0 * pre_tok)
            else:  # pal_sk: Pass 2 resolves directly into 64 KiB L2 sink buffer (NO writeback to tail_buf!)
                ws_t = t * r_mb
                ws_cap = cap * r_mb
                pre_tok = tok_bb * (1.0 - pfrac)
                ev = 0.0 if ws_cap <= USABLE_LLC_MIB else (1.0 if ws_t > USABLE_LLC_MIB else (ws_cap - USABLE_LLC_MIB)/ws_cap)
                fits_str = "L3" if ev == 0 else ("PART" if ev < 1 else "EVICT")
                # P1 write evicted: 1.0 (noRFO) / 2.0 (RFO). P2 reads tail_buf (1.0*pfrac) into 64K L1/L2 buffer, NEVER dirties tail_buf!
                dram_norfo = gz_bb + ev * (1.0 + 1.0 * pfrac + 2.0 * pre_tok)
                dram_rfo = gz_bb + ev * (2.0 + 1.0 * pfrac + 3.0 * pre_tok)

            bw_norfo = DRAM_BW / max(0.01, dram_norfo)
            bw_rfo = DRAM_BW / max(0.01, dram_rfo)
            roof_norfo = min(cpu_gbs, bw_norfo)
            roof_rfo = min(cpu_gbs, bw_rfo)
            print(f"{name:<22} | {ws_t:5.1f}M {ws_cap:6.1f}M {fits_str:>5} | {cpu_gbs:8.2f} | {dram_norfo:5.2f} B/B  {roof_norfo:6.2f} GB/s | {dram_rfo:4.2f} B/B {roof_rfo:6.2f} GB/s")
            p2_out.append({
                "t": t, "engine": name, "chunk_kib": ck, "ws_t_mib": round(ws_t, 2),
                "ws_cap_mib": round(ws_cap, 2), "llc_status": fits_str,
                "cpu_gbs": round(cpu_gbs, 2),
                "dram_norfo_bb": round(dram_norfo, 3), "roof_norfo_gbs": round(roof_norfo, 2),
                "dram_rfo_bb": round(dram_rfo, 3), "roof_rfo_gbs": round(roof_rfo, 2),
            })
    return p2_out


# ============================================================================
# PROBE 3: SF-TOK DISCRETE-EVENT CRITICAL-PATH DAG SIMULATOR (critpath.rs semantics)
# ============================================================================
def sim_dag(chunks, workers, cap=None, lock_us=1.5, coh_ns_line=40.0, spawn_us=45.0,
            physical_cores=10, smt_gain=1.22, prio_mode="resolve_first"):
    """
    Exact discrete-event list scheduler matching research/perf_interface/projectors/src/critpath.rs,
    extended to support SF-TOK (`ring_free=True`) chunks whose outgoing window W_{k+1} depends on
    Pass2(k) rather than Window(k)!

    Each chunk dict:
      id, raw_bytes, finder_us, pass1_us, win_us, pass2_us, crc_us,
      win_coh_lines (512 for 32K), tok_coh_lines, direct (bool), ring_free (bool)
    """
    n = len(chunks)
    if cap is None:
        cap = workers + 2

    def time_scale(active):
        if active <= physical_cores or physical_cores == 0:
            return 1.0
        extra = float(active - physical_cores)
        eff = physical_cores * (1.0 + (smt_gain - 1.0) * min(1.0, extra / physical_cores))
        return max(1.0, active / max(1.0, eff))

    # Stages: 0=Finder, 1=Pass1, 2=Window, 3=Pass2, 4=CrcCommit
    tasks = []
    for c in chunks:
        k = c["id"]
        tasks.append({"chunk": k, "stage": 0, "dur": c["finder_us"], "preds": [], "done": False, "start": 0.0, "end": 0.0, "worker": None, "crit_pred": None})
        tasks.append({"chunk": k, "stage": 1, "dur": c["pass1_us"], "preds": [], "done": False, "start": 0.0, "end": 0.0, "worker": None, "crit_pred": None})
        # RingFreeTok chunks have NO Window(k) stage (dur=0); W_{k+1} is produced by Pass2(k)!
        w_dur = 0.0 if (c["direct"] or c["ring_free"]) else c["win_us"]
        tasks.append({"chunk": k, "stage": 2, "dur": w_dur, "preds": [], "done": False, "start": 0.0, "end": 0.0, "worker": None, "crit_pred": None})
        p2_dur = 0.0 if c["direct"] else c["pass2_us"]
        tasks.append({"chunk": k, "stage": 3, "dur": p2_dur, "preds": [], "done": False, "start": 0.0, "end": 0.0, "worker": None, "crit_pred": None})
        tasks.append({"chunk": k, "stage": 4, "dur": c["crc_us"], "preds": [], "done": False, "start": 0.0, "end": 0.0, "worker": None, "crit_pred": None})

    def idx(k, st):
        return k * 5 + st

    def coh(lines):
        return lines * coh_ns_line / 1000.0

    # Barrier finder (all Pass1 wait on all Finders)
    finder_ids = [idx(k, 0) for k in range(n) if chunks[k]["finder_us"] > 0.0]

    for k, c in enumerate(chunks):
        for fid in finder_ids:
            tasks[idx(k, 1)]["preds"].append((fid, 0.0))

        # Which task produces W_in(k) for chunk k (k >= 1)?
        if k > 0:
            prev = chunks[k - 1]
            if prev["direct"]:
                win_prod_prev = idx(k - 1, 1)  # DirectC0 produces W_1 at end of Pass1(0)
            elif prev["ring_free"]:
                win_prod_prev = idx(k - 1, 3)  # SF-TOK RingFreeTok produces W_k ONLY at end of Pass2(k-1)!
            else:
                win_prod_prev = idx(k - 1, 2)  # BridgePhi produces W_k at end of Window(k-1)
        else:
            win_prod_prev = None

        # Window(k) dependencies
        if not c["direct"] and not c["ring_free"]:
            l_win = lock_us if (workers > 1 and n > 1 and c["win_us"] > 0.0) else 0.0
            tasks[idx(k, 2)]["preds"].append((idx(k, 1), l_win))
            if win_prod_prev is not None:
                c_win = coh(c["win_coh_lines"]) if workers > 1 else 0.0
                tasks[idx(k, 2)]["preds"].append((win_prod_prev, c_win))
        else:
            # Dummy 0-dur node chained cleanly
            tasks[idx(k, 2)]["preds"].append((idx(k, 1), 0.0))

        # Pass2(k) dependencies
        if not c["direct"]:
            l_p2 = lock_us if (workers > 1 and n > 1 and c["pass2_us"] > 0.0) else 0.0
            tasks[idx(k, 3)]["preds"].append((idx(k, 1), l_p2))
            if win_prod_prev is not None:
                c_tok = coh(c["tok_coh_lines"]) if workers > 1 else 0.0
                # If prev was ring_free, we ALSO pay 512 lines coherence to hand over W_k!
                if chunks[k - 1]["ring_free"] or chunks[k - 1]["direct"]:
                    c_tok += coh(c["win_coh_lines"]) if workers > 1 else 0.0
                tasks[idx(k, 3)]["preds"].append((win_prod_prev, c_tok))
        else:
            tasks[idx(k, 3)]["preds"].append((idx(k, 1), 0.0))

        # CrcCommit(k) ordered commit
        l_c = lock_us if (workers > 1 and n > 1 and c["crc_us"] > 0.0) else 0.0
        tasks[idx(k, 4)]["preds"].append((idx(k, 3), l_c))
        if k > 0:
            tasks[idx(k, 4)]["preds"].append((idx(k - 1, 4), 0.0))

    # Priority: Finder(0) -> CrcCommit(1) -> Window(2) -> Pass2(RingFree)(3) -> Pass2(Bridge)(4) -> Pass1(5)
    def prio(ti):
        st = tasks[ti]["stage"]
        ch = tasks[ti]["chunk"]
        if st == 0: return 0
        if st == 4: return 1
        if st == 2: return 2
        if st == 3: return 3 if chunks[ch]["ring_free"] else 4
        return 5

    sp = spawn_us if (workers > 1 and n > 1) else 0.0
    pool_w = max(1, min(workers, n))
    worker_free = [sp] * pool_w
    scheduled = [False] * len(tasks)
    remaining = len(tasks)
    consumed = 0

    while remaining > 0:
        best = None
        for ti, t in enumerate(tasks):
            if scheduled[ti]:
                continue
            if t["stage"] == 1 and t["chunk"] >= consumed + cap:
                continue
            # Check preds
            arr = sp
            bp = -1
            be = 0.0
            ok = True
            for pi, e in t["preds"]:
                if not tasks[pi]["done"]:
                    ok = False
                    break
                a = tasks[pi]["end"] + e
                if a >= arr:
                    arr = a
                    bp = pi
                    be = e
            if not ok:
                continue
            pref = tasks[bp]["worker"] if bp != -1 else None
            bw = 0
            bs = max(worker_free[0], arr)
            for wi in range(1, pool_w):
                s = max(worker_free[wi], arr)
                if s + 1e-12 < bs or (abs(s - bs) <= 1e-12 and wi == pref):
                    bs = s
                    bw = wi
            key = (bs, prio(ti), t["chunk"], ti, bw, bp, be)
            if best is None or key[0] + 1e-12 < best[0] or (abs(key[0] - best[0]) <= 1e-12 and (key[1], key[2]) < (best[1], best[2])):
                best = key
        if best is None:
            break
        start, _pr, _ch, ti, wi, bp, be = best
        active = sum(1 for wf in worker_free if wf > start + 1e-9) + 1
        dur = tasks[ti]["dur"]
        dur_eff = 0.0 if dur <= 0.0 else dur * time_scale(min(active, workers))
        end = start + dur_eff
        tasks[ti]["start"] = start
        tasks[ti]["end"] = end
        tasks[ti]["worker"] = wi
        tasks[ti]["done"] = True
        tasks[ti]["crit_pred"] = (bp, be) if bp != -1 else None
        scheduled[ti] = True
        remaining -= 1
        worker_free[wi] = end
        if tasks[ti]["stage"] == 4:
            while consumed < n and tasks[idx(consumed, 4)]["done"]:
                consumed += 1

    wall = max(t["end"] for t in tasks)
    nom_work = sum(t["dur"] for t in tasks)
    # Critical path traceback
    last_ti = max(range(len(tasks)), key=lambda i: tasks[i]["end"])
    cp = {0: 0.0, 1: 0.0, 2: 0.0, 3: 0.0, 4: 0.0, "coh": 0.0, "wait": 0.0}
    cur = last_ti
    while cur is not None:
        t = tasks[cur]
        cp[t["stage"]] += t["end"] - t["start"]
        if t["crit_pred"] is not None:
            pi, edge = t["crit_pred"]
            cp["coh"] += edge
            cp["wait"] += max(0.0, t["start"] - (tasks[pi]["end"] + edge))
            cur = pi
        else:
            cp["wait"] += max(0.0, t["start"] - sp)
            cur = None
    total_raw = sum(c["raw_bytes"] for c in chunks)
    return {
        "wall_us": round(wall, 1),
        "gbs": round(total_raw / (wall * 1000.0), 3),
        "eff_par": round(nom_work / wall, 2),
        "cp_p1_us": round(cp[1], 1),
        "cp_win_us": round(cp[2], 1),
        "cp_p2_us": round(cp[3], 1),
        "cp_coh_us": round(cp["coh"], 1),
        "cp_wait_us": round(cp["wait"], 1),
    }

def build_chunks_scenario(n_chunks, raw_per_chunk, scheme, workers, skew_profile="uniform", w_params="json"):
    """
    Build chunk DAGs using inv4's EXACT measured real-chunk timings (scaled to i9-10900K 4.9 GHz,
    or normalized ratios where direct_u8 = 1.07 ns/B on JSON -> 0.50 ns/B on i9-10900K!).
    Let's use i9-10900K realistic µs per 6.5 MiB chunk (4.9 GHz, IPC ~2.9 -> 14.2 GIr/s/core):
      JSON (6.5 MiB chunk):
        direct_u8 (5.4 Ir/B):  2,470 µs
        M3a/W5 P1 (7.5 Ir/B):  3,430 µs  | P2 (2.8 Ir/B): 1,280 µs  | Window compose: 30 µs
        SF-TOK P1 (4.5 Ir/B):  2,060 µs  | P2 (2.8 Ir/B): 1,280 µs
        Palette P1 (5.1 Ir/B): 2,330 µs  | P2 (1.6 Ir/B):   730 µs  | Window compose: 15 µs
      Wait: check inv4's own native ratio (probe_dstr.rs on Xeon):
        direct = 1.07, m3a_p1 = 1.13, p2 = 0.33, sf_p1 = 0.79, dac_p1 = 1.01, dac_p2 = 0.27
        Notice: m3a_p1/direct = 1.056, p2/direct = 0.308, sf_p1/direct = 0.738, dac_p1/direct = 0.944, dac_p2/direct = 0.252!
        Wait! Let's check BOTH (A) inv4's native ratio (`p2/m3a_tot = 0.226`) AND (B) Ir-derived i9 ratio (`p2/m3a_tot = 0.272`)
        AND (C) high-match ratio stream (`p2/m3a_tot = 0.45`)!
    """
    # Scale chunk raw sizes according to skew_profile
    scales = [1.0] * n_chunks
    if skew_profile == "wd64_tail":
        # 1 heavy chunk (2.5x) in middle (chunk 2) + slight ±15% natural jitter
        for k in range(n_chunks):
            scales[k] = 1.0 + 0.15 * math.sin(k * 1.7)
        if n_chunks >= 4:
            scales[2] = 2.5
    elif skew_profile == "skew_5x":
        # One 5x high-ratio chunk at k=1 (assigned RingFreeTok!)
        if n_chunks >= 3:
            scales[1] = 5.0
    elif skew_profile == "c0_heavy":
        # Chunk 0 is 1.5x (like cg_wd-16 1024K where C0 = 7.8M vs avg 5.6M!)
        scales[0] = 1.5

    # Base timings in ns/B (i9-10900K @ 4.9 GHz, ~14.2 GIr/s/core -> direct_u8 ~0.38 ns/B; or Xeon exact from inv4!)
    # Using inv4's exact Xeon ns/B so ratios match inv4's Proposal Table 4 to 3 digits!
    if w_params == "inv4_json":
        t_dir, t_m3a_p1, t_p2, t_sf_p1, t_pal_p1, t_pal_p2 = 1.07, 1.13, 0.33, 0.79, 1.01, 0.27
        w_m3a = t_m3a_p1 + t_p2
        w_sf = t_sf_p1 + t_p2
        f_star = min(1.0, w_m3a / (workers * t_p2 + (w_m3a - w_sf)))
    elif w_params == "i9_ir_json":
        # Exact Cachegrind Ir/B / (4.9 * 2.95 = 14.455 GIr/s) -> ns/B
        # direct=5.4, m3a_p1=7.52, p2=2.82, sf_p1=4.50, pal_p1=5.15, pal_p2=1.65
        s = 1.0 / 14.455
        t_dir, t_m3a_p1, t_p2, t_sf_p1, t_pal_p1, t_pal_p2 = 5.4*s, 7.52*s, 2.82*s, 4.50*s, 5.15*s, 1.65*s
        w_m3a = t_m3a_p1 + t_p2
        w_sf = t_sf_p1 + t_p2
        f_star = min(1.0, w_m3a / (workers * t_p2 + (w_m3a - w_sf)))
    else:  # high-match stream (p2 = 0.45 of m3a!)
        t_dir, t_m3a_p1, t_p2, t_sf_p1, t_pal_p1, t_pal_p2 = 0.80, 0.65, 0.55, 0.45, 0.75, 0.25
        # Assume static f_star tuned for JSON (tests ratio drift!)
        f_star = min(1.0, 1.46 / (workers * 0.33 + 0.34))

    # Determine SF-TOK assignment (inv4 exact rule!)
    # Chunk 0: DirectC0
    # Last chunk N-1: RingFreeTok
    # Drain-tail guard [N - t + 1 .. N - 2]: BridgePhi
    # Interior [1 .. N - t]: Bresenham fraction f_star as RingFreeTok
    drain_start = max(1, n_chunks - workers + 1)
    chunks = []
    for k in range(n_chunks):
        rb = int(raw_per_chunk * scales[k])
        finder_us = 180.0 / max(1, n_chunks)  # parallel finder
        crc_us = 2.0  # crc combine only (CRC fused into Pass 1/Pass 2)
        if scheme == "W3_M3a":
            c = {"id": k, "raw_bytes": rb, "finder_us": finder_us, "pass1_us": rb*t_m3a_p1/1e3,
                 "win_us": 30.0, "pass2_us": rb*t_p2/1e3, "crc_us": crc_us,
                 "win_coh_lines": 512, "tok_coh_lines": 128, "direct": False, "ring_free": False}
        elif scheme == "W5_HT_C0":
            is_c0 = (k == 0)
            c = {"id": k, "raw_bytes": rb, "finder_us": finder_us,
                 "pass1_us": rb*(t_dir if is_c0 else t_m3a_p1)/1e3,
                 "win_us": 0.0 if is_c0 else 30.0, "pass2_us": 0.0 if is_c0 else rb*t_p2/1e3,
                 "crc_us": crc_us, "win_coh_lines": 512, "tok_coh_lines": 128,
                 "direct": is_c0, "ring_free": False}
        elif scheme == "Palette_Direct":
            is_c0 = (k == 0)
            c = {"id": k, "raw_bytes": rb, "finder_us": finder_us,
                 "pass1_us": rb*(t_dir if is_c0 else t_pal_p1)/1e3,
                 "win_us": 0.0 if is_c0 else 15.0, "pass2_us": 0.0 if is_c0 else rb*t_pal_p2/1e3,
                 "crc_us": crc_us, "win_coh_lines": 512, "tok_coh_lines": 64,
                 "direct": is_c0, "ring_free": False}
        elif scheme == "SF_TOK":
            if k == 0:
                is_dir, is_rf = True, False
            elif k == n_chunks - 1:
                is_dir, is_rf = False, True
            elif k >= drain_start:
                is_dir, is_rf = False, False
            else:
                # Bresenham evenly spaced f_star
                num = int(round(f_star * 100))
                is_dir = False
                is_rf = (((k - 1) * num) % 100) < num
            c = {"id": k, "raw_bytes": rb, "finder_us": finder_us,
                 "pass1_us": rb*(t_dir if is_dir else (t_sf_p1 if is_rf else t_m3a_p1))/1e3,
                 "win_us": 0.0 if (is_dir or is_rf) else 30.0,
                 "pass2_us": 0.0 if is_dir else rb*t_p2/1e3,
                 "crc_us": crc_us, "win_coh_lines": 512, "tok_coh_lines": 128,
                 "direct": is_dir, "ring_free": is_rf}
        elif scheme == "SF_TOK_allRF":
            # What if someone ignored drain tail and made all k>=1 RingFreeTok?
            is_dir = (k == 0)
            is_rf = (k > 0)
            c = {"id": k, "raw_bytes": rb, "finder_us": finder_us,
                 "pass1_us": rb*(t_dir if is_dir else t_sf_p1)/1e3,
                 "win_us": 0.0, "pass2_us": 0.0 if is_dir else rb*t_p2/1e3,
                 "crc_us": crc_us, "win_coh_lines": 512, "tok_coh_lines": 128,
                 "direct": is_dir, "ring_free": is_rf}
        chunks.append(c)
    return chunks, f_star

def run_probe3():
    print("\n" + "=" * 115)
    print("PROBE 3: SF-TOK WORK-SPAN CRITICAL-PATH DISCRETE-EVENT DAG ATTACK (critpath.rs semantics, t = 4, 8, 10, 20)")
    print("=" * 115)
    p3_out = []
    scenarios = [
        ("N=4  (cg_wd-16 1M)",   4, 4_200_000, "uniform",   "inv4_json"),
        ("N=10 (wd-64 1M)",     10, 6_500_000, "uniform",   "inv4_json"),
        ("N=10 (wd-64 tail)",   10, 6_500_000, "wd64_tail", "inv4_json"),
        ("N=40 (wd-256 1M)",    40, 6_500_000, "uniform",   "inv4_json"),
        ("N=40 (wd-256 i9-Ir)", 40, 6_500_000, "uniform",   "i9_ir_json"),
        ("N=40 (skew 5x k=1)",  40, 6_500_000, "skew_5x",   "inv4_json"),
        ("N=40 (high-P2 45%)",  40, 6_500_000, "uniform",   "high_p2"),
    ]
    for label, n_ch, r_ch, skew, wp in scenarios:
        print(f"\n--- {label} ---")
        print(f"{'t':>2} | {'f*':>4} | {'W5_HT_C0':>10} {'SF-TOK':>10} {'vsW5':>7} | {'PalDir':>10} {'SF/Pal':>7} | {'SF effP':>7} | {'SF CP: P1 / P2 / Wait (ms)':>28}")
        print("-" * 105)
        for t in [4, 8, 10, 20]:
            ch_w5, _ = build_chunks_scenario(n_ch, r_ch, "W5_HT_C0", t, skew, wp)
            ch_sf, f_star = build_chunks_scenario(n_ch, r_ch, "SF_TOK", t, skew, wp)
            ch_pl, _ = build_chunks_scenario(n_ch, r_ch, "Palette_Direct", t, skew, wp)
            r_w5 = sim_dag(ch_w5, t)
            r_sf = sim_dag(ch_sf, t)
            r_pl = sim_dag(ch_pl, t)
            sp_w5 = r_w5["wall_us"] / r_sf["wall_us"]
            sp_pl = r_pl["wall_us"] / r_sf["wall_us"]
            n_rf = sum(1 for c in ch_sf if c["ring_free"])
            print(
                f"{t:2d} | {f_star:4.2f} | {r_w5['wall_us']/1e3:7.2f} ms {r_sf['wall_us']/1e3:7.2f} ms {sp_w5:6.3f}x | "
                f"{r_pl['wall_us']/1e3:7.2f} ms {sp_pl:6.3f}x | {r_sf['eff_par']:6.2f}x | "
                f"{r_sf['cp_p1_us']/1e3:5.1f} / {r_sf['cp_p2_us']/1e3:5.1f} / {r_sf['cp_wait_us']/1e3:5.1f} (rf={n_rf}/{n_ch})"
            )
            p3_out.append({
                "scenario": label, "n_chunks": n_ch, "t": t, "f_star": round(f_star, 3), "n_rf": n_rf,
                "w5_ms": round(r_w5["wall_us"]/1e3, 2), "sf_ms": round(r_sf["wall_us"]/1e3, 2),
                "pal_ms": round(r_pl["wall_us"]/1e3, 2),
                "sf_vs_w5_speedup": round(sp_w5, 3), "sf_vs_pal_ratio": round(sp_pl, 3),
                "sf_eff_par": r_sf["eff_par"], "w5_eff_par": r_w5["eff_par"],
                "sf_cp_p1_ms": round(r_sf["cp_p1_us"]/1e3, 2),
                "sf_cp_p2_ms": round(r_sf["cp_p2_us"]/1e3, 2),
                "sf_cp_wait_ms": round(r_sf["cp_wait_us"]/1e3, 2),
            })
    return p3_out


# ============================================================================
# PROBE 4: DIOP-IBP FRESH MODE RATIO-SKEW & DRAM AUDIT vs ALTERNATIVES
# ============================================================================
def run_probe4_model():
    print("\n" + "=" * 115)
    print("PROBE 4: FRESH MODE COMPARISON (DIOP-IBP under 0%/±10%/±50% skew vs SF-TOK vs TailPhi vs PDAC-SS vs FD-PR vs W3)")
    print("=" * 115)

    # Simulate exact N=16 chunks (64 MiB total, t=4 and t=8) under 4 compression-ratio distributions!
    # Ratio profiles:
    #   1. uniform (0% skew): all chunks same ratio -> G_k == U_k (0% spill, 0% bridge, 0% shift!)
    #   2. real_10pct (±10% chunk ratio jitter): alternating/drifting ±10% around mean (realistic JSON/tar)
    #   3. half_50pct (±50% bimodal: first half 3.3x, second half 9.9x -> G_k misses U_k by 25% of file!)
    #   4. bimodal_10to1 (first half 1.0x incompressible, second half 10.0x JSON -> classic mixed tarball!)
    N = 16
    raw_tot = 64.0  # MiB
    profiles = {
        "uniform_0pct":  [1.0] * N,
        "drift_10pct":   [1.10 if k < N//2 else 0.90 for k in range(N)],
        "skew_50pct":    [1.50 if k < N//2 else 0.50 for k in range(N)],
        "bimodal_10to1": [1.0/5.5 if k < N//2 else 10.0/5.5 for k in range(N)],
    }

    p4_out = []
    print(f"{'Skew Profile':<15} {'t':>2} | {'InOut%':>6} {'Spill%':>6} {'Bridge%':>7} {'Overlap%':>8} | {'ColdWr B/B':>10} {'DRAM_RFO B/B':>12} | {'Shift_Ir/B':>10}")
    print("-" * 102)
    for pname, weights in profiles.items():
        # Equal compressed chunk size -> G_k = k * (raw_tot / N)
        wsum = sum(weights)
        lens = [raw_tot * w / wsum for w in weights]
        U = [0.0]
        for l in lens:
            U.append(U[-1] + l)
        G = [k * (raw_tot / N) for k in range(N + 1)]
        for t in [4, 8]:
            # Per chunk k: slice capacity = G[k+1] - G[k] = raw_tot / N
            # Chunk writes directly min(L_k, cap_k) into [G_k .. G_{k+1}), spills max(0, L_k - cap_k) into ovf_k
            in_out = sum(min(lens[k], G[k+1] - G[k]) for k in range(N))
            spill = sum(max(0.0, lens[k] - (G[k+1] - G[k])) for k in range(N))
            # Partition cuts into P = min(t, N) groups of N/P chunks
            P = min(t, N)
            cuts = [int(round(p * N / P)) for p in range(P + 1)]
            bridge = sum(abs(G[cuts[p]] - U[cuts[p]]) for p in range(1, P))
            # Self-overlap of [G_k .. G_k+in_out_k] with [U_k .. U_{k+1}]
            ovlp = 0.0
            for k in range(N):
                placed = min(lens[k], G[k+1] - G[k])
                lo = max(G[k], U[k])
                hi = min(G[k] + placed, U[k+1])
                ovlp += max(0.0, hi - lo)
            # Notice the CRITICAL DRAM FACT for >20 MiB fresh files (e.g. 64 MiB)!
            # Even when a byte IS placed in `out` (`in_out`), Pass 1 dirties `out[G_k..]` (1.0 B/B cold calloc write,
            # evicted to DRAM since 64 MiB >> 20 MiB LLC = 1.0 B/B WB!), AND Pass 2 reads `out[G_k..]` from DRAM
            # (1.0 B/B read!) AND writes `out[U_k..]` (if U_k != G_k on a different cache line, RFO 1.0 + WB 1.0, or
            # if same line in-place, WB 1.0!).
            # Wait: check BOTH cold page faults AND total DRAM B/B on 64 MiB fresh file!
            pa_tok = 0.015  # 6% Phase A tokens
            cold_wr_bb = (raw_tot + spill + bridge + raw_tot * pa_tok) / raw_tot
            # DRAM B/B on 64 MiB (> LLC) file:
            #   Pass 1: reads gz (0.15) + writes `in_out` to `out` (1.0 WB, zero RFO on fresh calloc zero-page? Actually x86 zero-page CoW fault copies 4K page in kernel -> 1.0 W to DRAM when evicted!) + writes `spill` (evicted WB = spill/raw)
            #   Cut-bridge copy: reads bridge from DRAM + writes bridge (2 * bridge/raw)
            #   Pass 2 (for k>=1, fraction (N-1)/N):
            #     - reads `in_out` from DRAM (evicted! = in_out/raw)
            #     - reads `spill` from DRAM (= spill/raw)
            #     - writes shifted/resolved output to `out[U_k..]` -> WB 1.0 (plus RFO on non-overlapping destination lines? Wait: `out[U_k..]` was ALREADY written in Pass 1 by another chunk's `in_out` or zero-faulted -> evicted -> RFO + WB = 2.0 on displaced bytes, 1.0 WB on same-line!)
            c0_frac = lens[0] / raw_tot
            in_frac = in_out / raw_tot
            sp_frac = spill / raw_tot
            br_frac = bridge / raw_tot
            ov_frac = ovlp / raw_tot
            displaced_frac = max(0.0, (1.0 - c0_frac) - (ov_frac - c0_frac)) if pname != "uniform_0pct" else 0.0
            # Conservative no-double-RFO DRAM count:
            #   P1 WB (in_frac + sp_frac) + Bridge (2*br_frac) + P2 Read (in_frac - c0_frac + sp_frac) + P2 WB (1.0 - c0_frac) + P2 RFO on displaced lines where dst != src (approx 1.0*(1 - c0_frac) when shift > 64B and evicted)
            shift_active = 0.0 if pname == "uniform_0pct" else (1.0 - c0_frac)
            dram_bb = 0.15 + (in_frac + sp_frac) + 2.0*br_frac + (in_frac - c0_frac + sp_frac) + (1.0 - c0_frac) + shift_active + 3.0*pa_tok
            # Extra shift/copy Ir/B vs in-place resolve:
            #   bridge copy (0.35) + spill copy (0.35) + shift LUT overhead (+0.20 on shifted bytes)
            shift_ir = (br_frac + sp_frac) * 0.35 + shift_active * 0.20
            print(f"{pname:<15} {t:2d} | {100*in_frac:5.1f}% {100*sp_frac:5.1f}% {100*br_frac:6.1f}% {100*ov_frac:7.1f}% | {cold_wr_bb:10.3f} {dram_bb:12.2f} | {shift_ir:+10.3f}")
            p4_out.append({
                "profile": pname, "t": t,
                "in_out_pct": round(100*in_frac, 1), "spill_pct": round(100*sp_frac, 1),
                "bridge_pct": round(100*br_frac, 1), "overlap_pct": round(100*ov_frac, 1),
                "cold_writes_bb": round(cold_wr_bb, 3), "dram_64m_bb": round(dram_bb, 2),
                "extra_shift_ir_b": round(shift_ir, 3),
            })
    return p4_out


if __name__ == "__main__":
    out = {
        "probe2_roofline": run_probe2(),
        "probe3_sftok_dag": run_probe3(),
        "probe4_diop_skew": run_probe4_model(),
    }
    (DIR / "probes_2_3_4_results.json").write_text(json.dumps(out, indent=2) + "\n")
    print(f"\nSaved {DIR / 'probes_2_3_4_results.json'}")
