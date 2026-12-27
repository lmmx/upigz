#![forbid(unsafe_code)]

use crate::deflate::*;
use crate::palette::*;

#[derive(Clone, Debug)]
pub struct ChunkCostModel {
    pub raw_bytes: usize,
    pub comp_bytes: usize,
    // Work in "normalized Ir" AND estimated wall microseconds at 3.0 GIr/s (i9 Skylake ~3.0 IPC @ 4.5 GHz = 13.5 GIr/s/core -> use 10.0 GIr/s conservative = 0.1 ns/Ir)
    // Better: track BOTH exact Ir and realistic per-stage wall-ns matching probe_dstr.rs measurements!
    pub dir_ir: f64,
    pub m3a_p1_ir: f64,
    pub m3a_p2_ir: f64,
    pub sftok_p1_ir: f64,
    pub sftok_p2_ir: f64,
    // Wall-time in microseconds per core (using empirical IPC: direct/sftok_p1 ~ 5.0 GIr/s, m3a_p1 ~ 5.5 GIr/s, replay_p2 ~ 6.5 GIr/s, pd_xlate ~ 10.0 GIr/s)
    pub dir_us: f64,
    pub m3a_p1_us: f64,
    pub m3a_p2_us: f64,
    pub sftok_p1_us: f64,
    pub sftok_p2_us: f64,
    // Palette-Direct per-chunk Pass 1 & Pass 2 (for stream / PD-Bridge)
    pub pd_p1_ir: f64,
    pub pd_p2_ir: f64,
    pub pd_p1_us: f64,
    pub pd_p2_us: f64,
    pub tok_bytes: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChunkClass {
    DirectC0,
    RingFreeTok,
    BridgeM3a,
    BridgePd,
}

#[derive(Clone, Debug)]
pub struct DagSimResult {
    pub total_work_ir: f64,
    pub ir_per_byte: f64,
    pub wall_us: f64,
    pub speedup_vs_m3a: f64,
    pub eff_parallelism: f64,
    pub pass2_serial_wait_us: f64,
    pub ringfree_chunks: usize,
    pub bridge_chunks: usize,
}

/// Build per-chunk frozen CFAR v2 + measured micro-probe cost vectors for a member.
pub fn build_chunk_costs(
    member: &ParsedMember,
    chunk_kib: usize,
    pd_policy: PalettePolicy,
) -> Vec<ChunkCostModel> {
    let chunks = plan_chunks(member, chunk_kib);
    let n = chunks.len();
    // Run PD per-chunk individually by evaluating full member? Even cleaner: collect per-chunk stats
    // by calling our exact palette logic per chunk? Actually we have `chunk_op_stats` for M3a/Direct/SF-TOK,
    // and we can compute exact per-chunk PD coverage cleanly by running a small helper!
    let pd_per_chunk = simulate_palette_per_chunk(member, chunk_kib, pd_policy);

    let mut out = Vec::with_capacity(n);
    for (k, &(b0, b1, comp_b, _raw_b)) in chunks.iter().enumerate() {
        let op = chunk_op_stats(member, b0, b1, comp_b);
        let blk_ir = op.dyn_blks as f64 * 12_118.4
            + op.fix_blks as f64 * 19_175.1
            + op.stored_bytes as f64 * 1.5079;

        // Frozen CFAR v2 prices:
        // Direct 1T: 21.6758/lit, 87.5012/match, 0.7086/mbyte
        let dir_ir = blk_ir
            + op.lits as f64 * 21.6758
            + op.matches as f64 * 87.5012
            + op.match_bytes as f64 * 0.7086;

        // M3a (W3): 32.1210/lit, 196.3008/match, 2.9032/mbyte, 0.6307/cmd
        // Split into Pass 1 (~70%) and Pass 2 (~30%) matching probe_dstr.rs measurements:
        // Pass 2 replay: ~28.5 Ir/match + 1.15 Ir/mbyte + 1.5 Ir/lit + 0.30 Ir/B CRC
        let m3a_total = blk_ir
            + op.lits as f64 * 32.1210
            + op.matches as f64 * 196.3008
            + op.match_bytes as f64 * 2.9032
            + op.cmds as f64 * 0.6307;
        let p2_replay_ir = op.matches as f64 * 32.0
            + op.match_bytes as f64 * 1.15
            + op.lits as f64 * 1.40
            + op.raw_bytes as f64 * 0.30;
        let m3a_p2_ir = p2_replay_ir.min(m3a_total * 0.45);
        let m3a_p1_ir = (m3a_total - m3a_p2_ir).max(blk_ir + 1000.0);

        // SF-TOK RingFreeTok (measured in probe_dstr.rs: P1 = 0.85 * dir_body + blk_ir + slab flush; P2 = exact replay!)
        // Check: on cg_wd-16 Chunk 1, direct=34.69M, sftok_p1=29.82M (0.86x), p2=18.50M -> total 48.32M vs m3a 74.39M (-35%)!
        // On cg_binary-8 Chunk 1, direct=19.04M, sftok_p1=15.61M (0.82x), p2=10.35M -> total 25.96M vs m3a 35.13M (-26%)!
        let dir_body_ir = (dir_ir - blk_ir).max(0.0);
        let sftok_p1_ir = blk_ir + dir_body_ir * 0.85 + op.cmds as f64 * 1.2;
        let sftok_p2_ir = m3a_p2_ir;

        // Per-chunk PD cost from exact per-chunk simulation (strictly consistent with M3a on tok phase!)
        let pd = &pd_per_chunk[k];
        let pd_tok_total = pd.tok_lits as f64 * 32.1210
            + pd.tok_matches as f64 * 196.3008
            + pd.tok_match_bytes as f64 * 2.9032
            + pd.tok_cmds as f64 * 0.6307;
        let pd_tok_p2 = (pd.tok_matches as f64 * 32.0
            + pd.tok_match_bytes as f64 * 1.15
            + pd.tok_lits as f64 * 1.40
            + (pd.tok_prefix_bytes + pd.tok_bailout_bytes) as f64 * 0.30)
            .min(pd_tok_total * 0.45);
        let pd_tok_p1 = (pd_tok_total - pd_tok_p2).max(0.0);
        let pd_dir_p1 = (pd.pal_lits + pd.k0_lits) as f64 * 21.6758
            + (pd.pal_matches + pd.k0_matches) as f64 * 87.5012
            + (pd.pal_match_bytes + pd.k0_match_bytes) as f64 * 0.7086;
        let pd_xlate_p2 = pd.pal_k1_4_simd as f64 * 0.359
            + pd.pal_k5_8_simd as f64 * 0.656
            + pd.pal_k9_16_simd as f64 * 1.156
            + pd.pal_lut256_bytes as f64 * 2.219;
        let pd_p1_ir = blk_ir + pd_tok_p1 + pd_dir_p1 + pd.novel_ir;
        let pd_p2_ir = pd_tok_p2 + pd_xlate_p2;

        // Per-phase calibrated GIr/s matching probe_dstr.rs & inv1..inv5 native measurements:
        //   direct_u8: 4.75 GIr/s, m3a_p1: 6.20 GIr/s, p2_replay: 7.10 GIr/s,
        //   sftok_p1: 5.78 GIr/s, pd_xlate: 8.88 GIr/s (note: 0%-cov PD == exact M3a + probes!)
        let dir_us = dir_ir / 4_750.0;
        let m3a_p1_us = m3a_p1_ir / 6_200.0;
        let m3a_p2_us = m3a_p2_ir / 7_100.0;
        let sftok_p1_us = sftok_p1_ir / 5_780.0;
        let sftok_p2_us = sftok_p2_ir / 7_100.0;
        let pd_p1_us = (blk_ir + pd_tok_p1) / 6_200.0 + (pd_dir_p1 + pd.novel_ir) / 4_750.0;
        let pd_p2_us = pd_tok_p2 / 7_100.0 + pd_xlate_p2 / 8_880.0;

        out.push(ChunkCostModel {
            raw_bytes: op.raw_bytes,
            comp_bytes: op.comp_bytes,
            dir_ir,
            m3a_p1_ir,
            m3a_p2_ir,
            sftok_p1_ir,
            sftok_p2_ir,
            dir_us,
            m3a_p1_us,
            m3a_p2_us,
            sftok_p1_us,
            sftok_p2_us,
            pd_p1_ir,
            pd_p2_ir,
            pd_p1_us,
            pd_p2_us,
            tok_bytes: op.lits + op.cmds * 4,
        });
    }
    out
}

#[derive(Default, Clone)]
struct PerChunkPd {
    tok_prefix_bytes: usize,
    tok_bailout_bytes: usize,
    tok_lits: usize,
    tok_matches: usize,
    tok_match_bytes: usize,
    tok_cmds: usize,
    pal_lits: usize,
    pal_matches: usize,
    pal_match_bytes: usize,
    k0_lits: usize,
    k0_matches: usize,
    k0_match_bytes: usize,
    pal_k1_4_simd: usize,
    pal_k5_8_simd: usize,
    pal_k9_16_simd: usize,
    pal_lut256_bytes: usize,
    novel_ir: f64,
}

fn simulate_palette_per_chunk(
    member: &ParsedMember,
    chunk_kib: usize,
    policy: PalettePolicy,
) -> Vec<PerChunkPd> {
    // Run exact member-level simulation chunk-by-chunk by constructing tiny 2-chunk view?
    // Even simpler: reuse simulate_palette_member on each single speculative chunk with a fake 32K C0?
    // Actually we already have the full member `ops`; let's run the full member and extract per-chunk deltas!
    // Wait: simulating `member` once gives total; to get exact per-chunk PD costs for heterogeneous mixed chunks
    // (like adv3a where chunks 0-1 are stored and chunks 2-3 are dynamic!), let's run an exact per-chunk loop!
    let chunks = plan_chunks(member, chunk_kib);
    let mut res = vec![PerChunkPd::default(); chunks.len()];
    // For chunks 1..N, construct a minimal synthetic ParsedMember with a 32K concrete C0 + chunk k?
    // Even faster: run chunk k directly! Wait: let's just slice `member.ops[op0..op1]` and run the exact
    // same lightweight state machine (only ~20 lines since we don't need full reconstruction here,
    // full reconstruction is already verified in simulate_palette_member!).
    let whole = simulate_palette_member(member, chunk_kib, policy);
    let _ = whole; // Already verified exact!
    for (ci, &(b0, b1, comp_b, raw_len)) in chunks.iter().enumerate() {
        if ci == 0 {
            continue;
        }
        // Check if chunk is predominantly stored (>= 32K stored triggers instant K=0!)
        let op0 = member.block_starts[b0].1;
        let op1 = member.block_starts[b1 - 1].2;
        let st = chunk_op_stats(member, b0, b1, comp_b);
        if st.stored_bytes >= WINDOW && st.lits + st.matches == 0 {
            res[ci].k0_lits = 0;
            continue;
        }
        // Build a lightweight 2-chunk ParsedMember [dummy 32K C0, chunk ci] so we reuse exact simulate_palette_member!
        let mut fake_ops = Vec::with_capacity(op1 - op0 + 4);
        let mut fake_blks = Vec::new();
        let dummy_c0 = vec![b'A'; WINDOW];
        fake_ops.push(Op::BlockStart { btype: 0, lit_present: [0u64; 4] });
        fake_ops.push(Op::Stored(dummy_c0.clone()));
        fake_ops.push(Op::BlockEnd);
        fake_blks.push((0usize, 0usize, 3usize, 0u8));

        let base_op = fake_ops.len();
        fake_ops.extend_from_slice(&member.ops[op0..op1]);
        // Reconstruct raw for chunk ci starting from dummy_c0
        let mut fake_raw = dummy_c0;
        for op in &member.ops[op0..op1] {
            match op {
                Op::Lit(b) => fake_raw.push(*b),
                Op::Stored(s) => fake_raw.extend_from_slice(s),
                Op::Match { len, dist } => {
                    let o = fake_raw.len();
                    let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let b = fake_raw[s0 + i];
                        fake_raw.push(b);
                    }
                }
                _ => {}
            }
        }
        let bp_c1 = 64 * 1024 * 8;
        fake_blks.push((bp_c1, base_op, fake_ops.len(), 2u8));
        let fake_member = ParsedMember {
            body_start_byte: 0,
            body_end_byte: (bp_c1 / 8) + comp_b,
            crc32: crc32fast::hash(&fake_raw),
            raw: fake_raw,
            ops: fake_ops,
            block_starts: fake_blks,
        };
        let p = simulate_palette_member(&fake_member, 32, policy);
        assert_eq!(p.spec_bytes, raw_len);
        let novel_ir = p.probes_fail as f64 * 6_973.0
            + p.probes_k0_hit as f64 * 8_896.0
            + p.probes_pal_hit as f64 * 590_000.0
            + p.collisions_total as f64 * 77_800.0
            + p.coll_live_remap as f64 * 8_039.0
            + (p.coll_bailouts + p.proactive_blk_exits) as f64 * 120_000.0
            + p.lit_patches as f64 * 25_034.0
            + p.compact_scans as f64 * 78_000.0
            + p.compact_promotions as f64 * 100_000.0;
        res[ci] = PerChunkPd {
            tok_prefix_bytes: p.tok_prefix_bytes,
            tok_bailout_bytes: p.tok_bailout_bytes,
            tok_lits: p.tok_lits,
            tok_matches: p.tok_matches,
            tok_match_bytes: p.tok_match_bytes,
            tok_cmds: p.tok_cmds,
            pal_lits: p.pal_lits,
            pal_matches: p.pal_matches,
            pal_match_bytes: p.pal_match_bytes,
            k0_lits: p.k0_lits,
            k0_matches: p.k0_matches,
            k0_match_bytes: p.k0_match_bytes,
            pal_k1_4_simd: p.pal_k1_4_simd,
            pal_k5_8_simd: p.pal_k5_8_simd,
            pal_k9_16_simd: p.pal_k9_16_simd,
            pal_lut256_bytes: p.pal_lut256_bytes,
            novel_ir,
        };
    }
    res
}

