//! Executable fresh-output resource model extending `model.rs` from exact released `v0.1.2`.
//!
//! Characterizes all fresh-output resource costs separately from irreducible DEFLATE semantics:
//!   - Marker materialisation/replay (`RingLinear`, `TokenStream`, `Carry::pass`, `replay`)
//!   - Chunk output storage (`cap` intermediate `job.out` allocations, first-touch faults, zero-fill)
//!   - Serial writer copy (`2U` `Output::write` memcpy, serial 4 KiB faults, ISIZE under-estimate realloc)
//!   - Userspace zero-fill (`out.resize(len, 0)` ERMS vs `calloc` demand-zero)
//!   - Write ordering & worker/writer availability (`threads_spawned`, `writer_busy_frac`, stalls)
//!
//! Evaluates six legal safe-Rust strategies (`F0`..`F5`) across all 12 core workloads plus
//! 4 held-out fresh-stress workloads, verified byte-for-byte against `upigz v0.1.2`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::model::{analyze_published_0_1_0, ResourceReport, SLOT_FIXED_BYTES, WINDOW};
use crate::schedule::{simulate_fresh_strategy, FreshChunkWork, FreshScheduleResult, FreshStrategy};
use crate::workloads;
use upigz::{Decoder, Input};

const PAGE_4K: u64 = 4096;

/// Machine-independent resource account for one `(workload, threads, strategy)` cell.
#[derive(Clone, Debug)]
pub struct FreshResourceAccount {
    pub workload: String,
    pub pair: String,
    pub split: &'static str,
    pub strategy: &'static str,
    pub threads: usize,
    pub chunk_size: usize,
    pub compressed_bytes: u64,
    pub decoded_bytes: u64,
    pub members: u64,
    pub chunks_kept: u64,
    pub eof_isize_hint: u64,
    pub isize_matches_total: bool,

    // 1. Irreducible DEFLATE fresh-output lower bound (necessary semantics)
    pub useful_min_traffic: u64,
    pub useful_fresh_faults_4k: u64,
    pub useful_peak_live_bytes: u64,
    pub total_symbols: u64,
    pub match_bytes: u64,
    pub finder_scan_bytes: u64,
    pub finder_intervals: u64,
    pub chunk0_out_bytes: u64,
    pub chunk0_symbols: u64,

    // 2. Implementation work decomposition (exact bytes / counts, zero hardware params)
    pub marker_ring_rw: u64,
    pub token_stream_rw: u64,
    pub carry_handoff_rw: u64,
    pub p2_replay_rw: u64,
    pub chunk_out_storage_bytes: u64,
    pub chunk_out_faults_4k: u64,
    pub chunk_out_zero_fill_bytes: u64,
    pub userspace_zero_fill_bytes: u64,
    pub serial_writer_memcpy_rw: u64,
    pub serial_final_faults_4k: u64,
    pub parallel_final_faults_4k: u64,
    pub spill_bytes: u64,
    pub realloc_copy_bytes: u64,
    pub total_fresh_physical_bytes: u64,
    pub amplification_over_useful: f64,

    // 3. Peak live storage & thread / scheduling metrics (byte-work units)
    pub token_stream_peak_live_bytes: u64,
    pub fresh_peak_live_bytes: u64,
    pub threads_spawned: usize,
    pub byte_sched: FreshScheduleResult,
    pub per_chunk_json: String,
}

