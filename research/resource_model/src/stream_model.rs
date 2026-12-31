//! Executable streaming live-storage, allocation-lifetime, cache-residency, and
//! scheduling resource model starting from exact `upigz 0.1.3`.
//!
//! Separates:
//!   - **Fixed costs**: binary/libc baseline, `Input::padded`, `LUT16_NIB` (32 KiB), `Carry` (32 KiB)
//!   - **Per-worker costs**: OS thread stacks (virtual 2 MiB vs touched resident pages), `sigaltstack`,
//!     glibc arena fragmentation, `Pass1Scratch` (`TokenDecoder` + `RingLinear` = 207,584 B),
//!     `phi` (`64 KiB`), `window` (`32 KiB`)
//!   - **Workload-dependent costs**: `TokenStream` (`lits` + `cmds` live bytes vs Vec doubling capacity
//!     vs touched 4 KiB pages), `outs` (`Vec<u8>` live bytes vs doubling capacity vs actual page
//!     residency), speculative overshoot on concatenated members
//!
//! Evaluates `S0_v013_baseline` and six candidate designs (`S1`..`S6`, including negative falsifier
//! `S6_neg_serial_replay`) across core + fresh-stress + streaming-stress workloads and `t = 1, 2, 4, 10, 20`.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;

use crate::model::{
    analyze_published_0_1_0, ResourceReport, DIST_ENOUGH, LIN_OUT_MARGIN, LIT_ENOUGH, REWIND_AT,
    WINDOW,
};
use crate::workloads;

pub const PAGE_4K: u64 = 4096;
pub const DEC_FIXED_BYTES: u64 = ((LIT_ENOUGH + DIST_ENOUGH) * 4) as u64; // 10,976 B
pub const RING_FIXED_BYTES: u64 = ((REWIND_AT + LIN_OUT_MARGIN) * 2) as u64; // 196,608 B
pub const P1_SCRATCH_BYTES: u64 = DEC_FIXED_BYTES + RING_FIXED_BYTES; // 207,584 B
pub const PHI_BYTES: u64 = (WINDOW * 2) as u64; // 65,536 B
pub const WIN_BYTES: u64 = WINDOW as u64; // 32,768 B
pub const DIRECT_BUF_BYTES: u64 = (WINDOW + 128 * 1024 + LIN_OUT_MARGIN) as u64; // 164,162 B
pub const DIRECT_SCRATCH_BYTES: u64 = DEC_FIXED_BYTES + DIRECT_BUF_BYTES; // 175,138 B
pub const LUT_BYTES: u64 = 32_768;

/// Typical resident stack + TLS + sigaltstack bytes per live Linux worker thread (~44 KiB resident
/// out of 2,052 KiB virtual reservation).
pub const THREAD_STACK_VIRT_BYTES: u64 = 2_052 * 1024 + 12 * 1024;
pub const THREAD_STACK_RES_BYTES: u64 = 44 * 1024;
/// Baseline binary + libc + dynamic linker resident footprint (measured on Linux x86_64).
pub const BASE_RUNTIME_RES_BYTES: u64 = 1_650 * 1024;
/// Typical glibc per-arena metadata/fragmentation overhead per active worker thread (~96 KiB).
pub const GLIBC_ARENA_PER_THREAD_BYTES: u64 = 96 * 1024;
/// Physical i9-10900K shared L3 cache size (20 MiB).
pub const I9_L3_BYTES: u64 = 20 * 1024 * 1024;
/// Research VM shared L3 cache size (38.5 MiB).
pub const VM_L3_BYTES: u64 = 38_500 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamStrategy {
    /// Exact upigz 0.1.3 streaming decoder (`src/decode/stream.rs`).
    S0V013Baseline,
    /// Pool splitting (`Pass1Scratch` worker-local, `phi` released at commit), fallible `out`
    /// replacement (`drop` + `try_alloc_zeroed(len + len/8)`), fallible `TokenStream`, 1-pass `alone()`.
    S1SplitFallible,
    /// `S1` + decoupled `out_cap = ceil(t/3) + 2`, `tok_cap = t + 1`, outlier `out` trim,
    /// single-scope thread pool shared across `find_chunks` + `pipeline`.
    S2DecoupledOutCap,
    /// `S2` + calling-thread direct striped head replay (`seq == written` into 160 KiB L2 buffer),
    /// enabling tighter `out_cap = ceil(t/4) + 1`, `tok_cap = t`, and Chunk-0 1-pass direct stream.
    S3StripedHeadTight,
    /// `S3` + lowering `SMALL_CHUNKS_FROM` from 10 to 4 (`256 KiB` chunks at `t >= 4` for single-member >= 6 MiB).
    S4AdaptiveChunk256k4t,
    /// `S4` + `128 KiB` chunks at `t >= 16` (`20T` L3-resident working set; tests extra handoff/finder trade-off).
    S5Chunk128kHiT,
    /// Negative falsifier: zero worker `out` buffers (`out_cap = 0`, all replay serial on calling thread).
    S6NegSerialReplay,
}

impl StreamStrategy {
    pub fn all() -> &'static [Self] {
        &[
            Self::S0V013Baseline,
            Self::S1SplitFallible,
            Self::S2DecoupledOutCap,
            Self::S3StripedHeadTight,
            Self::S4AdaptiveChunk256k4t,
            Self::S5Chunk128kHiT,
            Self::S6NegSerialReplay,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::S0V013Baseline => "S0_v013_baseline",
            Self::S1SplitFallible => "S1_split_fallible",
            Self::S2DecoupledOutCap => "S2_decoupled_out_cap",
            Self::S3StripedHeadTight => "S3_striped_head_tight",
            Self::S4AdaptiveChunk256k4t => "S4_adaptive_chunk_256k_4t",
            Self::S5Chunk128kHiT => "S5_chunk_128k_hi_t",
            Self::S6NegSerialReplay => "S6_neg_serial_replay",
        }
    }

    pub fn chunk_size_for(self, threads: usize, compressed_bytes: usize, is_single_member: bool) -> usize {
        const MIB: usize = 1 << 20;
        const KIB: usize = 1 << 10;
        const LONG: usize = 6 * MIB;
        if threads <= 1 || !is_single_member || compressed_bytes < LONG {
            return MIB;
        }
        match self {
            Self::S0V013Baseline
            | Self::S1SplitFallible
            | Self::S2DecoupledOutCap
            | Self::S3StripedHeadTight
            | Self::S6NegSerialReplay => {
                if threads >= 10 {
                    256 * KIB
                } else {
                    MIB
                }
            }
            Self::S4AdaptiveChunk256k4t => {
                if threads >= 4 {
                    256 * KIB
                } else {
                    MIB
                }
            }
            Self::S5Chunk128kHiT => {
                if threads >= 16 {
                    128 * KIB
                } else if threads >= 4 {
                    256 * KIB
                } else {
                    MIB
                }
            }
        }
    }

    pub fn pool_caps(self, threads: usize) -> (usize, usize, usize, usize) {
        // Returns (p1_cap, phi_cap, tok_cap, out_cap)
        let t = threads.max(1);
        let cap = t + 2;
        match self {
            Self::S0V013Baseline => (cap, cap, cap, cap),
            Self::S1SplitFallible => (t, t, cap, cap),
            Self::S2DecoupledOutCap => {
                let out_cap = (t.div_ceil(3) + 2).clamp(2, cap);
                (t, t, t + 1, out_cap)
            }
            Self::S3StripedHeadTight
            | Self::S4AdaptiveChunk256k4t
            | Self::S5Chunk128kHiT => {
                let out_cap = (t.div_ceil(4) + 1).clamp(1, t + 1);
                (t, t, t, out_cap)
            }
            Self::S6NegSerialReplay => (t, t, t + 1, 0),
        }
    }

    pub fn uses_head_striped_replay(self) -> bool {
        matches!(
            self,
            Self::S3StripedHeadTight
                | Self::S4AdaptiveChunk256k4t
                | Self::S5Chunk128kHiT
                | Self::S6NegSerialReplay
        )
    }

    pub fn uses_chunk0_direct(self) -> bool {
        matches!(
            self,
            Self::S3StripedHeadTight | Self::S4AdaptiveChunk256k4t | Self::S5Chunk128kHiT
        )
    }

    pub fn uses_single_scope(self) -> bool {
        !matches!(self, Self::S0V013Baseline | Self::S1SplitFallible)
    }

    pub fn uses_fallible_replace_out(self) -> bool {
        !matches!(self, Self::S0V013Baseline)
    }

    pub fn uses_direct_alone(self) -> bool {
        !matches!(self, Self::S0V013Baseline)
    }
}