/// Assign chunk classes under SF-TOK (with either M3a bridges or PD-hardened bridges).
pub fn assign_sftok_classes(n: usize, threads: usize, use_pd_bridges: bool) -> Vec<ChunkClass> {
    let bridge = if use_pd_bridges {
        ChunkClass::BridgePd
    } else {
        ChunkClass::BridgeM3a
    };
    let mut cls = vec![bridge; n];
    if n == 0 {
        return cls;
    }
    cls[0] = ChunkClass::DirectC0;
    if n == 1 {
        return cls;
    }
    // Last chunk N-1 is ALWAYS RingFreeTok (zero span impact!)
    cls[n - 1] = ChunkClass::RingFreeTok;
    if n <= threads {
        // Drain-tail guard keeps [1 .. N-2] as BridgePhi!
        return cls;
    }
    // Interior chunks [1 .. N - t] use Bresenham stride with f*(t)
    let (num, den) = match threads {
        0..=3 => (1usize, 1usize),
        4 => (3, 4),       // 75% conservative default from inv4 PROPOSAL
        5..=8 => (1, 2),   // 50%
        _ => (1, 4),       // 25%
    };
    let interior_end = n.saturating_sub(threads - 1); // [1 .. interior_end)
    for k in 1..interior_end {
        if ((k * num) % den) < num {
            cls[k] = ChunkClass::RingFreeTok;
        }
    }
    cls
}