impl FreshResourceAccount {
    pub fn to_json(&self) -> String {
        let s = &self.byte_sched;
        format!(
            concat!(
                "{{\"workload\":\"{}\",\"pair\":\"{}\",\"split\":\"{}\",\"strategy\":\"{}\",",
                "\"threads\":{},\"chunk_size\":{},\"compressed_bytes\":{},\"decoded_bytes\":{},",
                "\"members\":{},\"chunks_kept\":{},\"eof_isize_hint\":{},\"isize_matches_total\":{},",
                "\"useful_min_traffic\":{},\"useful_fresh_faults_4k\":{},\"useful_peak_live_bytes\":{},",
                "\"total_symbols\":{},\"match_bytes\":{},\"finder_scan_bytes\":{},\"finder_intervals\":{},",
                "\"chunk0_out_bytes\":{},\"chunk0_symbols\":{},",
                "\"marker_ring_rw\":{},\"token_stream_rw\":{},\"carry_handoff_rw\":{},\"p2_replay_rw\":{},",
                "\"chunk_out_storage_bytes\":{},\"chunk_out_faults_4k\":{},\"chunk_out_zero_fill_bytes\":{},",
                "\"userspace_zero_fill_bytes\":{},\"serial_writer_memcpy_rw\":{},",
                "\"serial_final_faults_4k\":{},\"parallel_final_faults_4k\":{},",
                "\"spill_bytes\":{},\"realloc_copy_bytes\":{},",
                "\"total_fresh_physical_bytes\":{},\"amplification_over_useful\":{:.4},",
                "\"token_stream_peak_live_bytes\":{},\"fresh_peak_live_bytes\":{},",
                "\"threads_spawned\":{},",
                "\"byte_w_eff\":{:.4},\"byte_worker_busy\":{:.4},\"byte_writer_busy\":{:.4},",
                "\"byte_stall_out_buf\":{:.1},\"byte_stall_slot\":{:.1},",
                "\"byte_stall_handoff\":{:.1},\"byte_stall_barrier\":{:.1},",
                "\"chunks\":[{}]}}"
            ),
            self.workload,
            self.pair,
            self.split,
            self.strategy,
            self.threads,
            self.chunk_size,
            self.compressed_bytes,
            self.decoded_bytes,
            self.members,
            self.chunks_kept,
            self.eof_isize_hint,
            self.isize_matches_total,
            self.useful_min_traffic,
            self.useful_fresh_faults_4k,
            self.useful_peak_live_bytes,
            self.total_symbols,
            self.match_bytes,
            self.finder_scan_bytes,
            self.finder_intervals,
            self.chunk0_out_bytes,
            self.chunk0_symbols,
            self.marker_ring_rw,
            self.token_stream_rw,
            self.carry_handoff_rw,
            self.p2_replay_rw,
            self.chunk_out_storage_bytes,
            self.chunk_out_faults_4k,
            self.chunk_out_zero_fill_bytes,
            self.userspace_zero_fill_bytes,
            self.serial_writer_memcpy_rw,
            self.serial_final_faults_4k,
            self.parallel_final_faults_4k,
            self.spill_bytes,
            self.realloc_copy_bytes,
            self.total_fresh_physical_bytes,
            self.amplification_over_useful,
            self.token_stream_peak_live_bytes,
            self.fresh_peak_live_bytes,
            self.threads_spawned,
            s.effective_parallelism,
            s.worker_busy_frac,
            s.writer_busy_frac,
            s.stall_waiting_out_buf,
            s.stall_waiting_slot,
            s.stall_waiting_handoff,
            s.stall_barrier,
            self.per_chunk_json
        )
    }
}

/// Compute `Vec` doubling reallocation copy bytes when `Output::write` starts at `init_cap`
/// and appends chunks of lengths `chunk_lens` sequentially.
fn compute_realloc_copy_bytes(init_cap: u64, chunk_lens: &[u64]) -> u64 {
    let mut cap = init_cap;
    let mut len = 0u64;
    let mut copied = 0u64;
    for &cl in chunk_lens {
        if len + cl > cap {
            copied += len; // old prefix copied into new allocation
            cap = (cap * 2).max(len + cl);
        }
        len += cl;
    }
    copied
}