fn page_ceil(bytes: u64) -> u64 {
    bytes.div_ceil(PAGE_4K) * PAGE_4K
}

/// Simulate Rust `Vec` power-of-2 growth capacity from 0 via `push()`.
fn vec_pow2_cap(len: u64, elem_size: u64) -> u64 {
    if len == 0 {
        return 0;
    }
    let min_elems = if elem_size == 1 { 8 } else { 4 };
    let cap_elems = len.max(min_elems).next_power_of_two();
    cap_elems * elem_size
}

/// Simulate `stream.rs` `Vec::resize(len, 0)` capacity growth across a sequence of chunk lengths
/// served by one pooled `out: Vec<u8>`.
fn simulate_out_buf_growth_v013(lens: &[u64]) -> (u64, u64, u64, u64) {
    // Returns (final_cap, peak_resident_bytes, realloc_count, stale_copy_bytes)
    let mut cap = 0u64;
    let mut cur_len = 0u64; // kept high-water len (`keep-out-len`)
    let mut peak_res = 0u64;
    let mut reallocs = 0u64;
    let mut stale_copy = 0u64;
    for &len in lens {
        if cur_len < len {
            if cap < len {
                if cap == 0 {
                    cap = len;
                } else {
                    stale_copy += cur_len;
                    cap = (cap * 2).max(len);
                    reallocs += 1;
                }
            }
            cur_len = len;
        }
        peak_res = peak_res.max(page_ceil(cur_len));
    }
    (cap, peak_res, reallocs, stale_copy)
}

/// Simulate fallible replacement growth (`drop` old before `try_alloc_zeroed(len + len/8)`)
/// plus optional outlier trim (`trim_above`).
fn simulate_out_buf_growth_replace(lens: &[u64], trim_above: Option<u64>) -> (u64, u64, u64, u64) {
    let mut cap = 0u64;
    let mut touched_hwm = 0u64;
    let mut peak_res = 0u64;
    let mut allocs = 0u64;
    let mut trims = 0u64;
    for &len in lens {
        if cap < len {
            cap = len.saturating_add(len >> 3);
            touched_hwm = len;
            allocs += 1;
        } else {
            touched_hwm = touched_hwm.max(len);
        }
        peak_res = peak_res.max(page_ceil(touched_hwm));
        if let Some(limit) = trim_above {
            if cap > limit {
                cap = 0;
                touched_hwm = 0;
                trims += 1;
            }
        }
    }
    (cap, peak_res, allocs, trims)
}

/// Exact component-by-component live storage & scheduling receipt for one
/// `(workload, threads, strategy)` cell.
#[derive(Clone, Debug)]
pub struct StreamResourceAccount {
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
    pub p1_cap: usize,
    pub phi_cap: usize,
    pub tok_cap: usize,
    pub out_cap: usize,

    // 1. Fixed costs (O(1) in threads)
    pub fixed_runtime_bytes: u64,
    pub fixed_input_bytes: u64,
    pub fixed_lut_carry_bytes: u64,
    pub fixed_total_bytes: u64,

    // 2. Per-worker costs (O(threads), independent of compression ratio)
    pub worker_threads_spawned_total: usize,
    pub worker_threads_peak_live: usize,
    pub worker_stack_virt_bytes: u64,
    pub worker_stack_res_bytes: u64,
    pub worker_arena_overhead_bytes: u64,
    pub worker_p1_scratch_bytes: u64,
    pub worker_phi_pool_bytes: u64,
    pub worker_window_pool_bytes: u64,
    pub worker_total_res_bytes: u64,

    // 3. Workload-dependent costs (scale with chunk_size, ratio, symbol density, pools)
    pub tok_lits_live_peak_bytes: u64,
    pub tok_cmds_live_peak_bytes: u64,
    pub tok_cap_hwm_bytes: u64,
    pub tok_res_peak_bytes: u64,
    pub out_live_peak_bytes: u64,
    pub out_cap_hwm_bytes: u64,
    pub out_res_peak_bytes: u64,
    pub workload_total_res_bytes: u64,

    // 4. Reconciled Totals & Virtual vs Resident Gap
    pub predicted_peak_virt_bytes: u64,
    pub predicted_peak_rss_bytes: u64,
    pub predicted_decoder_overhead_rss_bytes: u64,
    pub predicted_post_call_retained_rss_bytes: u64,

    // 5. Cache Residency, Traffic, Allocation & Scheduling Metrics
    pub l3_active_working_set_bytes: u64,
    pub i9_l3_spill_ratio: f64,
    pub vm_l3_spill_ratio: f64,
    pub total_stream_traffic_bytes: u64,
    pub out_realloc_count: u64,
    pub out_stale_copy_bytes: u64,
    pub head_replayed_chunks: u64,
    pub worker_replayed_chunks: u64,
    pub finder_scan_bytes: u64,
    pub finder_intervals: u64,
    pub total_symbols: u64,
    pub match_bytes: u64,
    pub handoff_chunks: u64,
    pub clone_syscalls: u64,
    pub sched_w_eff: f64,
    pub sched_worker_busy: f64,
    pub sched_writer_busy: f64,
    pub sched_stall_out_frac: f64,
    pub sched_stall_slot_frac: f64,
    pub sched_stall_handoff_frac: f64,
    pub per_chunk_json: String,
}