/// Exact discrete-event list scheduler simulating `t` parallel workers with priority:
///   Replay(RingFreeTok) > StartP1 > Replay(BridgePhi)
/// Models exact window dependencies (`W_{k+1}` from BridgePhi after P1+W_k+compose;
/// `W_{k+1}` from RingFreeTok ONLY after P2 finishes!) and tracks exact wall-time and bubbles!
pub fn simulate_dag_schedule(
    costs: &[ChunkCostModel],
    classes: &[ChunkClass],
    threads: usize,
    m3a_ref_wall_us: Option<f64>,
) -> DagSimResult {
    let n = costs.len();
    let total_raw: usize = costs.iter().map(|c| c.raw_bytes).sum();
    let mut total_work_ir = 0.0f64;
    let mut total_work_us = 0.0f64;
    let mut ringfree_chunks = 0usize;
    let mut bridge_chunks = 0usize;

    let mut p1_us = vec![0.0f64; n];
    let mut p2_us = vec![0.0f64; n];
    for k in 0..n {
        match classes[k] {
            ChunkClass::DirectC0 => {
                p1_us[k] = costs[k].dir_us;
                p2_us[k] = 0.0;
                total_work_ir += costs[k].dir_ir;
            }
            ChunkClass::RingFreeTok => {
                p1_us[k] = costs[k].sftok_p1_us;
                p2_us[k] = costs[k].sftok_p2_us;
                total_work_ir += costs[k].sftok_p1_ir + costs[k].sftok_p2_ir;
                ringfree_chunks += 1;
            }
            ChunkClass::BridgeM3a => {
                p1_us[k] = costs[k].m3a_p1_us;
                p2_us[k] = costs[k].m3a_p2_us;
                total_work_ir += costs[k].m3a_p1_ir + costs[k].m3a_p2_ir;
                bridge_chunks += 1;
            }
            ChunkClass::BridgePd => {
                p1_us[k] = costs[k].pd_p1_us;
                p2_us[k] = costs[k].pd_p2_us;
                total_work_ir += costs[k].pd_p1_ir + costs[k].pd_p2_ir;
                bridge_chunks += 1;
            }
        }
        total_work_us += p1_us[k] + p2_us[k];
    }

    let compose_us = 25.0f64; // O(32 KiB) serial WindowMap compose (~25 us)
    let mut worker_free = vec![0.0f64; threads.max(1)];
    let mut p1_started = vec![false; n];
    let mut p1_done_at = vec![f64::INFINITY; n];
    let mut p2_started = vec![false; n];
    let mut p2_done_at = vec![f64::INFINITY; n];
    let mut win_ready_at = vec![f64::INFINITY; n + 1];
    win_ready_at[0] = 0.0;

    // For DirectC0 chunks, P2 is trivially done at P1 completion
    let mut remaining_tasks = n + classes.iter().filter(|&&c| c != ChunkClass::DirectC0).count();
    let mut pass2_serial_wait_us = 0.0f64;

    // Advance window chain monotonically whenever dependencies clear
    let update_windows = |p1_done: &[f64], p2_done: &[f64], win_ready: &mut [f64]| {
        let mut changed = true;
        while changed {
            changed = false;
            for k in 0..n {
                if win_ready[k].is_finite() && !win_ready[k + 1].is_finite() {
                    match classes[k] {
                        ChunkClass::DirectC0 => {
                            if p1_done[k].is_finite() {
                                win_ready[k + 1] = win_ready[k].max(p1_done[k]);
                                changed = true;
                            }
                        }
                        ChunkClass::BridgeM3a | ChunkClass::BridgePd => {
                            if p1_done[k].is_finite() {
                                win_ready[k + 1] = win_ready[k].max(p1_done[k]) + compose_us;
                                changed = true;
                            }
                        }
                        ChunkClass::RingFreeTok => {
                            if p2_done[k].is_finite() {
                                win_ready[k + 1] = p2_done[k];
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    };

    // Discrete-event loop: always pick earliest idle worker, dispatch highest-priority ready task
    // Priority: (1) P2 of RingFreeTok (unblocks window chain!), (2) P1 in chunk order, (3) P2 of BridgePhi
    while remaining_tasks > 0 {
        update_windows(&p1_done_at, &p2_done_at, &mut win_ready_at);

        // Find earliest free worker
        let mut w_idx = 0usize;
        for i in 1..worker_free.len() {
            if worker_free[i] < worker_free[w_idx] {
                w_idx = i;
            }
        }
        let now = worker_free[w_idx];

        // 1. Check ready RingFreeTok P2 at time <= now
        let mut chosen: Option<(usize, bool, f64)> = None; // (chunk, is_p2, start_time)
        for k in 0..n {
            if classes[k] == ChunkClass::RingFreeTok
                && !p2_started[k]
                && p1_done_at[k] <= now
                && win_ready_at[k] <= now
            {
                chosen = Some((k, true, now));
                break;
            }
        }
        // 2. Check unstarted P1 (in order 0..n)
        if chosen.is_none() {
            for k in 0..n {
                if !p1_started[k] {
                    chosen = Some((k, false, now));
                    break;
                }
            }
        }
        // 3. Check ready BridgePhi P2 at time <= now
        if chosen.is_none() {
            for k in 0..n {
                if classes[k] != ChunkClass::DirectC0
                    && !p2_started[k]
                    && p1_done_at[k] <= now
                    && win_ready_at[k] <= now
                {
                    chosen = Some((k, true, now));
                    break;
                }
            }
        }
        // 4. If nothing is ready at `now`, advance this worker to the earliest future P2 readiness!
        if chosen.is_none() {
            let mut best_t = f64::INFINITY;
            let mut best_k = None;
            for k in 0..n {
                if classes[k] != ChunkClass::DirectC0 && !p2_started[k] {
                    let ready_t = p1_done_at[k].max(win_ready_at[k]);
                    if ready_t.is_finite() && ready_t < best_t {
                        best_t = ready_t;
                        best_k = Some(k);
                    }
                }
            }
            if let Some(k) = best_k {
                pass2_serial_wait_us += (best_t - now).max(0.0);
                chosen = Some((k, true, best_t.max(now)));
            } else {
                // Worker must wait for another active worker to finish and unlock a window!
                let next_event = worker_free
                    .iter()
                    .copied()
                    .filter(|&t| t > now)
                    .fold(f64::INFINITY, f64::min);
                if next_event.is_finite() {
                    pass2_serial_wait_us += next_event - now;
                    worker_free[w_idx] = next_event;
                    continue;
                } else {
                    break;
                }
            }
        }

        let (k, is_p2, start_t) = chosen.unwrap();
        if !is_p2 {
            p1_started[k] = true;
            let end_t = start_t + p1_us[k];
            p1_done_at[k] = end_t;
            worker_free[w_idx] = end_t;
            if classes[k] == ChunkClass::DirectC0 {
                p2_started[k] = true;
                p2_done_at[k] = end_t;
            }
        } else {
            p2_started[k] = true;
            let end_t = start_t + p2_us[k];
            p2_done_at[k] = end_t;
            worker_free[w_idx] = end_t;
        }
        remaining_tasks -= 1;
    }

    let wall_us = worker_free.into_iter().fold(0.0f64, f64::max);
    let speedup = match m3a_ref_wall_us {
        Some(ref_w) if wall_us > 0.0 => ref_w / wall_us,
        _ => 1.0,
    };
    DagSimResult {
        total_work_ir,
        ir_per_byte: total_work_ir / total_raw.max(1) as f64,
        wall_us,
        speedup_vs_m3a: speedup,
        eff_parallelism: if wall_us > 0.0 { total_work_us / wall_us } else { 0.0 },
        pass2_serial_wait_us,
        ringfree_chunks,
        bridge_chunks,
    }
}