/// Derive exact machine-independent fresh-output resource accounts for `strategy` from the
/// ticked chunk trace `r` (which matches exact `v0.1.2` chunk boundaries and symbols).
pub fn account_fresh_strategy(
    name: &str,
    pair: &str,
    split: &'static str,
    gz: &[u8],
    r: &ResourceReport,
    strategy: FreshStrategy,
) -> FreshResourceAccount {
    let u = r.decoded_bytes;
    let c = r.compressed_bytes;
    let t = r.threads;
    let cap = t + 2;
    let eof_isize_raw = gz
        .last_chunk::<4>()
        .map(|b| u32::from_le_bytes(*b) as u64)
        .unwrap_or(0);
    let max_deflate = c.saturating_mul(1032);
    let eof_isize_hint = eof_isize_raw.min(max_deflate);
    let isize_matches_total = eof_isize_hint == u;

    let useful_min = c + 2 * u + r.match_bytes;
    let useful_faults = u.div_ceil(PAGE_4K);
    let useful_peak_live = c + u;
    let total_symbols = r.literals + r.matches + r.blocks_dyn + r.blocks_fix;
    let finder_scan = r.finder_dyn_scan_bytes
        + r.finder_stored_scan_bytes
        + r.header_close_scan_bytes
        + r.another_member_scan_bytes;

    let kept_chunks: Vec<_> = r.chunks.iter().filter(|ch| !ch.is_fp_discarded).collect();
    let n_kept = kept_chunks.len();
    let chunk0_out = kept_chunks.first().map_or(0, |ch| ch.out_len);
    let chunk0_syms = kept_chunks
        .first()
        .map_or(0, |ch| ch.literals + ch.matches + ch.blocks_dyn + ch.blocks_fix);

    // Emit compact per-chunk primitive vector for Python hardware calibration / i9 curve simulator
    let per_chunk_json = kept_chunks
        .iter()
        .map(|ch| {
            let p1_ring = ch.ring_reset_bytes_w
                + ch.ring_lit_bytes_w
                + ch.ring_match_logical_rw
                + ch.ring_match_overshoot_rw
                + ch.ring_rewind_rw
                + ch.ring_finish_phi_rw;
            let tok = ch.lits_bytes + ch.cmds_count * 4;
            let p2 = tok
                + ch.lits_bytes
                + ch.p2_lit_wide_overshoot_w
                + ch.p2_match_logical_rw
                + ch.p2_match_overshoot_rw
                + ch.out_len;
            let syms = ch.literals + ch.matches + ch.blocks_dyn + ch.blocks_fix;
            format!(
                "{{\"seq\":{},\"comp\":{},\"out\":{},\"syms\":{},\"mat_b\":{},\"p1_ring\":{},\"tok\":{},\"p2\":{},\"phi_rw\":{},\"first_zero\":{}}}",
                ch.seq,
                ch.comp_bytes,
                ch.out_len,
                syms,
                ch.match_bytes,
                p1_ring,
                tok,
                p2,
                ch.resolve_phi_reads + ch.resolve_phi_writes,
                ch.out_first_touch_zero
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    let all_ring_rw = r.ring_reset_bytes_w
        + r.ring_lit_bytes_w
        + r.ring_match_logical_rw
        + r.ring_match_overshoot_rw
        + r.ring_rewind_rw
        + r.ring_finish_phi_rw;
    let all_tok_rw = r.token_stream_write_bytes + r.token_stream_read_bytes;
    let all_handoff_rw = r.resolve_phi_reads + r.resolve_phi_writes;
    let all_p2_rw = r.lits_bytes
        + r.p2_lit_wide_overshoot_w
        + r.p2_match_logical_rw
        + r.p2_match_overshoot_rw
        + r.crc_read_bytes;

    // Chunk 0's pass-1/pass-2 implementation work (eliminated by F3/F4)
    let ch0_ring = kept_chunks.first().map_or(0, |ch| {
        ch.ring_reset_bytes_w
            + ch.ring_lit_bytes_w
            + ch.ring_match_logical_rw
            + ch.ring_match_overshoot_rw
            + ch.ring_rewind_rw
            + ch.ring_finish_phi_rw
    });
    let ch0_tok = kept_chunks
        .first()
        .map_or(0, |ch| 2 * (ch.lits_bytes + ch.cmds_count * 4));
    let ch0_handoff = kept_chunks
        .first()
        .map_or(0, |ch| ch.resolve_phi_reads + ch.resolve_phi_writes);

    // Direct 1-pass byte traffic for a single chunk or whole file
    let direct_whole_bytes = c + u + r.match_bytes + r.p2_match_overshoot_rw + u;

    // Compute per-chunk spill flags for ISIZE-carving strategies (F1, F3, F4, F5)
    let mut prefix = 0u64;
    let mut spilled_flag = false;
    let mut chunk_is_spilled = Vec::with_capacity(n_kept);
    let mut spill_bytes = 0u64;
    for ch in &kept_chunks {
        if !spilled_flag && prefix + ch.out_len <= eof_isize_hint {
            prefix += ch.out_len;
            chunk_is_spilled.push(false);
        } else {
            spilled_flag = true;
            spill_bytes += ch.out_len;
            chunk_is_spilled.push(true);
        }
    }

    // Build byte-work FreshChunkWork vector for dimensionless schedule simulation
    let fresh_chunks: Vec<FreshChunkWork> = kept_chunks
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let p1_ring = ch.ring_reset_bytes_w
                + ch.ring_lit_bytes_w
                + ch.ring_match_logical_rw
                + ch.ring_match_overshoot_rw
                + ch.ring_rewind_rw
                + ch.ring_finish_phi_rw;
            let tok = ch.lits_bytes + ch.cmds_count * 4;
            let p1 = ch.comp_bytes + p1_ring + tok;
            let handoff = ch.resolve_phi_reads + ch.resolve_phi_writes;
            let replay = tok
                + ch.lits_bytes
                + ch.p2_lit_wide_overshoot_w
                + ch.p2_match_logical_rw
                + ch.p2_match_overshoot_rw
                + ch.out_len; // CRC read
            let direct1p = ch.comp_bytes
                + ch.out_len
                + ch.match_bytes
                + ch.p2_match_overshoot_rw
                + ch.out_len;
            FreshChunkWork {
                seq: ch.seq,
                out_len: ch.out_len as usize,
                token_bytes: tok as usize,
                pass1: p1 as f64,
                handoff: handoff as f64,
                direct1p: direct1p as f64,
                replay: replay as f64,
                chunk_out_zero_fault: ch.out_first_touch_zero as f64,
                final_fault: ch.out_len as f64, // OS zero-page fill: 1x U bytes
                userspace_zero: ch.out_len as f64,
                writer_memcpy: (2 * ch.out_len) as f64,
                l3_spill_penalty: (2 * tok) as f64, // DRAM write + read of evicted TokenStream
                spill_copy: (2 * ch.out_len) as f64,
                is_spilled: chunk_is_spilled[i],
            }
        })
        .collect();

    let byte_sched = simulate_fresh_strategy(
        strategy,
        &fresh_chunks,
        t,
        if t == 1 { 0.0 } else { finder_scan as f64 },
        r.intervals as usize,
        0.0,
        0.0,
    );

    // Strategy-specific exact resource ledger
    let chunk_lens: Vec<u64> = kept_chunks.iter().map(|ch| ch.out_len).collect();
    let total_tok_all_chunks: u64 = kept_chunks
        .iter()
        .map(|ch| ch.lits_bytes + ch.cmds_count * 4)
        .sum();
    let sum_out_caps_v012: u64 = r.out_first_touch_zero;

    if t == 1 {
        // v0.1.2 `t=1` runs `decode_direct_vec` (single pass):
        // F0 & F5 pay `out.resize(next_len, 0)` userspace zero-fill (1x U);
        // F1..F4 use `calloc` demand-zero (0 userspace zero-fill!).
        let userspace_zero = match strategy {
            FreshStrategy::F0V012Baseline | FreshStrategy::F5NegResizeCarve => u,
            _ => 0,
        };
        let realloc_copy = compute_realloc_copy_bytes(eof_isize_hint, &chunk_lens);
        let total_phys = direct_whole_bytes + userspace_zero + 2 * realloc_copy;
        return FreshResourceAccount {
            workload: name.to_string(),
            pair: pair.to_string(),
            split,
            strategy: strategy.name(),
            threads: t,
            chunk_size: r.chunk_size,
            compressed_bytes: c,
            decoded_bytes: u,
            members: r.members,
            chunks_kept: r.chunks_kept,
            eof_isize_hint,
            isize_matches_total,
            useful_min_traffic: useful_min,
            useful_fresh_faults_4k: useful_faults,
            useful_peak_live_bytes: useful_peak_live,
            total_symbols,
            match_bytes: r.match_bytes,
            finder_scan_bytes: 0,
            finder_intervals: 1,
            chunk0_out_bytes: u,
            chunk0_symbols: total_symbols,
            marker_ring_rw: 0,
            token_stream_rw: 0,
            carry_handoff_rw: 0,
            p2_replay_rw: u + r.match_bytes + r.p2_match_overshoot_rw + u,
            chunk_out_storage_bytes: 0,
            chunk_out_faults_4k: 0,
            chunk_out_zero_fill_bytes: 0,
            userspace_zero_fill_bytes: userspace_zero,
            serial_writer_memcpy_rw: 0,
            serial_final_faults_4k: useful_faults,
            parallel_final_faults_4k: 0,
            spill_bytes: 0,
            realloc_copy_bytes: realloc_copy,
            total_fresh_physical_bytes: total_phys,
            amplification_over_useful: total_phys as f64 / useful_min.max(1) as f64,
            token_stream_peak_live_bytes: 0,
            fresh_peak_live_bytes: c + u + 170_000, // DirectScratch tables + Vec<u8>
            threads_spawned: 0,
            byte_sched,
            per_chunk_json,
        };
    }

    // t >= 2
    match strategy {
        FreshStrategy::F0V012Baseline => {
            let realloc_copy = compute_realloc_copy_bytes(eof_isize_hint, &chunk_lens);
            // v0.1.2 already has C1 (keep-out-len: out_reused_zero_fill == 0) and C3 (recycled windows)
            let chunk_out_faults = sum_out_caps_v012.div_ceil(PAGE_4K);
            let serial_writer_memcpy = 2 * u;
            let total_phys = finder_scan
                + c
                + all_ring_rw
                + all_tok_rw
                + all_handoff_rw
                + sum_out_caps_v012 // initial zero-fill of `cap` intermediate `job.out` Vecs
                + all_p2_rw
                + serial_writer_memcpy
                + 2 * realloc_copy;
            let tok_peak = (cap as u64).min(n_kept as u64) * r.peak_token_stream_bytes;
            let peak_live = c
                + r.slot_fixed_bytes_total
                + tok_peak
                + sum_out_caps_v012
                + (cap as u64 * WINDOW as u64)
                + u;
            FreshResourceAccount {
                workload: name.to_string(),
                pair: pair.to_string(),
                split,
                strategy: strategy.name(),
                threads: t,
                chunk_size: r.chunk_size,
                compressed_bytes: c,
                decoded_bytes: u,
                members: r.members,
                chunks_kept: r.chunks_kept,
                eof_isize_hint,
                isize_matches_total,
                useful_min_traffic: useful_min,
                useful_fresh_faults_4k: useful_faults,
                useful_peak_live_bytes: useful_peak_live,
                total_symbols,
                match_bytes: r.match_bytes,
                finder_scan_bytes: finder_scan,
                finder_intervals: r.intervals,
                chunk0_out_bytes: chunk0_out,
                chunk0_symbols: chunk0_syms,
                marker_ring_rw: all_ring_rw,
                token_stream_rw: all_tok_rw,
                carry_handoff_rw: all_handoff_rw,
                p2_replay_rw: all_p2_rw,
                chunk_out_storage_bytes: sum_out_caps_v012,
                chunk_out_faults_4k: chunk_out_faults,
                chunk_out_zero_fill_bytes: sum_out_caps_v012,
                userspace_zero_fill_bytes: 0,
                serial_writer_memcpy_rw: serial_writer_memcpy,
                serial_final_faults_4k: useful_faults,
                parallel_final_faults_4k: 0,
                spill_bytes: 0,
                realloc_copy_bytes: realloc_copy,
                total_fresh_physical_bytes: total_phys,
                amplification_over_useful: total_phys as f64 / useful_min.max(1) as f64,
                token_stream_peak_live_bytes: tok_peak,
                fresh_peak_live_bytes: peak_live,
                threads_spawned: byte_sched.threads_spawned,
                byte_sched,
                per_chunk_json,
            }
        }
        FreshStrategy::F1DirectCarve | FreshStrategy::F5NegResizeCarve => {
            let serial_resize = strategy == FreshStrategy::F5NegResizeCarve;
            let direct_bytes = u.saturating_sub(spill_bytes);
            let userspace_zero = if serial_resize { direct_bytes } else { 0 };
            let serial_faults = if serial_resize {
                u.div_ceil(PAGE_4K)
            } else {
                spill_bytes.div_ceil(PAGE_4K)
            };
            let parallel_faults = if serial_resize {
                0
            } else {
                direct_bytes.div_ceil(PAGE_4K)
            };
            let spill_faults = spill_bytes.div_ceil(PAGE_4K);
            let spill_memcpy = 2 * spill_bytes;
            let total_phys = finder_scan
                + c
                + all_ring_rw
                + all_tok_rw
                + all_handoff_rw
                + userspace_zero
                + spill_bytes // zero-fill of spilled fallback buffers
                + all_p2_rw
                + spill_memcpy;
            let tok_peak = (cap as u64).min(n_kept as u64) * r.peak_token_stream_bytes;
            let peak_live = c
                + r.slot_fixed_bytes_total
                + tok_peak
                + spill_bytes
                + (cap as u64 * WINDOW as u64)
                + u;
            FreshResourceAccount {
                workload: name.to_string(),
                pair: pair.to_string(),
                split,
                strategy: strategy.name(),
                threads: t,
                chunk_size: r.chunk_size,
                compressed_bytes: c,
                decoded_bytes: u,
                members: r.members,
                chunks_kept: r.chunks_kept,
                eof_isize_hint,
                isize_matches_total,
                useful_min_traffic: useful_min,
                useful_fresh_faults_4k: useful_faults,
                useful_peak_live_bytes: useful_peak_live,
                total_symbols,
                match_bytes: r.match_bytes,
                finder_scan_bytes: finder_scan,
                finder_intervals: r.intervals,
                chunk0_out_bytes: chunk0_out,
                chunk0_symbols: chunk0_syms,
                marker_ring_rw: all_ring_rw,
                token_stream_rw: all_tok_rw,
                carry_handoff_rw: all_handoff_rw,
                p2_replay_rw: all_p2_rw,
                chunk_out_storage_bytes: spill_bytes,
                chunk_out_faults_4k: spill_faults,
                chunk_out_zero_fill_bytes: spill_bytes,
                userspace_zero_fill_bytes: userspace_zero,
                serial_writer_memcpy_rw: spill_memcpy,
                serial_final_faults_4k: serial_faults,
                parallel_final_faults_4k: parallel_faults,
                spill_bytes,
                realloc_copy_bytes: if spill_bytes > 0 { direct_bytes } else { 0 },
                total_fresh_physical_bytes: total_phys,
                amplification_over_useful: total_phys as f64 / useful_min.max(1) as f64,
                token_stream_peak_live_bytes: tok_peak,
                fresh_peak_live_bytes: peak_live,
                threads_spawned: byte_sched.threads_spawned,
                byte_sched,
                per_chunk_json,
            }
        }
        FreshStrategy::F2TwoPhaseExact => {
            // Holds ALL N TokenStreams live at once, zero spills, exact calloc(U)
            let total_phys = finder_scan + c + all_ring_rw + all_tok_rw + all_handoff_rw + all_p2_rw;
            let peak_live = c
                + (t as u64 * SLOT_FIXED_BYTES)
                + total_tok_all_chunks
                + (n_kept as u64 * WINDOW as u64)
                + u;
            FreshResourceAccount {
                workload: name.to_string(),
                pair: pair.to_string(),
                split,
                strategy: strategy.name(),
                threads: t,
                chunk_size: r.chunk_size,
                compressed_bytes: c,
                decoded_bytes: u,
                members: r.members,
                chunks_kept: r.chunks_kept,
                eof_isize_hint,
                isize_matches_total,
                useful_min_traffic: useful_min,
                useful_fresh_faults_4k: useful_faults,
                useful_peak_live_bytes: useful_peak_live,
                total_symbols,
                match_bytes: r.match_bytes,
                finder_scan_bytes: finder_scan,
                finder_intervals: r.intervals,
                chunk0_out_bytes: chunk0_out,
                chunk0_symbols: chunk0_syms,
                marker_ring_rw: all_ring_rw,
                token_stream_rw: all_tok_rw,
                carry_handoff_rw: all_handoff_rw,
                p2_replay_rw: all_p2_rw,
                chunk_out_storage_bytes: 0,
                chunk_out_faults_4k: 0,
                chunk_out_zero_fill_bytes: 0,
                userspace_zero_fill_bytes: 0,
                serial_writer_memcpy_rw: 0,
                serial_final_faults_4k: 0,
                parallel_final_faults_4k: useful_faults,
                spill_bytes: 0,
                realloc_copy_bytes: 0,
                total_fresh_physical_bytes: total_phys,
                amplification_over_useful: total_phys as f64 / useful_min.max(1) as f64,
                token_stream_peak_live_bytes: total_tok_all_chunks,
                fresh_peak_live_bytes: peak_live,
                threads_spawned: byte_sched.threads_spawned,
                byte_sched,
                per_chunk_json,
            }
        }
        FreshStrategy::F3DirectCarveCh0 | FreshStrategy::F4DirectCarveCh0Chunk256k => {
            // Eliminates Pass-1 RingLinear + TokenStream + Carry::pass on Chunk 0 (and on 1-chunk stretches!)
            let ring_rw = all_ring_rw.saturating_sub(ch0_ring);
            let tok_rw = all_tok_rw.saturating_sub(ch0_tok);
            let handoff_rw = all_handoff_rw.saturating_sub(ch0_handoff);
            let direct_bytes = u.saturating_sub(spill_bytes);
            let spill_faults = spill_bytes.div_ceil(PAGE_4K);
            let spill_memcpy = 2 * spill_bytes;
            let total_phys = finder_scan
                + c
                + ring_rw
                + tok_rw
                + handoff_rw
                + spill_bytes
                + all_p2_rw
                + spill_memcpy;
            let tok_peak = if n_kept <= 1 {
                0
            } else {
                (cap as u64).min((n_kept - 1) as u64) * r.peak_token_stream_bytes
            };
            let slots_mem = if n_kept <= 1 {
                170_000
            } else {
                r.slot_fixed_bytes_total + 170_000
            };
            let peak_live = c
                + slots_mem
                + tok_peak
                + spill_bytes
                + if n_kept <= 1 { 0 } else { cap as u64 * WINDOW as u64 }
                + u;
            FreshResourceAccount {
                workload: name.to_string(),
                pair: pair.to_string(),
                split,
                strategy: strategy.name(),
                threads: t,
                chunk_size: r.chunk_size,
                compressed_bytes: c,
                decoded_bytes: u,
                members: r.members,
                chunks_kept: r.chunks_kept,
                eof_isize_hint,
                isize_matches_total,
                useful_min_traffic: useful_min,
                useful_fresh_faults_4k: useful_faults,
                useful_peak_live_bytes: useful_peak_live,
                total_symbols,
                match_bytes: r.match_bytes,
                finder_scan_bytes: finder_scan,
                finder_intervals: r.intervals,
                chunk0_out_bytes: chunk0_out,
                chunk0_symbols: chunk0_syms,
                marker_ring_rw: ring_rw,
                token_stream_rw: tok_rw,
                carry_handoff_rw: handoff_rw,
                p2_replay_rw: all_p2_rw,
                chunk_out_storage_bytes: spill_bytes,
                chunk_out_faults_4k: spill_faults,
                chunk_out_zero_fill_bytes: spill_bytes,
                userspace_zero_fill_bytes: 0,
                serial_writer_memcpy_rw: spill_memcpy,
                serial_final_faults_4k: spill_faults,
                parallel_final_faults_4k: direct_bytes.div_ceil(PAGE_4K),
                spill_bytes,
                realloc_copy_bytes: if spill_bytes > 0 { direct_bytes } else { 0 },
                total_fresh_physical_bytes: total_phys,
                amplification_over_useful: total_phys as f64 / useful_min.max(1) as f64,
                token_stream_peak_live_bytes: tok_peak,
                fresh_peak_live_bytes: peak_live,
                threads_spawned: byte_sched.threads_spawned,
                byte_sched,
                per_chunk_json,
            }
        }
    }
}

const TRAIN_WLS: &[&str] = &[
    "wd_like_64m",
    "silesia_like_64m",
    "long_match_32m",
    "short_match_32m",
    "single_chunk_4m",
    "stored_mixed_16m",
];

/// Run the full fresh-output resource model across all 12 core + 4 held-out fresh stress workloads,
/// verifying byte-for-byte parity against `upigz v0.1.2` and writing machine-readable JSON.
pub fn cmd_analyze_fresh(cache_dir: &Path, json_out: Option<&Path>) {
    println!("=== Static Storage-Effect & Dependency Witnesses (8/8) ===");
    for w in crate::storage_effects::run_all_static_witnesses() {
        println!(
            "  [{}] {}: {}",
            if w.passed { "PASS" } else { "FAIL" },
            w.name,
            w.detail
        );
        assert!(w.passed, "static witness failed: {}", w.name);
    }

    let mut items: Vec<(String, String, &'static str, PathBuf)> = Vec::new();
    for spec in workloads::all_workloads() {
        let p = workloads::ensure_workload(cache_dir, &spec);
        let split = if TRAIN_WLS.contains(&spec.name) {
            "train"
        } else {
            "heldout"
        };
        items.push((spec.name.to_string(), spec.pair.to_string(), split, p));
    }
    for spec in workloads::fresh_stress_workloads() {
        let p = workloads::ensure_fresh_workload(cache_dir, &spec);
        items.push((
            spec.name.to_string(),
            spec.pair.to_string(),
            "heldout_stress",
            p,
        ));
    }

    println!("\n=== Executable v0.1.2 Fresh-Output Resource Model (F0..F5) ===");
    let mut json_rows = Vec::new();
    for (name, pair, split, path) in &items {
        let gz = fs::read(path).expect("read gz");
        let inp = Input::from(gz.clone());
        let ref_out = Decoder::new().threads(1).decode(&inp).expect("v0.1.2 decode");
        let ref_crc = crc32fast::hash(&ref_out);
        let ref_len = ref_out.len();
        drop(ref_out);

        for &threads in &[1usize, 2usize, 4usize, 10usize] {
            let (rep_default, out_default) =
                analyze_published_0_1_0(&gz, threads, None, false).expect("model default");
            assert_eq!(out_default.len(), ref_len, "len mismatch on {name} t={threads}");
            assert_eq!(
                crc32fast::hash(&out_default),
                ref_crc,
                "crc mismatch on {name} t={threads}"
            );
            drop(out_default);

            // For F4 (`chunk = 256 KiB` from t >= 4 && C >= 2 MiB): compute matched 256 KiB chunk trace
            let rep_256k = if threads >= 4 && gz.len() >= (2 << 20) && rep_default.chunk_size > (256 << 10) {
                let (r256, o256) = analyze_published_0_1_0(&gz, threads, Some(256 << 10), false)
                    .expect("model 256k");
                assert_eq!(o256.len(), ref_len);
                assert_eq!(crc32fast::hash(&o256), ref_crc);
                Some(r256)
            } else {
                None
            };

            for &strat in FreshStrategy::all() {
                let rep = if strat == FreshStrategy::F4DirectCarveCh0Chunk256k {
                    rep_256k.as_ref().unwrap_or(&rep_default)
                } else {
                    &rep_default
                };
                let acc = account_fresh_strategy(name, pair, split, &gz, rep, strat);
                if threads == 4 && matches!(
                    strat,
                    FreshStrategy::F0V012Baseline
                        | FreshStrategy::F1DirectCarve
                        | FreshStrategy::F2TwoPhaseExact
                        | FreshStrategy::F3DirectCarveCh0
                        | FreshStrategy::F4DirectCarveCh0Chunk256k
                ) {
                    println!(
                        "{name:18} | t={threads:<2} | {:24} | amp={:.2}x | wrCopy={:5.1}M | chOut={:4.1}M | zeroU={:4.1}M | flt(S/P)={:5}/{:5} | rss={:5.1}M | wEff={:.2} wrBusy={:.2}",
                        acc.strategy,
                        acc.amplification_over_useful,
                        acc.serial_writer_memcpy_rw as f64 / 1e6,
                        acc.chunk_out_storage_bytes as f64 / 1e6,
                        acc.userspace_zero_fill_bytes as f64 / 1e6,
                        acc.serial_final_faults_4k,
                        acc.parallel_final_faults_4k,
                        acc.fresh_peak_live_bytes as f64 / 1e6,
                        acc.byte_sched.effective_parallelism,
                        acc.byte_sched.writer_busy_frac,
                    );
                }
                json_rows.push(acc.to_json());
            }
        }
    }

    if let Some(p) = json_out {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).ok();
        }
        fs::write(p, format!("[\n{}\n]\n", json_rows.join(",\n"))).expect("write fresh model json");
        println!("\nWrote fresh resource model receipt to {}", p.display());
    }
}