impl StreamResourceAccount {
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"workload\":\"{}\",\"pair\":\"{}\",\"split\":\"{}\",\"strategy\":\"{}\",",
                "\"threads\":{},\"chunk_size\":{},\"compressed_bytes\":{},\"decoded_bytes\":{},",
                "\"members\":{},\"chunks_kept\":{},",
                "\"p1_cap\":{},\"phi_cap\":{},\"tok_cap\":{},\"out_cap\":{},",
                "\"fixed_runtime_bytes\":{},\"fixed_input_bytes\":{},\"fixed_lut_carry_bytes\":{},\"fixed_total_bytes\":{},",
                "\"worker_threads_spawned_total\":{},\"worker_threads_peak_live\":{},",
                "\"worker_stack_virt_bytes\":{},\"worker_stack_res_bytes\":{},\"worker_arena_overhead_bytes\":{},",
                "\"worker_p1_scratch_bytes\":{},\"worker_phi_pool_bytes\":{},\"worker_window_pool_bytes\":{},\"worker_total_res_bytes\":{},",
                "\"tok_lits_live_peak_bytes\":{},\"tok_cmds_live_peak_bytes\":{},\"tok_cap_hwm_bytes\":{},\"tok_res_peak_bytes\":{},",
                "\"out_live_peak_bytes\":{},\"out_cap_hwm_bytes\":{},\"out_res_peak_bytes\":{},\"workload_total_res_bytes\":{},",
                "\"predicted_peak_virt_bytes\":{},\"predicted_peak_rss_bytes\":{},",
                "\"predicted_decoder_overhead_rss_bytes\":{},\"predicted_post_call_retained_rss_bytes\":{},",
                "\"l3_active_working_set_bytes\":{},\"i9_l3_spill_ratio\":{:.4},\"vm_l3_spill_ratio\":{:.4},",
                "\"total_stream_traffic_bytes\":{},\"out_realloc_count\":{},\"out_stale_copy_bytes\":{},",
                "\"head_replayed_chunks\":{},\"worker_replayed_chunks\":{},",
                "\"finder_scan_bytes\":{},\"finder_intervals\":{},\"total_symbols\":{},\"match_bytes\":{},",
                "\"handoff_chunks\":{},\"clone_syscalls\":{},",
                "\"sched_w_eff\":{:.4},\"sched_worker_busy\":{:.4},\"sched_writer_busy\":{:.4},",
                "\"sched_stall_out_frac\":{:.4},\"sched_stall_slot_frac\":{:.4},\"sched_stall_handoff_frac\":{:.4},",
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
            self.p1_cap,
            self.phi_cap,
            self.tok_cap,
            self.out_cap,
            self.fixed_runtime_bytes,
            self.fixed_input_bytes,
            self.fixed_lut_carry_bytes,
            self.fixed_total_bytes,
            self.worker_threads_spawned_total,
            self.worker_threads_peak_live,
            self.worker_stack_virt_bytes,
            self.worker_stack_res_bytes,
            self.worker_arena_overhead_bytes,
            self.worker_p1_scratch_bytes,
            self.worker_phi_pool_bytes,
            self.worker_window_pool_bytes,
            self.worker_total_res_bytes,
            self.tok_lits_live_peak_bytes,
            self.tok_cmds_live_peak_bytes,
            self.tok_cap_hwm_bytes,
            self.tok_res_peak_bytes,
            self.out_live_peak_bytes,
            self.out_cap_hwm_bytes,
            self.out_res_peak_bytes,
            self.workload_total_res_bytes,
            self.predicted_peak_virt_bytes,
            self.predicted_peak_rss_bytes,
            self.predicted_decoder_overhead_rss_bytes,
            self.predicted_post_call_retained_rss_bytes,
            self.l3_active_working_set_bytes,
            self.i9_l3_spill_ratio,
            self.vm_l3_spill_ratio,
            self.total_stream_traffic_bytes,
            self.out_realloc_count,
            self.out_stale_copy_bytes,
            self.head_replayed_chunks,
            self.worker_replayed_chunks,
            self.finder_scan_bytes,
            self.finder_intervals,
            self.total_symbols,
            self.match_bytes,
            self.handoff_chunks,
            self.clone_syscalls,
            self.sched_w_eff,
            self.sched_worker_busy,
            self.sched_writer_busy,
            self.sched_stall_out_frac,
            self.sched_stall_slot_frac,
            self.sched_stall_handoff_frac,
            self.per_chunk_json
        )
    }
}

#[derive(Clone, Debug)]
struct SimChunk {
    out_len: u64,
    lits_bytes: u64,
    cmds_bytes: u64,
    p1_work: f64,
    handoff_work: f64,
    replay_work: f64,
    direct_work: f64,
    write_work: f64,
}

struct SimSummary {
    w_eff: f64,
    worker_busy: f64,
    writer_busy: f64,
    stall_out_frac: f64,
    stall_slot_frac: f64,
    stall_handoff_frac: f64,
    peak_active_p1: usize,
    peak_live_phi: usize,
    peak_live_tok: usize,
    peak_live_out: usize,
    peak_live_win: usize,
    head_replayed: u64,
    worker_replayed: u64,
    out_slot_histories: Vec<Vec<u64>>,
    tok_slot_lits_histories: Vec<Vec<u64>>,
    tok_slot_cmds_histories: Vec<Vec<u64>>,
    peak_simultaneous_tok_live: (u64, u64), // (lits, cmds)
    peak_simultaneous_out_live: u64,
}

/// Exact discrete-event lifetime simulator for streaming pipelines (`S0`..`S6`), tracking both
/// schedule overlap (critical path, stalls) AND exact per-slot allocation lifecycles.
fn simulate_stream_lifetimes(
    chunks: &[SimChunk],
    threads: usize,
    strat: StreamStrategy,
    finder_work: f64,
    finder_intervals: usize,
) -> SimSummary {
    let n = chunks.len();
    let t = threads.max(1);
    let (p1_cap, phi_cap, tok_cap, out_cap) = strat.pool_caps(t);

    if n == 0 || t == 1 || (n == 1 && strat.uses_direct_alone()) {
        return SimSummary {
            w_eff: 1.0,
            worker_busy: 1.0,
            writer_busy: 0.0,
            stall_out_frac: 0.0,
            stall_slot_frac: 0.0,
            stall_handoff_frac: 0.0,
            peak_active_p1: 0,
            peak_live_phi: 0,
            peak_live_tok: 0,
            peak_live_out: 0,
            peak_live_win: 0,
            head_replayed: n as u64,
            worker_replayed: 0,
            out_slot_histories: Vec::new(),
            tok_slot_lits_histories: Vec::new(),
            tok_slot_cmds_histories: Vec::new(),
            peak_simultaneous_tok_live: (0, 0),
            peak_simultaneous_out_live: 0,
        };
    }

    if n == 1 {
        // S0 `alone()`: 1 Slot + 1 OutBuf
        let c = &chunks[0];
        return SimSummary {
            w_eff: 1.0,
            worker_busy: 1.0,
            writer_busy: c.write_work / (c.p1_work + c.handoff_work + c.replay_work + c.write_work).max(1.0),
            stall_out_frac: 0.0,
            stall_slot_frac: 0.0,
            stall_handoff_frac: 0.0,
            peak_active_p1: 1,
            peak_live_phi: 1,
            peak_live_tok: 1,
            peak_live_out: 1,
            peak_live_win: 1,
            head_replayed: 0,
            worker_replayed: 1,
            out_slot_histories: vec![vec![c.out_len]],
            tok_slot_lits_histories: vec![vec![c.lits_bytes]],
            tok_slot_cmds_histories: vec![vec![c.cmds_bytes]],
            peak_simultaneous_tok_live: (c.lits_bytes, c.cmds_bytes),
            peak_simultaneous_out_live: c.out_len,
        };
    }

    let finder_workers = if finder_intervals > 1 {
        t.min(finder_intervals - 1).max(1)
    } else {
        1
    };
    let finder_bar = finder_work / finder_workers as f64;

    let mut now = 0.0f64;
    let mut free_tok_ids: Vec<usize> = (0..tok_cap).rev().collect();
    let mut free_out_ids: Vec<usize> = (0..out_cap).rev().collect();
    let mut out_histories: Vec<Vec<u64>> = vec![Vec::new(); out_cap];
    let mut tok_lits_histories: Vec<Vec<u64>> = vec![Vec::new(); tok_cap];
    let mut tok_cmds_histories: Vec<Vec<u64>> = vec![Vec::new(); tok_cap];

    let mut next_start = 0usize;
    let mut committed = 0usize;
    let mut written = 0usize;

    // Track per-chunk assigned tok_id and out_id
    let mut chunk_tok_id: Vec<Option<usize>> = vec![None; n];
    let mut chunk_out_id: Vec<Option<usize>> = vec![None; n];
    let mut start_done = vec![false; n];
    let mut replay_q: VecDeque<usize> = VecDeque::new();
    let mut ready = vec![false; n];

    // Active worker jobs: (finish, is_replay, seq)
    let mut workers: Vec<(f64, bool, usize)> = Vec::new();
    // Calling thread job: Option<(finish, is_head_replay_or_ch0, seq)>
    let mut caller: Option<(f64, bool, usize)> = None;

    let mut w_busy_t = 0.0f64;
    let mut wr_busy_t = 0.0f64;
    let mut stall_out = 0.0f64;
    let mut stall_slot = 0.0f64;
    let mut stall_handoff = 0.0f64;

    let mut peak_active_p1 = 0usize;
    let mut peak_live_phi = 0usize;
    let mut peak_live_tok = 0usize;
    let mut peak_live_out = 0usize;
    let mut peak_live_win = 0usize;
    let mut cur_live_phi = 0usize;
    let mut cur_live_win = 0usize;
    let mut head_replayed = 0u64;
    let mut worker_replayed = 0u64;
    let mut peak_tok_live = (0u64, 0u64);
    let mut peak_out_live = 0u64;

    // If Chunk-0 direct streaming is enabled, calling thread immediately decodes chunk 0 directly
    if strat.uses_chunk0_direct() {
        next_start = 1;
        committed = 1;
        let dur = chunks[0].direct_work + chunks[0].write_work;
        caller = Some((dur, true, 0));
        wr_busy_t += dur;
        head_replayed += 1;
    }

    let head_enabled = strat.uses_head_striped_replay();
    let max_workers = t.min(tok_cap.max(1));

    loop {
        // 1. Drain commits in order (only once chunk 0 is done if chunk0_direct)
        let can_drain_from = if strat.uses_chunk0_direct() && written == 0 {
            false
        } else {
            true
        };
        if can_drain_from {
            while committed < n && start_done[committed] {
                now += chunks[committed].handoff_work;
                if !matches!(strat, StreamStrategy::S0V013Baseline) {
                    cur_live_phi = cur_live_phi.saturating_sub(1);
                }
                cur_live_win += 1;
                peak_live_win = peak_live_win.max(cur_live_win);
                replay_q.push_back(committed);
                committed += 1;
            }
        }

        // 2. Calling thread dispatch: write ready[written], OR head-replay front if seq == written
        if caller.is_none() && written < n {
            if ready[written] {
                let dur = chunks[written].write_work;
                caller = Some((now + dur, false, written));
                wr_busy_t += dur;
            } else if head_enabled && replay_q.front() == Some(&written) {
                let seq = replay_q.pop_front().unwrap();
                let dur = chunks[seq].replay_work * 1.05 + chunks[seq].write_work;
                caller = Some((now + dur, true, seq));
                wr_busy_t += dur;
                head_replayed += 1;
            }
        }

        // 3. Worker dispatch: Replay > Start (exact stream.rs priority)
        while workers.len() < max_workers {
            // Replay if out_cap > 0 and front seq < written + out_cap (and not currently reserved for head-only)
            let can_worker_replay = out_cap > 0
                && !free_out_ids.is_empty()
                && replay_q
                    .front()
                    .is_some_and(|&sq| sq < written + out_cap);
            if can_worker_replay {
                let seq = replay_q.pop_front().unwrap();
                let oid = free_out_ids.pop().unwrap();
                chunk_out_id[seq] = Some(oid);
                out_histories[oid].push(chunks[seq].out_len);
                let dur = chunks[seq].replay_work;
                workers.push((now + dur, true, seq));
                w_busy_t += dur;
                worker_replayed += 1;
                continue;
            }
            if next_start < n && !free_tok_ids.is_empty() {
                let seq = next_start;
                next_start += 1;
                let tid = free_tok_ids.pop().unwrap();
                chunk_tok_id[seq] = Some(tid);
                tok_lits_histories[tid].push(chunks[seq].lits_bytes);
                tok_cmds_histories[tid].push(chunks[seq].cmds_bytes);
                cur_live_phi += 1;
                peak_live_phi = peak_live_phi.max(cur_live_phi);
                let dur = chunks[seq].p1_work;
                workers.push((now + dur, false, seq));
                w_busy_t += dur;
                continue;
            }
            break;
        }

        // Record instantaneous peaks
        let active_p1 = workers.iter().filter(|w| !w.1).count();
        peak_active_p1 = peak_active_p1.max(active_p1.min(p1_cap));
        let live_tok_cnt = tok_cap - free_tok_ids.len();
        let live_out_cnt = out_cap - free_out_ids.len();
        peak_live_tok = peak_live_tok.max(live_tok_cnt);
        peak_live_out = peak_live_out.max(live_out_cnt);
        let (mut l_sum, mut c_sum) = (0u64, 0u64);
        let mut o_sum = 0u64;
        for seq in 0..n {
            if chunk_tok_id[seq].is_some() {
                l_sum += chunks[seq].lits_bytes;
                c_sum += chunks[seq].cmds_bytes;
            }
            if chunk_out_id[seq].is_some() {
                o_sum += chunks[seq].out_len;
            }
        }
        if l_sum + c_sum > peak_tok_live.0 + peak_tok_live.1 {
            peak_tok_live = (l_sum, c_sum);
        }
        peak_out_live = peak_out_live.max(o_sum);

        if written == n && workers.is_empty() && caller.is_none() {
            break;
        }

        let mut next_t = f64::INFINITY;
        for &(ft, _, _) in &workers {
            if ft < next_t {
                next_t = ft;
            }
        }
        if let Some((ft, _, _)) = caller {
            if ft < next_t {
                next_t = ft;
            }
        }
        assert!(next_t.is_finite(), "stream scheduler deadlock for {} t={t}", strat.name());
        let dt = (next_t - now).max(0.0);
        let idle = max_workers.saturating_sub(workers.len());
        if idle > 0 && dt > 0.0 {
            let area = idle as f64 * dt;
            if !replay_q.is_empty() && free_out_ids.is_empty() {
                stall_out += area;
            } else if next_start < n && free_tok_ids.is_empty() {
                stall_slot += area;
            } else {
                stall_handoff += area;
            }
        }
        now = next_t;

        // Complete workers
        let mut i = 0;
        while i < workers.len() {
            if workers[i].0 <= now + 1e-12 {
                let (_, is_rep, seq) = workers.swap_remove(i);
                if is_rep {
                    if let Some(tid) = chunk_tok_id[seq].take() {
                        free_tok_ids.push(tid);
                    }
                    if matches!(strat, StreamStrategy::S0V013Baseline) {
                        cur_live_phi = cur_live_phi.saturating_sub(1);
                    }
                    cur_live_win = cur_live_win.saturating_sub(1);
                    ready[seq] = true;
                } else {
                    start_done[seq] = true;
                }
            } else {
                i += 1;
            }
        }

        // Complete caller
        if let Some((ft, is_head, seq)) = caller {
            if ft <= now + 1e-12 {
                caller = None;
                if is_head {
                    if let Some(tid) = chunk_tok_id[seq].take() {
                        free_tok_ids.push(tid);
                    }
                    if seq > 0 || !strat.uses_chunk0_direct() {
                        cur_live_win = cur_live_win.saturating_sub(1);
                    }
                } else if let Some(oid) = chunk_out_id[seq].take() {
                    free_out_ids.push(oid);
                }
                debug_assert_eq!(seq, written);
                written += 1;
            }
        }
    }

    let total_handoff: f64 = chunks
        .iter()
        .skip(usize::from(strat.uses_chunk0_direct()))
        .map(|c| c.handoff_work)
        .sum();
    let total_work = finder_work + w_busy_t + total_handoff + wr_busy_t;
    let total_makespan = (finder_bar + now).max(1e-9);
    let total_worker_slots_time = (max_workers as f64 * now).max(1e-9);

    SimSummary {
        w_eff: total_work / total_makespan,
        worker_busy: w_busy_t / total_worker_slots_time,
        writer_busy: wr_busy_t / now.max(1e-9),
        stall_out_frac: stall_out / total_worker_slots_time,
        stall_slot_frac: stall_slot / total_worker_slots_time,
        stall_handoff_frac: stall_handoff / total_worker_slots_time,
        peak_active_p1: peak_active_p1.min(p1_cap),
        peak_live_phi: peak_live_phi.min(phi_cap),
        peak_live_tok,
        peak_live_out,
        peak_live_win,
        head_replayed,
        worker_replayed,
        out_slot_histories: out_histories,
        tok_slot_lits_histories: tok_lits_histories,
        tok_slot_cmds_histories: tok_cmds_histories,
        peak_simultaneous_tok_live: peak_tok_live,
        peak_simultaneous_out_live: peak_out_live,
    }
}