/// Microbenchmark isolating VM physical primitive costs for fresh output:
///   1. `calloc_mmap` (`vec![0u8; n]` + parallel/serial first-touch write + drop)
///   2. `probe_then_calloc` (`try_reserve_exact(n)` -> drop -> `vec![0u8; n]` -> write)
///   3. `reserve_resize_zero` (`try_reserve_exact(n)` + `resize(n, 0)` + write)
///   4. `memcpy_to_fresh` (serial `extend_from_slice` from source chunks into reserved `Vec<u8>`)
///   5. Parallel first-touch page faults at `t = 1, 2, 4` via `split_at_mut` inside `std::thread::scope`
pub fn cmd_microbench(size_mib: usize, rounds: usize) {
    let n = size_mib << 20;
    println!("=== VM Fresh-Output Memory & Fault Microbenchmark ({size_mib} MiB, {rounds} rounds) ===");
    let src = vec![0x5Au8; 4 << 20]; // 4 MiB source chunk

    let run_case = |label: &str, f: &dyn Fn() -> (u128, u128)| {
        let _ = f(); // warmup
        let mut call_ms = Vec::with_capacity(rounds);
        let mut drop_ms = Vec::with_capacity(rounds);
        for _ in 0..rounds {
            let (c_ns, d_ns) = f();
            call_ms.push(c_ns as f64 / 1e6);
            drop_ms.push(d_ns as f64 / 1e6);
        }
        call_ms.sort_by(|a, b| a.total_cmp(b));
        drop_ms.sort_by(|a, b| a.total_cmp(b));
        let med_c = call_ms[rounds / 2];
        let med_d = drop_ms[rounds / 2];
        let gbs_c = (n as f64 / 1e9) / (med_c / 1e3);
        let gbs_d = (n as f64 / 1e9) / (med_d / 1e3);
        println!(
            "  {label:30} | call={med_c:7.2} ms ({gbs_c:5.2} GB/s, {:.3} ms/MB) | drop_inc={med_d:7.2} ms ({gbs_d:5.2} GB/s)",
            med_c / (n as f64 / 1e6)
        );
    };

    // 1. Serial `extend_from_slice` into `try_reserve_exact` Vec (models v0.1.2 `Output::write`)
    run_case("serial_output_write_memcpy", &|| {
        let t0 = Instant::now();
        let mut out = Vec::new();
        out.try_reserve_exact(n).unwrap();
        let mut rem = n;
        while rem > 0 {
            let take = rem.min(src.len());
            out.extend_from_slice(&src[..take]);
            rem -= take;
        }
        std::hint::black_box(out[n - 1]);
        let call_ns = t0.elapsed().as_nanos();
        drop(out);
        let drop_ns = t0.elapsed().as_nanos();
        (call_ns, drop_ns)
    });

    // 2. Serial `try_reserve_exact` + `resize(n, 0)` (models F5 / v0.1.2 t=1 double-zeroing)
    run_case("serial_reserve_plus_resize0", &|| {
        let t0 = Instant::now();
        let mut out = Vec::new();
        out.try_reserve_exact(n).unwrap();
        out.resize(n, 0);
        std::hint::black_box(out[n - 1]);
        let call_ns = t0.elapsed().as_nanos();
        drop(out);
        let drop_ns = t0.elapsed().as_nanos();
        (call_ns, drop_ns)
    });

    // 3. `vec![0u8; n]` (`calloc` only, zero touches)
    run_case("calloc_alloc_only_untouched", &|| {
        let t0 = Instant::now();
        let out = vec![0u8; n];
        std::hint::black_box(out.as_ptr());
        let call_ns = t0.elapsed().as_nanos();
        drop(out);
        let drop_ns = t0.elapsed().as_nanos();
        (call_ns, drop_ns)
    });

    // 4. `try_reserve_exact` probe + drop + `vec![0u8; n]` (alloc only)
    run_case("probe_drop_then_calloc_only", &|| {
        let t0 = Instant::now();
        let mut probe = Vec::<u8>::new();
        probe.try_reserve_exact(n).unwrap();
        drop(probe);
        let out = vec![0u8; n];
        std::hint::black_box(out.as_ptr());
        let call_ns = t0.elapsed().as_nanos();
        drop(out);
        let drop_ns = t0.elapsed().as_nanos();
        (call_ns, drop_ns)
    });

    // 5. Parallel first-touch page faults + write into `vec![0u8; n]` via `split_at_mut` (t=1, 2, 4)
    for threads in [1usize, 2, 4] {
        let label = format!("calloc_par_write_t{threads}");
        run_case(&label, &|| {
            let t0 = Instant::now();
            let mut out = vec![0u8; n];
            let chunk = n.div_ceil(threads);
            std::thread::scope(|sc| {
                let mut rem = out.as_mut_slice();
                for _ in 0..threads {
                    let take = chunk.min(rem.len());
                    let (part, rest) = rem.split_at_mut(take);
                    rem = rest;
                    sc.spawn(move || {
                        for stripe in part.chunks_mut(65_536) {
                            stripe.fill(0x5A);
                        }
                    });
                }
            });
            std::hint::black_box(out[n - 1]);
            let call_ns = t0.elapsed().as_nanos();
            drop(out);
            let drop_ns = t0.elapsed().as_nanos();
            (call_ns, drop_ns)
        });
    }

    // 6. Parallel write into `probe_drop_then_calloc` (check whether probe affects glibc mmap!)
    run_case("probe_calloc_par_write_t4", &|| {
        let t0 = Instant::now();
        let mut probe = Vec::<u8>::new();
        probe.try_reserve_exact(n).unwrap();
        drop(probe);
        let mut out = vec![0u8; n];
        let chunk = n.div_ceil(4);
        std::thread::scope(|sc| {
            let mut rem = out.as_mut_slice();
            for _ in 0..4 {
                let take = chunk.min(rem.len());
                let (part, rest) = rem.split_at_mut(take);
                rem = rest;
                sc.spawn(move || {
                    for stripe in part.chunks_mut(65_536) {
                        stripe.fill(0x5A);
                    }
                });
            }
        });
        std::hint::black_box(out[n - 1]);
        let call_ns = t0.elapsed().as_nanos();
        drop(out);
        let drop_ns = t0.elapsed().as_nanos();
        (call_ns, drop_ns)
    });
}