/// Compute exact streaming resource & live-memory account for one `(workload, threads, strategy)`.
pub fn account_stream_strategy(
    name: &str,
    pair: &str,
    split: &'static str,
    rep: &ResourceReport,
    strat: StreamStrategy,
) -> StreamResourceAccount {
    let t = rep.threads.max(1);
    let (p1_cap, phi_cap, tok_cap, out_cap) = strat.pool_caps(t);

    // Group chunks by stretch_id so concatenated multi-member files simulate each stretch's
    // pipeline/alone execution independently while sharing persistent `Scratch` pools.
    let mut stretches: Vec<(usize, Vec<SimChunk>)> = Vec::new();
    let mut cur_stretch_id = u64::MAX;
    for c in &rep.chunks {
        let lits = c.literals;
        let cmds_bytes = c.cmds_count * 4;
        let syms = (c.literals + c.matches + c.blocks_dyn) as f64;
        let out_f = c.out_len as f64;
        let sc = SimChunk {
            out_len: c.out_len,
            lits_bytes: lits,
            cmds_bytes,
            p1_work: syms * 24.0 + out_f * 2.0 + 32_768.0,
            handoff_work: 65_536.0,
            replay_work: (c.cmds_count as f64) * 10.0 + out_f * 1.4,
            direct_work: syms * 20.0 + out_f * 1.2,
            write_work: out_f * 0.05,
        };
        if c.stretch_id != cur_stretch_id {
            cur_stretch_id = c.stretch_id;
            stretches.push((c.stretch_found_chunks.max(1), vec![sc]));
        } else {
            stretches.last_mut().unwrap().1.push(sc);
        }
    }

    let finder_work_total =
        (rep.finder_dyn_scan_bytes + rep.finder_stored_scan_bytes) as f64 * 12.0;
    let n_stretches = stretches.len().max(1);
    let mut agg_out_histories: Vec<Vec<u64>> = vec![Vec::new(); out_cap.max(1)];
    let mut agg_tok_lits_histories: Vec<Vec<u64>> = vec![Vec::new(); tok_cap.max(1)];
    let mut agg_tok_cmds_histories: Vec<Vec<u64>> = vec![Vec::new(); tok_cap.max(1)];
    let mut peak_active_p1 = 0usize;
    let mut peak_live_phi = 0usize;
    let mut peak_live_win = 0usize;
    let mut peak_tok_live = (0u64, 0u64);
    let mut peak_out_live = 0u64;
    let mut head_replayed = 0u64;
    let mut worker_replayed = 0u64;
    let mut entered_any_par = false;
    let mut total_clones = 0u64;
    let mut weighted_weff_num = 0.0f64;
    let mut weighted_weff_den = 0.0f64;
    let mut weighted_wbusy_num = 0.0f64;
    let mut weighted_wrbusy_num = 0.0f64;
    let mut weighted_st_out_num = 0.0f64;
    let mut weighted_st_slot_num = 0.0f64;
    let mut weighted_st_ho_num = 0.0f64;

    for (found_chunks, schunks) in &stretches {
        let stretch_bytes: f64 = schunks.iter().map(|c| c.out_len as f64).sum::<f64>().max(1.0);
        // When `found_chunks > 1` (e.g. Member 0 of a concatenated file where `Horizon` scanned past
        // member end), `pipeline()` IS entered even if only 1 chunk is kept, and up to
        // `min(found_chunks - 1, tok_cap - 1)` workers speculatively run Pass 1 on later starts!
        let mut effective_chunks = schunks.clone();
        let spec_extra = if t > 1 && *found_chunks > schunks.len() && schunks.len() == 1 {
            (*found_chunks - 1).min(t.min(tok_cap).saturating_sub(1))
        } else {
            0
        };
        if *found_chunks > 1 && t > 1 {
            entered_any_par = true;
            let worker_live = t.min(tok_cap.max(1));
            if strat.uses_single_scope() {
                total_clones += worker_live as u64;
            } else {
                let f_t = t.min(found_chunks.saturating_sub(1));
                total_clones += (f_t + worker_live) as u64;
            }
        }
        // Account for speculative Pass-1 TokenStream allocations on discarded starts
        if spec_extra > 0 {
            let ref_c = &schunks[0];
            for k in 0..spec_extra {
                let tid = (k + 1) % agg_tok_lits_histories.len();
                agg_tok_lits_histories[tid].push(ref_c.lits_bytes);
                agg_tok_cmds_histories[tid].push(ref_c.cmds_bytes);
            }
            peak_active_p1 = peak_active_p1.max((1 + spec_extra).min(p1_cap));
            peak_live_phi = peak_live_phi.max((1 + spec_extra).min(phi_cap));
            peak_tok_live.0 = peak_tok_live.0.max(ref_c.lits_bytes * (1 + spec_extra) as u64);
            peak_tok_live.1 = peak_tok_live.1.max(ref_c.cmds_bytes * (1 + spec_extra) as u64);
        }
        if schunks.len() == 1 && *found_chunks > 1 && t > 1 && matches!(strat, StreamStrategy::S0V013Baseline) {
            // In S0, entering pipeline() pre-allocates `cap` slots even if only 1 chunk is kept
            peak_active_p1 = peak_active_p1.max(p1_cap);
            peak_live_phi = peak_live_phi.max(phi_cap);
        }
        let _ = &mut effective_chunks;
        let sim = simulate_stream_lifetimes(
            schunks,
            t,
            strat,
            finder_work_total / n_stretches as f64,
            *found_chunks,
        );
        peak_active_p1 = peak_active_p1.max(sim.peak_active_p1);
        peak_live_phi = peak_live_phi.max(sim.peak_live_phi);
        peak_live_win = peak_live_win.max(sim.peak_live_win);
        if sim.peak_simultaneous_tok_live.0 + sim.peak_simultaneous_tok_live.1
            > peak_tok_live.0 + peak_tok_live.1
        {
            peak_tok_live = sim.peak_simultaneous_tok_live;
        }
        peak_out_live = peak_out_live.max(sim.peak_simultaneous_out_live);
        head_replayed += sim.head_replayed;
        worker_replayed += sim.worker_replayed;
        for (i, h) in sim.out_slot_histories.into_iter().enumerate() {
            if i < agg_out_histories.len() {
                agg_out_histories[i].extend(h);
            }
        }
        for (i, h) in sim.tok_slot_lits_histories.into_iter().enumerate() {
            if i < agg_tok_lits_histories.len() {
                agg_tok_lits_histories[i].extend(h);
            }
        }
        for (i, h) in sim.tok_slot_cmds_histories.into_iter().enumerate() {
            if i < agg_tok_cmds_histories.len() {
                agg_tok_cmds_histories[i].extend(h);
            }
        }
        weighted_weff_num += sim.w_eff * stretch_bytes;
        weighted_wbusy_num += sim.worker_busy * stretch_bytes;
        weighted_wrbusy_num += sim.writer_busy * stretch_bytes;
        weighted_st_out_num += sim.stall_out_frac * stretch_bytes;
        weighted_st_slot_num += sim.stall_slot_frac * stretch_bytes;
        weighted_st_ho_num += sim.stall_handoff_frac * stretch_bytes;
        weighted_weff_den += stretch_bytes;
    }

    let sim_w_eff = weighted_weff_num / weighted_weff_den.max(1.0);
    let sim_worker_busy = weighted_wbusy_num / weighted_weff_den.max(1.0);
    let sim_writer_busy = weighted_wrbusy_num / weighted_weff_den.max(1.0);
    let sim_stall_out_frac = weighted_st_out_num / weighted_weff_den.max(1.0);
    let sim_stall_slot_frac = weighted_st_slot_num / weighted_weff_den.max(1.0);
    let sim_stall_handoff_frac = weighted_st_ho_num / weighted_weff_den.max(1.0);

    // 1. Fixed costs
    let fixed_runtime = BASE_RUNTIME_RES_BYTES;
    let fixed_input = page_ceil(rep.compressed_bytes + 16);
    let fixed_lut_carry = if t == 1 {
        page_ceil(DIRECT_SCRATCH_BYTES)
    } else if !entered_any_par && strat.uses_direct_alone() {
        page_ceil(LUT_BYTES + WIN_BYTES + DIRECT_SCRATCH_BYTES)
    } else {
        let extra = if strat.uses_head_striped_replay() || strat.uses_direct_alone() {
            DIRECT_SCRATCH_BYTES
        } else {
            0
        };
        page_ceil(LUT_BYTES + WIN_BYTES + extra)
    };
    let fixed_total = fixed_runtime + fixed_input + fixed_lut_carry;

    // 2. Per-worker costs
    let entered_par = entered_any_par;
    let worker_peak_live = if entered_par { t.min(tok_cap.max(1)) } else { 0 };
    let clone_syscalls = total_clones;
    let stack_virt = worker_peak_live as u64 * THREAD_STACK_VIRT_BYTES;
    let stack_res = worker_peak_live as u64 * THREAD_STACK_RES_BYTES;
    let arena_res = worker_peak_live as u64 * GLIBC_ARENA_PER_THREAD_BYTES;

    let p1_alloc_cnt = if matches!(strat, StreamStrategy::S0V013Baseline) {
        if entered_par { p1_cap } else if t > 1 { 1 } else { 0 }
    } else {
        peak_active_p1
    };
    let phi_alloc_cnt = if matches!(strat, StreamStrategy::S0V013Baseline) {
        if entered_par { phi_cap } else if t > 1 { 1 } else { 0 }
    } else {
        peak_live_phi
    };
    let win_alloc_cnt = if entered_par {
        peak_live_win.max(1)
    } else if t > 1 && !strat.uses_direct_alone() {
        1
    } else {
        0
    };

    let worker_p1 = p1_alloc_cnt as u64 * page_ceil(P1_SCRATCH_BYTES);
    let worker_phi = phi_alloc_cnt as u64 * page_ceil(PHI_BYTES);
    let worker_win = win_alloc_cnt as u64 * page_ceil(WIN_BYTES);
    let worker_total = stack_res + arena_res + worker_p1 + worker_phi + worker_win;

    // 3. Workload-dependent costs: TokenStream + outs
    let mut tok_cap_hwm = 0u64;
    let mut tok_res_peak = 0u64;
    for (lh, ch) in agg_tok_lits_histories
        .iter()
        .zip(agg_tok_cmds_histories.iter())
    {
        let max_l = lh.iter().copied().max().unwrap_or(0);
        let max_c = ch.iter().copied().max().unwrap_or(0);
        let cap_l = vec_pow2_cap(max_l, 1);
        let cap_c = vec_pow2_cap(max_c / 4, 4);
        tok_cap_hwm += cap_l + cap_c;
        tok_res_peak += page_ceil(max_l) + page_ceil(max_c);
    }

    // Outlier trim threshold for S2..S5: 3x median chunk out_len (floored at 4 MiB)
    let mut sorted_lens: Vec<u64> = rep.chunks.iter().map(|c| c.out_len).collect();
    sorted_lens.sort_unstable();
    let median_out = sorted_lens.get(sorted_lens.len() / 2).copied().unwrap_or(0);
    let trim_limit = if matches!(
        strat,
        StreamStrategy::S2DecoupledOutCap
            | StreamStrategy::S3StripedHeadTight
            | StreamStrategy::S4AdaptiveChunk256k4t
            | StreamStrategy::S5Chunk128kHiT
    ) {
        Some((median_out.saturating_mul(3)).max(4 << 20))
    } else {
        None
    };

    let mut out_cap_hwm = 0u64;
    let mut out_res_peak = 0u64;
    let mut out_reallocs = 0u64;
    let mut out_stale_copy = 0u64;
    for hist in &agg_out_histories {
        if hist.is_empty() {
            continue;
        }
        if strat.uses_fallible_replace_out() {
            let (cap, res, allocs, _trims) = simulate_out_buf_growth_replace(hist, trim_limit);
            out_cap_hwm += cap;
            out_res_peak += res;
            out_reallocs += allocs.saturating_sub(1);
        } else {
            let (cap, res, reallocs, stale) = simulate_out_buf_growth_v013(hist);
            out_cap_hwm += cap;
            out_res_peak += res;
            out_reallocs += reallocs;
            out_stale_copy += stale;
        }
    }
    let workload_total = tok_res_peak + out_res_peak;

    let predicted_peak_rss = fixed_total + worker_total + workload_total;
    let predicted_peak_virt =
        fixed_total + stack_virt + arena_res + worker_p1 + worker_phi + worker_win + tok_cap_hwm + out_cap_hwm;
    let decoder_overhead_rss = predicted_peak_rss.saturating_sub(fixed_runtime + fixed_input);
    let retained_rss = fixed_total + arena_res + worker_p1 + worker_phi + worker_win + tok_res_peak + out_res_peak;

    let l3_ws = worker_p1
        + worker_phi
        + worker_win
        + peak_tok_live.0
        + peak_tok_live.1
        + peak_out_live;

    let handoff_chunks = if t == 1 || (!entered_any_par && strat.uses_direct_alone()) {
        0
    } else if strat.uses_chunk0_direct() {
        rep.chunks_kept.saturating_sub(stretches.len() as u64)
    } else {
        rep.chunks_kept
    };

    let ch0_saved = if t > 1 && entered_any_par && strat.uses_chunk0_direct() {
        rep.chunk0_out_bytes * 2
    } else if t > 1 && !entered_any_par && strat.uses_direct_alone() {
        rep.decoded_bytes * 2
    } else {
        0
    };
    let traffic = rep
        .stream_physical_traffic
        .saturating_sub(ch0_saved)
        .saturating_add(out_stale_copy * 2);

    let chunks_json: Vec<String> = rep
        .chunks
        .iter()
        .map(|c| {
            format!(
                "{{\"seq\":{},\"stretch\":{},\"comp\":{},\"out\":{},\"lits\":{},\"cmds\":{},\"syms\":{}}}",
                c.seq,
                c.stretch_id,
                c.comp_bytes,
                c.out_len,
                c.literals,
                c.cmds_count * 4,
                c.literals + c.matches + c.blocks_dyn
            )
        })
        .collect();

    StreamResourceAccount {
        workload: name.to_string(),
        pair: pair.to_string(),
        split,
        strategy: strat.name(),
        threads: t,
        chunk_size: rep.chunk_size,
        compressed_bytes: rep.compressed_bytes,
        decoded_bytes: rep.decoded_bytes,
        members: rep.members,
        chunks_kept: rep.chunks_kept,
        p1_cap,
        phi_cap,
        tok_cap,
        out_cap,
        fixed_runtime_bytes: fixed_runtime,
        fixed_input_bytes: fixed_input,
        fixed_lut_carry_bytes: fixed_lut_carry,
        fixed_total_bytes: fixed_total,
        worker_threads_spawned_total: clone_syscalls as usize,
        worker_threads_peak_live: worker_peak_live,
        worker_stack_virt_bytes: stack_virt,
        worker_stack_res_bytes: stack_res,
        worker_arena_overhead_bytes: arena_res,
        worker_p1_scratch_bytes: worker_p1,
        worker_phi_pool_bytes: worker_phi,
        worker_window_pool_bytes: worker_win,
        worker_total_res_bytes: worker_total,
        tok_lits_live_peak_bytes: peak_tok_live.0,
        tok_cmds_live_peak_bytes: peak_tok_live.1,
        tok_cap_hwm_bytes: tok_cap_hwm,
        tok_res_peak_bytes: tok_res_peak,
        out_live_peak_bytes: peak_out_live,
        out_cap_hwm_bytes: out_cap_hwm,
        out_res_peak_bytes: out_res_peak,
        workload_total_res_bytes: workload_total,
        predicted_peak_virt_bytes: predicted_peak_virt,
        predicted_peak_rss_bytes: predicted_peak_rss,
        predicted_decoder_overhead_rss_bytes: decoder_overhead_rss,
        predicted_post_call_retained_rss_bytes: retained_rss,
        l3_active_working_set_bytes: l3_ws,
        i9_l3_spill_ratio: l3_ws as f64 / I9_L3_BYTES as f64,
        vm_l3_spill_ratio: l3_ws as f64 / VM_L3_BYTES as f64,
        total_stream_traffic_bytes: traffic,
        out_realloc_count: out_reallocs,
        out_stale_copy_bytes: out_stale_copy,
        head_replayed_chunks: head_replayed,
        worker_replayed_chunks: worker_replayed,
        finder_scan_bytes: rep.finder_dyn_scan_bytes + rep.finder_stored_scan_bytes,
        finder_intervals: rep.intervals,
        total_symbols: rep.literals + rep.matches + rep.blocks_dyn + rep.blocks_fix,
        match_bytes: rep.match_bytes,
        handoff_chunks,
        clone_syscalls,
        sched_w_eff: sim_w_eff,
        sched_worker_busy: sim_worker_busy,
        sched_writer_busy: sim_writer_busy,
        sched_stall_out_frac: sim_stall_out_frac,
        sched_stall_slot_frac: sim_stall_slot_frac,
        sched_stall_handoff_frac: sim_stall_handoff_frac,
        per_chunk_json: chunks_json.join(","),
    }
}

/// Run the full streaming resource model across representative workloads + all streaming stress
/// workloads at `t in {1, 2, 4, 10, 20}` for all strategies `S0..S6`.
pub fn cmd_analyze_stream(cache_dir: &Path, json_out: Option<&Path>) {
    println!("=== Static Storage-Effect Witnesses (14/14) ===");
    for w in crate::storage_effects::run_all_static_witnesses() {
        println!(
            "  [{}] {}: {}",
            if w.passed { "PASS" } else { "FAIL" },
            w.name,
            w.detail
        );
        assert!(w.passed, "static witness failed: {}", w.name);
    }

    // Collect workloads: 6 core train + 6 core heldout + 4 fresh stress + 6 stream stress
    let mut all_entries: Vec<(String, String, &'static str, std::path::PathBuf)> = Vec::new();
    let train_names = [
        "wd_like_64m",
        "silesia_like_64m",
        "long_match_32m",
        "short_match_32m",
        "single_chunk_4m",
        "stored_mixed_16m",
    ];
    for spec in workloads::all_workloads() {
        let p = workloads::ensure_workload(cache_dir, &spec);
        let split = if train_names.contains(&spec.name) {
            "train"
        } else {
            "heldout"
        };
        all_entries.push((spec.name.to_string(), spec.pair.to_string(), split, p));
    }
    for spec in workloads::fresh_stress_workloads() {
        let p = workloads::ensure_fresh_workload(cache_dir, &spec);
        all_entries.push((spec.name.to_string(), spec.pair.to_string(), "heldout_fresh", p));
    }
    for spec in workloads::stream_stress_workloads() {
        let p = workloads::ensure_fresh_workload(cache_dir, &spec);
        all_entries.push((spec.name.to_string(), spec.pair.to_string(), "heldout_stream", p));
    }

    println!("\n=== Executable 0.1.3 Streaming Live-Storage Model (S0..S6) ===");
    let mut json_rows = Vec::new();

    for (name, pair, split, gz_path) in &all_entries {
        let gz = fs::read(gz_path).expect("read gz");
        // Determine whether input is a single member once (via 1T model)
        let (rep_1m_1t, _) = analyze_published_0_1_0(&gz, 1, None, false).expect("model 1t");
        let is_single_member = rep_1m_1t.members == 1;

        // Precompute exact chunk decompositions for 1 MiB, 256 KiB, and 128 KiB (reused across thread counts!)
        let mut cache_by_chunk: std::collections::BTreeMap<usize, ResourceReport> =
            std::collections::BTreeMap::new();
        cache_by_chunk.insert(1 << 20, rep_1m_1t);
        if is_single_member && gz.len() >= (6 << 20) {
            let (r256, _) =
                analyze_published_0_1_0(&gz, 10, Some(256 << 10), false).expect("model 256k");
            cache_by_chunk.insert(256 << 10, r256);
            let (r128, _) =
                analyze_published_0_1_0(&gz, 20, Some(128 << 10), false).expect("model 128k");
            cache_by_chunk.insert(128 << 10, r128);
        }

        for &threads in &[1usize, 2, 4, 10, 20] {
            for &strat in StreamStrategy::all() {
                let cs = strat.chunk_size_for(threads, gz.len(), is_single_member);
                let base_rep = cache_by_chunk
                    .get(&cs)
                    .unwrap_or_else(|| cache_by_chunk.get(&(1 << 20)).unwrap());
                let mut rep = base_rep.clone();
                rep.threads = threads;
                rep.cap = threads + 2;
                let acc = account_stream_strategy(name, pair, split, &rep, strat);
                if matches!(threads, 4 | 10 | 20)
                    && matches!(
                        name.as_str(),
                        "wd_like_256m"
                            | "silesia_like_128m"
                            | "high_ratio_128m"
                            | "concat_16x_wd64m"
                            | "stored_32m"
                    )
                {
                    println!(
                        "{name:18} t={threads:2} | {:24} | cs={:4}K | rss={:5.1}M (ovh={:4.1}M: p1={:3.1} tok={:4.1} out={:4.1}) | L3={:4.1}M ({:.2}x) | wEff={:4.1} stOut={:.2}",
                        acc.strategy,
                        acc.chunk_size / 1024,
                        acc.predicted_peak_rss_bytes as f64 / 1048576.0,
                        acc.predicted_decoder_overhead_rss_bytes as f64 / 1048576.0,
                        (acc.worker_p1_scratch_bytes + acc.worker_phi_pool_bytes) as f64 / 1048576.0,
                        acc.tok_res_peak_bytes as f64 / 1048576.0,
                        acc.out_res_peak_bytes as f64 / 1048576.0,
                        acc.l3_active_working_set_bytes as f64 / 1048576.0,
                        acc.i9_l3_spill_ratio,
                        acc.sched_w_eff,
                        acc.sched_stall_out_frac,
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
        fs::write(p, format!("[\n{}\n]\n", json_rows.join(",\n")))
            .expect("write stream model json");
        println!("\nWrote streaming resource model receipt to {}", p.display());
    }
}

/// Read Linux `/proc/self/status` memory counters in KiB for exact RSS/residency reconciliation.
pub fn read_proc_status_kib() -> std::collections::BTreeMap<String, u64> {
    let mut map = std::collections::BTreeMap::new();
    if let Ok(text) = fs::read_to_string("/proc/self/status") {
        for line in text.lines() {
            for key in ["VmPeak", "VmSize", "VmHWM", "VmRSS", "RssAnon", "RssFile", "VmData", "VmStk"] {
                if let Some(rest) = line.strip_prefix(&format!("{key}:")) {
                    if let Some(tok) = rest.split_whitespace().next() {
                        if let Ok(v) = tok.parse::<u64>() {
                            map.insert(key.to_string(), v);
                        }
                    }
                }
            }
        }
    }
    map
}
