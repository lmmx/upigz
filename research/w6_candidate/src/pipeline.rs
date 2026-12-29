//! Wave 6 High-Thread Streaming Pipeline (`#![forbid(unsafe_code)]`).
//!
//! Composes and isolates:
//! - `W6-M1`: exact L2-resident 192 KiB `RingLinear` (`98_304 u16`, stride `65_214`).
//! - `W6-M2`: split `worker_cv` / `writer_cv` with targeted `notify_one()`, worker capping,
//!   and single fused `std::thread::scope` per member covering Finder + Pass 1/Commit/Replay/Write.
//! - `W6-M2c`: persistent epoch-based worker pool inside `W6StreamScratch` (isolated ablation).
//! - `W6-M4`: exact 5-byte/u64 SWAR stored-block detector + parallel member-header scan.
//! - `W6-M5`: zero-copy `DirectDecoder` (`L4 192 KiB` ring) on calling thread `worker #0` for Chunk 0
//!   streaming straight to `sink` (no `tail_buf`, no tokens, no replay, no `WriteJob` copy).
//! - `W6-M6a`: same-worker Pass-1 -> Pass-2 L2 affinity handoff.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use crate::fast_tables::Err;
use crate::swar_finder::{
    find_block_swar, find_chunks_swar, find_chunks_swar_after, scan_member_header_range,
};
use crate::tokens::{
    advance_window, replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RfSlabs,
    RingLinear, TokenDecoder, TokenStream, WINDOW,
};
use upigz_integration_candidate::fast_bce::Decoder as HeaderDecoder;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_w5_candidate::lowthread::direct_1t::{DirectDecoder, DirectOutcome, ROLL_CAP};
use upigz_w5_candidate::repairs::repaired_finder::{
    find_chunks_repaired, find_chunks_repaired_after, global_lut16_nib, ChunkPlan, FinderConfig,
};
use upigz_w5_candidate::repairs::repaired_gzip::{
    parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhiMode {
    None,
    Backtrace,
    BacktraceBudget,
    FwdPhi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfTokPolicy {
    Off,
    LastOnlyDirect,
    LastOnlySlab,
    SelectiveDirect,
    SelectiveSlab,
    AllSpecDirect,
    AllSpecSlab,
    Probe384kLast,
    Probe384kSelective,
    Probe384kAll,
    S1InlineLast,
    S1InlineSelective,
    S1InlineAll,
    Probe384kHalf,
    Probe384kTwoThirds,
    Probe384kAllBt,
    Probe384kAllBtBudget,
    Probe384kAllFwdPhi,
    Probe384kAllBtLate,
    Probe384kAllS1Late,
    Probe384kEvenHalf,
    Probe384kInFlight1,
    Probe384kInFlight1W1,
    Probe384kInFlight1Late,
    Probe384kSelPrio,
    Probe384kEvenHalfLate,
    Probe384kSelLate,
}

impl SfTokPolicy {
    #[inline(always)]
    pub const fn use_slab(self) -> bool {
        matches!(
            self,
            SfTokPolicy::LastOnlySlab | SfTokPolicy::SelectiveSlab | SfTokPolicy::AllSpecSlab
        )
    }

    #[inline(always)]
    pub const fn is_on(self) -> bool {
        !matches!(self, SfTokPolicy::Off)
    }

    #[inline(always)]
    pub const fn handoff_prio(self) -> bool {
        matches!(
            self,
            SfTokPolicy::Probe384kEvenHalf
                | SfTokPolicy::Probe384kInFlight1
                | SfTokPolicy::Probe384kInFlight1W1
                | SfTokPolicy::Probe384kInFlight1Late
                | SfTokPolicy::Probe384kSelPrio
                | SfTokPolicy::Probe384kEvenHalfLate
                | SfTokPolicy::Probe384kSelLate
        )
    }

    #[inline(always)]
    pub const fn probe_limit(self) -> Option<usize> {
        match self {
            SfTokPolicy::Probe384kLast
            | SfTokPolicy::Probe384kSelective
            | SfTokPolicy::Probe384kAll
            | SfTokPolicy::Probe384kHalf
            | SfTokPolicy::Probe384kTwoThirds
            | SfTokPolicy::Probe384kAllBt
            | SfTokPolicy::Probe384kAllBtBudget
            | SfTokPolicy::Probe384kAllFwdPhi
            | SfTokPolicy::Probe384kAllBtLate
            | SfTokPolicy::Probe384kAllS1Late
            | SfTokPolicy::Probe384kEvenHalf
            | SfTokPolicy::Probe384kInFlight1
            | SfTokPolicy::Probe384kInFlight1W1
            | SfTokPolicy::Probe384kInFlight1Late
            | SfTokPolicy::Probe384kSelPrio
            | SfTokPolicy::Probe384kEvenHalfLate
            | SfTokPolicy::Probe384kSelLate => Some(384 * 1024),
            _ => None,
        }
    }

    #[inline(always)]
    pub const fn late_mode(self) -> u8 {
        match self {
            SfTokPolicy::Probe384kAllBtLate => 1,
            SfTokPolicy::Probe384kAllS1Late => 2,
            SfTokPolicy::Probe384kInFlight1Late
            | SfTokPolicy::Probe384kEvenHalfLate
            | SfTokPolicy::Probe384kSelLate => 3,
            _ => 0,
        }
    }

    #[inline(always)]
    pub const fn phi_mode(self) -> PhiMode {
        match self {
            SfTokPolicy::Probe384kAllBt
            | SfTokPolicy::Probe384kAllBtLate
            | SfTokPolicy::Probe384kAllS1Late => PhiMode::Backtrace,
            SfTokPolicy::Probe384kAllBtBudget => PhiMode::BacktraceBudget,
            SfTokPolicy::Probe384kAllFwdPhi => PhiMode::FwdPhi,
            _ => PhiMode::None,
        }
    }

    #[inline(always)]
    pub const fn is_s1_inline(self) -> bool {
        matches!(
            self,
            SfTokPolicy::S1InlineLast | SfTokPolicy::S1InlineSelective | SfTokPolicy::S1InlineAll
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct W6PipeConfig {
    pub rewind: RewindSize,
    pub split_cv: bool,
    pub cap_workers: bool,
    pub fused_scope: bool,
    pub persistent_pool: bool,
    pub swar_finder: bool,
    pub dyn_budget_bytes: usize,
    pub zero_copy_c0: bool,
    pub l2_affinity: bool,
    pub sftok: SfTokPolicy,
}

impl W6PipeConfig {
    /// Baseline matching W5 `cc8d2643` `w5_highthread` (`EXT=true, L2=true, DIRECT_C0=false, R384K bug`).
    pub const fn w5_baseline() -> Self {
        Self {
            rewind: RewindSize::R384KW5Bug,
            split_cv: false,
            cap_workers: false,
            fused_scope: false,
            persistent_pool: false,
            swar_finder: false,
            dyn_budget_bytes: 16 * 1024,
            zero_copy_c0: false,
            l2_affinity: false,
            sftok: SfTokPolicy::Off,
        }
    }

    pub const fn m1_only() -> Self {
        Self {
            rewind: RewindSize::R192K,
            ..Self::w5_baseline()
        }
    }

    pub const fn m2_only() -> Self {
        Self {
            split_cv: true,
            cap_workers: true,
            fused_scope: true,
            ..Self::w5_baseline()
        }
    }

    pub const fn m2c_only() -> Self {
        Self {
            split_cv: true,
            cap_workers: true,
            fused_scope: false,
            persistent_pool: true,
            ..Self::w5_baseline()
        }
    }

    pub const fn m4_only(dyn_budget_bytes: usize) -> Self {
        Self {
            swar_finder: true,
            dyn_budget_bytes,
            ..Self::w5_baseline()
        }
    }

    pub const fn m5_only() -> Self {
        Self {
            zero_copy_c0: true,
            ..Self::w5_baseline()
        }
    }

    pub const fn m6a_only() -> Self {
        Self {
            l2_affinity: true,
            ..Self::w5_baseline()
        }
    }

    /// Composed W6-CP1 candidate (retained for reference).
    pub const fn composed_cp1() -> Self {
        Self {
            rewind: RewindSize::R192K,
            split_cv: true,
            cap_workers: true,
            fused_scope: true,
            persistent_pool: false,
            swar_finder: true,
            dyn_budget_bytes: 16 * 1024,
            zero_copy_c0: true,
            l2_affinity: true,
            sftok: SfTokPolicy::Off,
        }
    }

    /// Final W6-CP2 streaming composition locked after Peer W6-1 audit:
    /// KEEP M1 (R192K + slice l2_copy) + M2 (split CVs, targeted wakes, worker cap, fused scope)
    /// + M4 (SWAR finder, dyn_budget_bytes = 0) + M5 (zero-copy DirectDecoder Chunk 0).
    /// DROP M6a (l2_affinity) and M2c (persistent_pool, kept as explicit ablation).
    pub const fn composed_cp2() -> Self {
        Self {
            rewind: RewindSize::R192K,
            split_cv: true,
            cap_workers: true,
            fused_scope: true,
            persistent_pool: false,
            swar_finder: true,
            dyn_budget_bytes: 0,
            zero_copy_c0: true,
            l2_affinity: false,
            sftok: SfTokPolicy::Off,
        }
    }

    /// W6-CP2 streaming composition + SF-TOK (`RingFreeTok`) graft policy.
    pub const fn composed_cp2_sftok(sftok: SfTokPolicy) -> Self {
        Self {
            sftok,
            ..Self::composed_cp2()
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct W6RunStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub extinct_chunks: usize,
    pub extinct_by_stored: usize,
    pub direct_c0_chunks: usize,
    pub ringfree_chunks: usize,
    pub cv_waits: u64,
    pub cv_wakes: u64,
    pub notify_all_calls: u64,
    pub affinity_hits: u64,
    pub spawned_workers_max: usize,
    pub finder_us: u64,
    pub c0_us: u64,
    pub worker_max_us: u64,
    pub worker_mean_us: u64,
    pub skew_ratio: f64,
    pub out_bytes: u64,
    pub prefix_bytes: u64,
    pub tail_bytes: u64,
    pub tok_bytes: u64,
    pub crc32_last: u32,
    pub cap: usize,
    pub bt_calls: u64,
    pub bt_extinct: u64,
    pub bt_aborted: u64,
    pub bt_cmds_visited: u64,
    pub bt_bytes_walked: u64,
    pub late_extinct: u64,
    pub phi_ready_hits: u64,
    pub rf_waits: u64,
}

#[inline(always)]
fn combine_prefix_tail_crc(prefix_crc: u32, prefix_len: usize, tail_crc: u32, tail_len: usize) -> u32 {
    if tail_len == 0 {
        return prefix_crc;
    }
    if prefix_len == 0 {
        return tail_crc;
    }
    let mut h = crc32fast::Hasher::new_with_initial_len(prefix_crc, prefix_len as u64);
    let rhs = crc32fast::Hasher::new_with_initial_len(tail_crc, tail_len as u64);
    h.combine(&rhs);
    h.finalize()
}

struct TokenSlot {
    dec: TokenDecoder,
    tok: TokenStream,
    ring: RingLinear,
    phi: Box<[u16; WINDOW]>,
    rf_slabs: Option<Box<RfSlabs>>,
}

impl TokenSlot {
    fn new(rewind: RewindSize) -> Self {
        Self {
            dec: TokenDecoder::default(),
            tok: TokenStream::default(),
            ring: RingLinear::new(rewind),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
            rf_slabs: None,
        }
    }
}

/// Persistent epoch-based worker pool for `W6-M2c` ablation (`#![forbid(unsafe_code)]`).
struct PoolJob {
    epoch: u64,
    padded: Arc<[u8]>,
    data_len: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
    cap: usize,
    cfg: W6PipeConfig,
    shared: Arc<Mutex<StreamState>>,
    worker_cv: Arc<Condvar>,
    writer_cv: Arc<Condvar>,
    done: Arc<(Mutex<usize>, Condvar)>,
}

struct PoolShared {
    job: Option<PoolJob>,
    shutdown: bool,
    epoch: u64,
}

struct PersistentPool {
    num_workers: usize,
    shared: Arc<(Mutex<PoolShared>, Condvar)>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl PersistentPool {
    fn new(num_workers: usize) -> Self {
        let shared = Arc::new((
            Mutex::new(PoolShared {
                job: None,
                shutdown: false,
                epoch: 0,
            }),
            Condvar::new(),
        ));
        let mut handles = Vec::with_capacity(num_workers);
        for _ in 0..num_workers {
            let s = Arc::clone(&shared);
            handles.push(std::thread::spawn(move || {
                let mut seen_epoch = 0u64;
                loop {
                    let job = {
                        let (lk, cv) = &*s;
                        let mut g = lk.lock().unwrap();
                        loop {
                            if g.shutdown {
                                return;
                            }
                            if let Some(ref j) = g.job {
                                if j.epoch > seen_epoch {
                                    seen_epoch = j.epoch;
                                    break PoolJob {
                                        epoch: j.epoch,
                                        padded: Arc::clone(&j.padded),
                                        data_len: j.data_len,
                                        body_end: j.body_end,
                                        chunk_bytes: j.chunk_bytes,
                                        threads: j.threads,
                                        cap: j.cap,
                                        cfg: j.cfg,
                                        shared: Arc::clone(&j.shared),
                                        worker_cv: Arc::clone(&j.worker_cv),
                                        writer_cv: Arc::clone(&j.writer_cv),
                                        done: Arc::clone(&j.done),
                                    };
                                }
                            }
                            g = cv.wait(g).unwrap();
                        }
                    };
                    let t_start = Instant::now();
                    worker_loop_body(
                        &job.padded,
                        job.data_len,
                        job.body_end,
                        job.chunk_bytes,
                        job.threads,
                        job.cap,
                        job.cfg,
                        &job.shared,
                        &job.worker_cv,
                        &job.writer_cv,
                    );
                    let elapsed = t_start.elapsed().as_micros() as u64;
                    {
                        let mut st = job.shared.lock().unwrap();
                        st.worker_us.push(elapsed);
                    }
                    let done = Arc::clone(&job.done);
                    drop(job);
                    let (dlk, dcv) = &*done;
                    let mut rem = dlk.lock().unwrap();
                    *rem -= 1;
                    if *rem == 0 {
                        dcv.notify_one();
                    }
                }
            }));
        }
        Self {
            num_workers,
            shared,
            handles,
        }
    }

    fn dispatch(&mut self, mut job: PoolJob) {
        let (lk, cv) = &*self.shared;
        let mut g = lk.lock().unwrap();
        g.epoch += 1;
        job.epoch = g.epoch;
        g.job = Some(job);
        cv.notify_all();
    }

    fn clear_job(&mut self) {
        let (lk, _) = &*self.shared;
        let mut g = lk.lock().unwrap();
        g.job = None;
    }
}

impl Drop for PersistentPool {
    fn drop(&mut self) {
        {
            let (lk, cv) = &*self.shared;
            let mut g = lk.lock().unwrap();
            g.shutdown = true;
            g.job = None;
            cv.notify_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

#[derive(Default)]
pub struct W6StreamScratch {
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    free_tail_pool: Vec<Vec<u8>>,
    c0_dec: Option<DirectDecoder>,
    c0_roll: Vec<u8>,
    rewind: Option<RewindSize>,
    persistent_pool: Option<PersistentPool>,
}

impl W6StreamScratch {
    pub fn preinit_matched(&mut self, cfg: W6PipeConfig, cap: usize, chunk_bytes: usize) {
        let cap = cap.max(1);
        let tail_sz = 2 * 1024 * 1024;
        let out_cap = chunk_bytes.saturating_mul(2).max(256 * 1024);
        if self.rewind != Some(cfg.rewind) {
            self.free_tok_pool.clear();
            self.rewind = Some(cfg.rewind);
        }
        while self.free_tok_pool.len() < cap {
            let mut slot = TokenSlot::new(cfg.rewind);
            slot.tok.tail_buf = vec![0u8; tail_sz];
            self.free_tok_pool.push(slot);
        }
        for slot in &mut self.free_tok_pool[..cap] {
            if slot.tok.tail_buf.len() < tail_sz {
                slot.tok.tail_buf.resize(tail_sz, 0);
            }
        }
        while self.free_tail_pool.len() < cap {
            self.free_tail_pool.push(vec![0u8; tail_sz]);
        }
        for tb in &mut self.free_tail_pool[..cap] {
            if tb.len() < tail_sz {
                tb.resize(tail_sz, 0);
            }
        }
        while self.free_out_pool.len() < cap {
            self.free_out_pool.push(Vec::with_capacity(out_cap));
        }
        for ob in &mut self.free_out_pool[..cap] {
            if ob.capacity() < out_cap {
                ob.reserve(out_cap - ob.capacity());
            }
        }
    }
}

struct PendingCommit {
    start_bp: u64,
    stop_bp: u64,
    done: Option<Result<TokenSlot, Err>>,
    is_rf_flight: bool,
}

struct ReplayJob {
    seq: u64,
    slot: TokenSlot,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
    needs_window_handoff: bool,
    is_rf_flight: bool,
}

struct WriteJob {
    out_buf: Vec<u8>,
    has_out_buf: bool,
    prefix_len: usize,
    tail_buf: Vec<u8>,
    tail_len: usize,
    crc: u32,
}

struct StreamState {
    starts: Vec<u64>,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
    next_header_candidate: Option<usize>,
    chunks_found: usize,
    extending_plan: bool,
    c0_active: bool,
    waiting_rf_window: bool,
    in_flight_rf: usize,
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<PendingCommit>,
    continuing_front: bool,
    next_seq: u64,
    prev_win: Box<[u8; WINDOW]>,
    next_win: Box<[u8; WINDOW]>,
    cur_hist: usize,
    replay_queue: VecDeque<ReplayJob>,
    write_map: BTreeMap<u64, WriteJob>,
    next_write_seq: u64,
    writing: bool,
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    free_tail_pool: Vec<Vec<u8>>,
    member_crc: crc32fast::Hasher,
    member_out_bytes: u64,
    member_prefix_bytes: u64,
    member_tail_bytes: u64,
    member_end_bitpos: Option<u64>,
    member_finished: bool,
    fatal: Option<Err>,
    chunks_kept: usize,
    fp_recoveries: usize,
    extinct_chunks: usize,
    extinct_by_stored: usize,
    direct_c0_chunks: usize,
    ringfree_chunks: usize,
    tok_bytes: u64,
    bt_calls: u64,
    bt_extinct: u64,
    bt_aborted: u64,
    bt_cmds_visited: u64,
    bt_bytes_walked: u64,
    late_extinct: u64,
    phi_ready_hits: u64,
    rf_waits: u64,
    // Synchronization telemetry
    idle_workers: usize,
    writer_waiting: bool,
    cv_waits: u64,
    cv_wakes: u64,
    notify_all_calls: u64,
    affinity_hits: u64,
    worker_us: Vec<u64>,
}

enum PipeItem {
    Write(WriteJob),
    ContinueFront(TokenSlot, u64),
    ExtendPlan(usize, usize),
    Replay(ReplayJob, Vec<u8>),
    StartP1(u64, u64, TokenSlot, bool),
    Done,
}

enum DrainAction {
    None,
    ContinueFront(TokenSlot, u64),
    ExtendPlan(usize, usize),
}

#[inline(always)]
fn chunk_stop_bp(starts: &[u64], idx: usize, provisional_body_end: usize, bounded_by_candidate: bool) -> u64 {
    let n = starts.len() - 1;
    if idx + 1 < n {
        starts[idx + 1]
    } else if bounded_by_candidate {
        (provisional_body_end as u64) * 8
    } else {
        u64::MAX
    }
}

fn append_chunk_plan(
    starts: &mut Vec<u64>,
    provisional_body_end: &mut usize,
    bounded_by_candidate: &mut bool,
    next_header_candidate: &mut Option<usize>,
    next_plan: ChunkPlan,
) -> usize {
    let sentinel = starts.pop();
    debug_assert_eq!(sentinel, Some(u64::MAX));
    let last_existing = starts.last().copied().unwrap_or(0);
    let mut added = 0usize;
    for &bp in next_plan.starts.iter().skip(1) {
        if bp == u64::MAX {
            break;
        }
        if bp > last_existing && bp > starts.last().copied().unwrap_or(0) {
            starts.push(bp);
            added += 1;
        }
    }
    starts.push(u64::MAX);
    *provisional_body_end = next_plan.provisional_body_end;
    *bounded_by_candidate = next_plan.bounded_by_candidate;
    *next_header_candidate = next_plan.next_header_candidate;
    added
}

#[inline(always)]
fn pipe_all_done(st: &StreamState, cap: usize) -> bool {
    let done = !st.c0_active
        && !st.waiting_rf_window
        && st.member_finished
        && !st.extending_plan
        && st.commit_queue.is_empty()
        && st.replay_queue.is_empty()
        && st.write_map.is_empty()
        && !st.writing
        && st.next_write_seq == st.next_seq
        && st.free_tok_pool.len() == cap
        && st.free_out_pool.len() == cap;
    if done {
        debug_assert_eq!(st.in_flight_rf, 0, "in_flight_rf leaked at pipe_all_done");
    }
    done
}

/// Stream-agnostic selector assigning ring-free `SF-TOK` (`RingFreeTok`) chunks.
/// Preserves Chunk 0 (`DirectC0`) and `(t - 2)` `BridgePhi` drain-tail chunks.
#[inline]
pub fn should_use_ringfree(
    policy: SfTokPolicy,
    idx: usize,
    n_cur: usize,
    threads: usize,
    bounded_by_candidate: bool,
) -> bool {
    should_use_ringfree_ex(policy, idx, n_cur, threads, bounded_by_candidate, 0)
}

/// Extended selector that also accounts for currently in-flight interior `RingFreeTok` chunks.
#[inline]
pub fn should_use_ringfree_ex(
    policy: SfTokPolicy,
    idx: usize,
    n_cur: usize,
    threads: usize,
    bounded_by_candidate: bool,
    in_flight_rf: usize,
) -> bool {
    if idx == 0 {
        return false;
    }
    let is_last_unbounded = idx + 1 == n_cur && !bounded_by_candidate;
    match policy {
        SfTokPolicy::Off => false,
        SfTokPolicy::LastOnlyDirect
        | SfTokPolicy::LastOnlySlab
        | SfTokPolicy::Probe384kLast
        | SfTokPolicy::S1InlineLast => is_last_unbounded,
        SfTokPolicy::SelectiveDirect
        | SfTokPolicy::SelectiveSlab
        | SfTokPolicy::Probe384kSelective
        | SfTokPolicy::S1InlineSelective
        | SfTokPolicy::Probe384kSelPrio
        | SfTokPolicy::Probe384kSelLate => {
            if is_last_unbounded {
                return true;
            }
            if threads < 3 || threads > 10 || n_cur <= threads + 2 {
                return false;
            }
            let drain_start = n_cur.saturating_sub(1 + threads.saturating_sub(2));
            idx < drain_start && (idx % threads == 0)
        }
        SfTokPolicy::Probe384kHalf => is_last_unbounded || (idx % 2 == 1),
        SfTokPolicy::Probe384kEvenHalf | SfTokPolicy::Probe384kEvenHalfLate => {
            is_last_unbounded || (idx >= 2 && idx % 2 == 0)
        }
        SfTokPolicy::Probe384kTwoThirds => is_last_unbounded || (idx % 3 != 0),
        SfTokPolicy::Probe384kInFlight1 | SfTokPolicy::Probe384kInFlight1Late => {
            if is_last_unbounded {
                return true;
            }
            if n_cur <= threads + 2 {
                return false;
            }
            let drain_start = n_cur.saturating_sub(threads.saturating_sub(1).max(1));
            idx >= 2 && idx < drain_start && in_flight_rf == 0
        }
        SfTokPolicy::Probe384kInFlight1W1 => {
            if is_last_unbounded {
                return true;
            }
            if n_cur <= threads + 2 {
                return false;
            }
            let drain_start = n_cur.saturating_sub(threads.saturating_sub(1).max(1));
            idx >= 1 && idx < drain_start && in_flight_rf == 0
        }
        SfTokPolicy::AllSpecDirect
        | SfTokPolicy::AllSpecSlab
        | SfTokPolicy::Probe384kAll
        | SfTokPolicy::S1InlineAll
        | SfTokPolicy::Probe384kAllBt
        | SfTokPolicy::Probe384kAllBtBudget
        | SfTokPolicy::Probe384kAllFwdPhi
        | SfTokPolicy::Probe384kAllBtLate
        | SfTokPolicy::Probe384kAllS1Late => true,
    }
}

#[inline]
fn count_runnable_worker_tasks(st: &StreamState, cap: usize) -> usize {
    let mut avail_replay = 0usize;
    let out_avail = st.free_out_pool.len();
    if out_avail > 0 {
        for r in &st.replay_queue {
            if r.seq < st.next_write_seq + cap as u64 {
                avail_replay += 1;
                if avail_replay >= out_avail {
                    break;
                }
            }
        }
    }
    let n_cur = st.starts.len() - 1;
    let avail_p1 = if !st.member_done_dispatch && st.next_p1_idx < n_cur {
        (n_cur - st.next_p1_idx).min(st.free_tok_pool.len())
    } else {
        0
    };
    avail_replay + avail_p1
}

#[inline]
fn signal_state_change(
    st: &mut StreamState,
    cfg: W6PipeConfig,
    cap: usize,
    worker_cv: &Condvar,
    writer_cv: &Condvar,
) {
    if !cfg.split_cv {
        worker_cv.notify_all();
        st.notify_all_calls += 1;
        st.cv_wakes += st.idle_workers as u64 + u64::from(st.writer_waiting);
        return;
    }
    if st.fatal.is_some() || pipe_all_done(st, cap) {
        worker_cv.notify_all();
        writer_cv.notify_one();
        st.notify_all_calls += 1;
        st.cv_wakes += st.idle_workers as u64 + u64::from(st.writer_waiting);
        return;
    }
    // Compute runnable worker tasks before waking writer_cv so core 0 steals overflow work.
    let mut need = count_runnable_worker_tasks(st, cap);
    if need == 0 && !st.c0_active && !st.waiting_rf_window {
        if let Some(front) = st.commit_queue.front() {
            if !st.continuing_front && !st.extending_plan && front.done.is_some() {
                need = 1;
            }
        }
    }
    // Wake writer if the exact next ordered write is ready OR runnable work exceeds idle workers.
    if st.writer_waiting
        && !st.writing
        && (st.write_map.contains_key(&st.next_write_seq) || need > st.idle_workers)
    {
        writer_cv.notify_one();
        st.cv_wakes += 1;
    }
    // Wake only as many idle workers as there is runnable work.
    if st.idle_workers > 0 {
        let wakes = need.min(st.idle_workers);
        for _ in 0..wakes {
            worker_cv.notify_one();
        }
        st.cv_wakes += wakes as u64;
    }
}

fn drain_commits(
    st: &mut StreamState,
    match_start_bp: Option<u64>,
    handoff_prio: bool,
    cap: usize,
) -> (DrainAction, Option<u64>) {
    let mut matched_seq = None;
    if st.c0_active || st.waiting_rf_window {
        return (DrainAction::None, None);
    }
    while let Some(front) = st.commit_queue.front() {
        if st.continuing_front || st.extending_plan || front.done.is_none() {
            break;
        }
        let mut entry = st.commit_queue.pop_front().unwrap();
        let entry_start_bp = entry.start_bp;
        let entry_rf_flight = entry.is_rf_flight;
        let mut slot = match entry.done.take().unwrap() {
            Ok(sl) => sl,
            Err(e) => {
                if entry_rf_flight {
                    st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                }
                st.fatal = Some(e);
                return (DrainAction::None, None);
            }
        };
        let end_bp = slot.tok.end_bitpos;
        if slot.tok.finished {
            if entry_rf_flight {
                st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
            }
            st.member_done_dispatch = true;
            st.member_end_bitpos = Some(end_bp);
            while let Some(mut later) = st.commit_queue.pop_front() {
                if later.is_rf_flight {
                    st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                }
                if let Some(Ok(sl)) = later.done.take() {
                    st.free_tok_pool.push(sl);
                }
            }
            if slot.tok.ringfree {
                st.ringfree_chunks += 1;
            }
            st.bt_calls += slot.tok.bt_calls;
            st.bt_extinct += slot.tok.bt_extinct;
            st.bt_aborted += slot.tok.bt_aborted;
            st.bt_cmds_visited += slot.tok.bt_cmds_visited;
            st.bt_bytes_walked += slot.tok.bt_bytes_walked;
            st.late_extinct += slot.tok.late_extinct;
            if !slot.tok.extinct {
                slot.tok.finalize_cmds();
            } else {
                st.extinct_chunks += 1;
                if slot.tok.extinct_by_stored {
                    st.extinct_by_stored += 1;
                }
            }
            st.tok_bytes += slot.tok.tok_bytes() as u64;
            st.member_prefix_bytes += slot.tok.prefix_len as u64;
            st.member_tail_bytes += slot.tok.tail_len as u64;
            let win = st.prev_win.clone();
            let hist = st.cur_hist;
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            if match_start_bp == Some(entry_start_bp) {
                matched_seq = Some(seq);
            }
            st.replay_queue.push_back(ReplayJob {
                seq,
                slot,
                window: win,
                hist_len: hist,
                needs_window_handoff: false,
                is_rf_flight: false,
            });
            st.member_finished = true;
            break;
        }

        while let Some(next_q) = st.commit_queue.front() {
            if next_q.start_bp < end_bp {
                let mut skipped = st.commit_queue.pop_front().unwrap();
                if skipped.is_rf_flight {
                    st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                }
                if let Some(Ok(sl)) = skipped.done.take() {
                    st.free_tok_pool.push(sl);
                }
                st.fp_recoveries += 1;
            } else {
                break;
            }
        }
        let n = st.starts.len() - 1;
        while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
            st.next_p1_idx += 1;
            st.fp_recoveries += 1;
        }
        let next_bp = if let Some(next_q) = st.commit_queue.front() {
            next_q.start_bp
        } else if st.next_p1_idx < n {
            st.starts[st.next_p1_idx]
        } else {
            u64::MAX
        };
        if next_bp == u64::MAX && st.bounded_by_candidate {
            let resume_byte = st.provisional_body_end.max((end_bp / 8) as usize);
            let skip_cand_upto = st
                .next_header_candidate
                .map(|c| c.saturating_add(1))
                .unwrap_or(0)
                .max(resume_byte.saturating_add(8));
            entry.done = Some(Ok(slot));
            st.commit_queue.push_front(entry);
            st.extending_plan = true;
            return (DrainAction::ExtendPlan(resume_byte, skip_cand_upto), None);
        }
        if end_bp == next_bp {
            let is_rf = slot.tok.ringfree;
            if is_rf {
                st.ringfree_chunks += 1;
            }
            st.bt_calls += slot.tok.bt_calls;
            st.bt_extinct += slot.tok.bt_extinct;
            st.bt_aborted += slot.tok.bt_aborted;
            st.bt_cmds_visited += slot.tok.bt_cmds_visited;
            st.bt_bytes_walked += slot.tok.bt_bytes_walked;
            st.late_extinct += slot.tok.late_extinct;
            if !slot.tok.extinct {
                slot.tok.finalize_cmds();
            } else {
                st.extinct_chunks += 1;
                if slot.tok.extinct_by_stored {
                    st.extinct_by_stored += 1;
                }
            }
            st.tok_bytes += slot.tok.tok_bytes() as u64;
            st.member_prefix_bytes += slot.tok.prefix_len as u64;
            st.member_tail_bytes += slot.tok.tail_len as u64;
            let win = st.prev_win.clone();
            let hist = st.cur_hist;
            if is_rf && !slot.tok.extinct && !slot.tok.phi_ready {
                let seq = st.next_seq;
                st.next_seq += 1;
                st.chunks_kept += 1;
                if match_start_bp == Some(entry_start_bp) {
                    matched_seq = Some(seq);
                }
                st.waiting_rf_window = true;
                st.rf_waits += 1;
                let rjob = ReplayJob {
                    seq,
                    slot,
                    window: win,
                    hist_len: hist,
                    needs_window_handoff: true,
                    is_rf_flight: entry_rf_flight,
                };
                if handoff_prio && seq < st.next_write_seq + cap as u64 {
                    st.replay_queue.push_front(rjob);
                } else {
                    st.replay_queue.push_back(rjob);
                }
                break;
            }
            if entry_rf_flight {
                st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
            }
            if is_rf && !slot.tok.extinct && slot.tok.phi_ready {
                st.phi_ready_hits += 1;
            }
            let new_hist = if slot.tok.extinct {
                let end = WINDOW + slot.tok.tail_len;
                st.next_win
                    .copy_from_slice(&slot.tok.tail_buf[end - WINDOW..end]);
                (st.cur_hist + slot.tok.out_len).min(WINDOW)
            } else {
                resolve_phi_valid(
                    &slot.phi,
                    &st.prev_win,
                    st.cur_hist,
                    slot.tok.out_len,
                    &mut st.next_win,
                )
            };
            std::mem::swap(&mut st.prev_win, &mut st.next_win);
            st.cur_hist = new_hist;
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            if match_start_bp == Some(entry_start_bp) {
                matched_seq = Some(seq);
            }
            st.replay_queue.push_back(ReplayJob {
                seq,
                slot,
                window: win,
                hist_len: hist,
                needs_window_handoff: false,
                is_rf_flight: false,
            });
        } else {
            entry.stop_bp = next_bp;
            entry.done = None;
            st.commit_queue.push_front(entry);
            st.continuing_front = true;
            return (DrainAction::ContinueFront(slot, next_bp), None);
        }
    }
    (DrainAction::None, matched_seq)
}

#[inline]
fn take_next_p1(st: &mut StreamState, cfg: W6PipeConfig, threads: usize) -> Option<PipeItem> {
    let n_cur = st.starts.len() - 1;
    if !st.member_done_dispatch && st.next_p1_idx < n_cur {
        if let Some(mut slot) = st.free_tok_pool.pop() {
            let idx = st.next_p1_idx;
            st.next_p1_idx += 1;
            if slot.tok.tail_buf.is_empty() {
                if let Some(tb) = st.free_tail_pool.pop() {
                    slot.tok.tail_buf = tb;
                }
            }
            let start_bp = st.starts[idx];
            let stop_bp = chunk_stop_bp(
                &st.starts,
                idx,
                st.provisional_body_end,
                st.bounded_by_candidate,
            );
            let is_rf = should_use_ringfree_ex(
                cfg.sftok,
                idx,
                n_cur,
                threads,
                st.bounded_by_candidate,
                st.in_flight_rf,
            );
            let is_last_unbounded = idx + 1 == n_cur && !st.bounded_by_candidate;
            let is_rf_flight = is_rf && !is_last_unbounded;
            if is_rf_flight {
                st.in_flight_rf += 1;
            }
            if st.next_p1_idx >= n_cur {
                st.member_done_dispatch = true;
            }
            st.commit_queue.push_back(PendingCommit {
                start_bp,
                stop_bp,
                done: None,
                is_rf_flight,
            });
            return Some(PipeItem::StartP1(start_bp, stop_bp, slot, is_rf));
        }
    }
    None
}

#[inline]
fn take_preferred_replay(st: &mut StreamState, cap: usize, pref: u64) -> Option<PipeItem> {
    if pref < st.next_write_seq + cap as u64 && !st.free_out_pool.is_empty() {
        if let Some(pos) = st.replay_queue.iter().position(|r| r.seq == pref) {
            let rjob = st.replay_queue.remove(pos).unwrap();
            let out_buf = st.free_out_pool.pop().unwrap();
            return Some(PipeItem::Replay(rjob, out_buf));
        }
    }
    None
}

#[inline]
fn take_next_replay(st: &mut StreamState, cap: usize) -> Option<PipeItem> {
    if let Some(front_r) = st.replay_queue.front() {
        if front_r.seq < st.next_write_seq + cap as u64 {
            if let Some(out_buf) = st.free_out_pool.pop() {
                let rjob = st.replay_queue.pop_front().unwrap();
                return Some(PipeItem::Replay(rjob, out_buf));
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn run_find_chunks_after(
    cfg: W6PipeConfig,
    padded: &[u8],
    resume_byte: usize,
    skip_cand_upto: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
) -> ChunkPlan {
    let fcfg = FinderConfig {
        dyn_budget_bytes: cfg.dyn_budget_bytes,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    if cfg.swar_finder {
        find_chunks_swar_after(padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, fcfg)
    } else {
        find_chunks_repaired_after(padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads, fcfg)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_find_chunks(
    cfg: W6PipeConfig,
    padded: &[u8],
    body: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
) -> ChunkPlan {
    let fcfg = FinderConfig {
        dyn_budget_bytes: cfg.dyn_budget_bytes,
        stored_probe_bytes: 65_544,
        member_aware: true,
    };
    if cfg.swar_finder {
        find_chunks_swar(padded, body, data_len, chunk_bytes, threads, fcfg)
    } else {
        find_chunks_repaired(padded, body, data_len, chunk_bytes, threads, fcfg)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_replay_item(
    mut rjob: ReplayJob,
    mut out_buf: Vec<u8>,
) -> (
    TokenSlot,
    Vec<u8>,
    usize,
    Vec<u8>,
    usize,
    Option<(Box<[u8; WINDOW]>, usize)>,
    Result<u32, Err>,
) {
    let prefix_len = rjob.slot.tok.prefix_len;
    if out_buf.len() < prefix_len {
        out_buf.resize(prefix_len, 0);
    }
    let r = replay_prefix_bce_crc_stripe::<true, true>(
        &rjob.slot.tok,
        &rjob.window,
        rjob.hist_len,
        &mut out_buf[..prefix_len],
    );
    let mut out_win = None;
    let (tail_buf, tail_len, final_r) = match r {
        Ok(prefix_crc) => {
            if rjob.needs_window_handoff {
                let mut nw: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
                let nh = advance_window(&rjob.window, rjob.hist_len, &out_buf[..prefix_len], &mut nw);
                out_win = Some((nw, nh));
            }
            if rjob.slot.tok.extinct {
                let tl = rjob.slot.tok.tail_len;
                let tail_crc = rjob.slot.tok.finalize_tail_crc();
                let tb = if tl > 0 {
                    std::mem::take(&mut rjob.slot.tok.tail_buf)
                } else {
                    Vec::new()
                };
                let crc = combine_prefix_tail_crc(prefix_crc, prefix_len, tail_crc, tl);
                (tb, tl, Ok(crc))
            } else {
                (Vec::new(), 0, Ok(prefix_crc))
            }
        }
        Err(e) => (Vec::new(), 0, Err(e)),
    };
    (rjob.slot, out_buf, prefix_len, tail_buf, tail_len, out_win, final_r)
}

#[inline]
fn compute_parplay_phi(slot: &mut TokenSlot, policy: SfTokPolicy) {
    let pmode = policy.phi_mode();
    if pmode == PhiMode::None || !slot.tok.ringfree || slot.tok.extinct || slot.tok.finished {
        return;
    }
    match pmode {
        PhiMode::None => {}
        PhiMode::Backtrace => {
            let res = crate::sftok_parplay::backtrace_phi(
                &slot.tok,
                &mut slot.ring.buf,
                &mut slot.phi,
                usize::MAX,
                usize::MAX,
            );
            slot.tok.bt_calls += 1;
            slot.tok.bt_cmds_visited += res.cmds_visited as u64;
            slot.tok.bt_bytes_walked += res.bytes_walked as u64;
            if res.completed {
                slot.tok.phi_ready = true;
                if res.concrete_window {
                    slot.tok.bt_extinct += 1;
                }
            } else {
                slot.tok.bt_aborted += 1;
            }
        }
        PhiMode::BacktraceBudget => {
            let res = crate::sftok_parplay::backtrace_phi(
                &slot.tok,
                &mut slot.ring.buf,
                &mut slot.phi,
                256 * 1024,
                128 * 1024,
            );
            slot.tok.bt_calls += 1;
            slot.tok.bt_cmds_visited += res.cmds_visited as u64;
            slot.tok.bt_bytes_walked += res.bytes_walked as u64;
            if res.completed {
                slot.tok.phi_ready = true;
                if res.concrete_window {
                    slot.tok.bt_extinct += 1;
                }
            } else {
                slot.tok.bt_aborted += 1;
            }
        }
        PhiMode::FwdPhi => {
            crate::sftok_parplay::forward_replay_phi(&slot.tok, &mut slot.ring, &mut slot.phi);
            slot.tok.phi_ready = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_slot_start(
    slot: &mut TokenSlot,
    padded: &[u8],
    body_end: usize,
    start_bp: u64,
    stop_bp: u64,
    is_rf: bool,
    policy: SfTokPolicy,
) -> Result<(), Err> {
    let r = if is_rf {
        if let Some(limit) = policy.probe_limit() {
            let lm = policy.late_mode();
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            if lm == 1 {
                slot.dec.run_start_probe_rf_late::<1>(
                    padded, body_end, start_bp, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else if lm == 2 {
                slot.dec.run_start_probe_rf_late::<2>(
                    padded, body_end, start_bp, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else if lm == 3 {
                slot.dec.run_start_probe_rf_late::<3>(
                    padded, body_end, start_bp, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else {
                slot.dec.run_start_probe_rf::<false>(
                    padded, body_end, start_bp, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            }
        } else if policy.is_s1_inline() {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_start_ringfree_ext::<false>(
                padded, body_end, start_bp, stop_bp, &mut slot.tok, slabs,
                crate::sftok_ext::RfExtMode::ScalarCleanInline,
            )
        } else if policy.use_slab() {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_start_ringfree::<true>(padded, body_end, start_bp, stop_bp, &mut slot.tok, slabs)
        } else {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_start_ringfree::<false>(padded, body_end, start_bp, stop_bp, &mut slot.tok, slabs)
        }
    } else {
        slot.dec.run_start::<true, true, false>(
            padded, body_end, start_bp, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi,
        )
    };
    if r.is_ok() && is_rf {
        compute_parplay_phi(slot, policy);
    }
    r
}

fn run_slot_continue(
    slot: &mut TokenSlot,
    padded: &[u8],
    body_end: usize,
    stop_bp: u64,
    policy: SfTokPolicy,
) -> Result<(), Err> {
    slot.tok.phi_ready = false;
    let r = if slot.tok.probe_active {
        if let Some(limit) = policy.probe_limit() {
            let lm = policy.late_mode();
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            if lm == 1 {
                slot.dec.run_continue_probe_rf_late::<1>(
                    padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else if lm == 2 {
                slot.dec.run_continue_probe_rf_late::<2>(
                    padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else if lm == 3 {
                slot.dec.run_continue_probe_rf_late::<3>(
                    padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            } else {
                slot.dec.run_continue_probe_rf::<false>(
                    padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi, slabs, limit,
                )
            }
        } else if slot.tok.ringfree {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_continue_ringfree::<false>(padded, body_end, stop_bp, &mut slot.tok, slabs)
        } else {
            slot.dec.run_continue::<true, true, false>(
                padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi,
            )
        }
    } else if slot.tok.ringfree {
        if policy.is_s1_inline() {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_continue_ringfree_ext::<false>(
                padded, body_end, stop_bp, &mut slot.tok, slabs,
                crate::sftok_ext::RfExtMode::ScalarCleanInline,
            )
        } else if policy.use_slab() {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_continue_ringfree::<true>(padded, body_end, stop_bp, &mut slot.tok, slabs)
        } else {
            let slabs = slot.rf_slabs.get_or_insert_with(|| Box::new(RfSlabs::default()));
            slot.dec.run_continue_ringfree::<false>(padded, body_end, stop_bp, &mut slot.tok, slabs)
        }
    } else {
        slot.dec.run_continue::<true, true, false>(
            padded, body_end, stop_bp, &mut slot.tok, &mut slot.ring, &mut slot.phi,
        )
    };
    if r.is_ok() && slot.tok.ringfree {
        compute_parplay_phi(slot, policy);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn worker_loop_body(
    padded: &[u8],
    data_len: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
    cap: usize,
    cfg: W6PipeConfig,
    shared: &Mutex<StreamState>,
    worker_cv: &Condvar,
    writer_cv: &Condvar,
) {
    let mut pending_item: Option<PipeItem> = None;
    loop {
        let item = if let Some(it) = pending_item.take() {
            it
        } else {
            let mut st = shared.lock().unwrap();
            loop {
                if st.fatal.is_some() {
                    break PipeItem::Done;
                }
                let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                let (act, _) = drain_commits(&mut st, None, cfg.sftok.handoff_prio(), cap);
                match act {
                    DrainAction::ContinueFront(slot, stop_bp) => {
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        break PipeItem::ContinueFront(slot, stop_bp);
                    }
                    DrainAction::ExtendPlan(resume_byte, skip_cand_upto) => {
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        break PipeItem::ExtendPlan(resume_byte, skip_cand_upto);
                    }
                    DrainAction::None => {}
                }
                if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                    signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                }
                if st.fatal.is_some() {
                    signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                    break PipeItem::Done;
                }
                if let Some(it) = take_next_replay(&mut st, cap) {
                    break it;
                }
                if let Some(it) = take_next_p1(&mut st, cfg, threads) {
                    break it;
                }
                if pipe_all_done(&st, cap) {
                    break PipeItem::Done;
                }
                st.idle_workers += 1;
                st.cv_waits += 1;
                st = worker_cv.wait(st).unwrap();
                st.idle_workers -= 1;
            }
        };

        match item {
            PipeItem::Done => break,
            PipeItem::Write(_) => unreachable!("Write handled on calling thread"),
            PipeItem::ExtendPlan(resume_byte, skip_cand_upto) => {
                let next_plan = run_find_chunks_after(
                    cfg, padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads,
                );
                let mut st = shared.lock().unwrap();
                if st.fatal.is_none() {
                    let st_ref = &mut *st;
                    let added = append_chunk_plan(
                        &mut st_ref.starts,
                        &mut st_ref.provisional_body_end,
                        &mut st_ref.bounded_by_candidate,
                        &mut st_ref.next_header_candidate,
                        next_plan,
                    );
                    st.chunks_found += added;
                    let n = st.starts.len() - 1;
                    if !st.member_finished && st.next_p1_idx < n {
                        st.member_done_dispatch = false;
                    }
                }
                st.extending_plan = false;
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::ContinueFront(mut slot, stop_bp) => {
                let prev_bp = slot.tok.end_bitpos;
                let r = run_slot_continue(&mut slot, padded, body_end, stop_bp, cfg.sftok);
                let mut st = shared.lock().unwrap();
                st.continuing_front = false;
                let mut start_bp_opt = None;
                match r {
                    Ok(()) => {
                        if !slot.tok.finished && slot.tok.end_bitpos <= prev_bp {
                            st.fatal = Some("chunk chaining made no progress");
                            st.free_tok_pool.push(slot);
                        } else if let Some(front) = st.commit_queue.front_mut() {
                            start_bp_opt = Some(front.start_bp);
                            front.done = Some(Ok(slot));
                        } else {
                            st.free_tok_pool.push(slot);
                        }
                    }
                    Err(e) => {
                        st.fatal = Some(e);
                        st.free_tok_pool.push(slot);
                    }
                }
                if cfg.l2_affinity && start_bp_opt.is_some() && st.fatal.is_none() {
                    let (act, mseq) = drain_commits(&mut st, start_bp_opt, cfg.sftok.handoff_prio(), cap);
                    match act {
                        DrainAction::ContinueFront(sl, nb) => {
                            pending_item = Some(PipeItem::ContinueFront(sl, nb));
                        }
                        DrainAction::ExtendPlan(rb, sc) => {
                            pending_item = Some(PipeItem::ExtendPlan(rb, sc));
                        }
                        DrainAction::None => {
                            if let Some(seq) = mseq {
                                if let Some(it) = take_preferred_replay(&mut st, cap, seq) {
                                    st.affinity_hits += 1;
                                    pending_item = Some(it);
                                }
                            }
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::Replay(rjob, out_buf) => {
                let seq = rjob.seq;
                let need_handoff = rjob.needs_window_handoff;
                let rf_flight = rjob.is_rf_flight;
                let (slot, mut out_buf, prefix_len, tail_buf, tail_len, out_win, final_r) =
                    run_replay_item(rjob, out_buf);
                let mut st = shared.lock().unwrap();
                st.free_tok_pool.push(slot);
                if rf_flight {
                    st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                }
                if need_handoff {
                    if let Some((nw, nh)) = out_win {
                        st.prev_win = nw;
                        st.cur_hist = nh;
                    }
                    st.waiting_rf_window = false;
                }
                match final_r {
                    Ok(crc) => {
                        st.write_map.insert(
                            seq,
                            WriteJob {
                                out_buf,
                                has_out_buf: true,
                                prefix_len,
                                tail_buf,
                                tail_len,
                                crc,
                            },
                        );
                    }
                    Err(e) => {
                        st.fatal = Some(e);
                        out_buf.clear();
                        st.free_out_pool.push(out_buf);
                        if !tail_buf.is_empty() {
                            st.free_tail_pool.push(tail_buf);
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::StartP1(start_bp, stop_bp, mut slot, is_rf) => {
                let r = run_slot_start(&mut slot, padded, body_end, start_bp, stop_bp, is_rf, cfg.sftok);
                let mut st = shared.lock().unwrap();
                let mut completed_ok = false;
                if let Some(entry) = st
                    .commit_queue
                    .iter_mut()
                    .find(|e| e.start_bp == start_bp && e.done.is_none())
                {
                    match r {
                        Ok(()) => {
                            entry.done = Some(Ok(slot));
                            completed_ok = true;
                        }
                        Err(e) => {
                            entry.done = Some(Err(e));
                            st.free_tok_pool.push(slot);
                        }
                    }
                } else {
                    st.free_tok_pool.push(slot);
                }
                if cfg.l2_affinity && completed_ok && st.fatal.is_none() {
                    let (act, mseq) = drain_commits(&mut st, Some(start_bp), cfg.sftok.handoff_prio(), cap);
                    match act {
                        DrainAction::ContinueFront(sl, nb) => {
                            pending_item = Some(PipeItem::ContinueFront(sl, nb));
                        }
                        DrainAction::ExtendPlan(rb, sc) => {
                            pending_item = Some(PipeItem::ExtendPlan(rb, sc));
                        }
                        DrainAction::None => {
                            if let Some(seq) = mseq {
                                if let Some(it) = take_preferred_replay(&mut st, cap, seq) {
                                    st.affinity_hits += 1;
                                    pending_item = Some(it);
                                }
                            }
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
        }
    }
}

/// Fused finder state shared across workers inside the single `std::thread::scope`.
struct FusedFinderState {
    first_scan_done: bool,
    bounded_by_candidate: bool,
    next_header_candidate: Option<usize>,
    found_min_header: AtomicUsize,
    header_stripes: usize,
    header_next: AtomicUsize,
    header_rem: AtomicUsize,
    scan_start: usize,
    scan_end: usize,
    block_next: AtomicUsize,
    block_rem: AtomicUsize,
    block_found: Mutex<Vec<Option<u64>>>,
    plan_ready: Mutex<(bool, usize)>, // (ready, active_workers_allowed)
    plan_cv: Condvar,
}

#[allow(clippy::too_many_arguments)]
fn calling_thread_c0<W: Write>(
    c0_dec: &mut DirectDecoder,
    c0_roll: &mut Vec<u8>,
    padded: &[u8],
    body: usize,
    data_len: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
    cap: usize,
    cfg: W6PipeConfig,
    sink: &mut W,
    shared: &Mutex<StreamState>,
    worker_cv: &Condvar,
    writer_cv: &Condvar,
) {
    let mut cur_bp = body as u64 * 8;
    let mut cur_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut win_out: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut cur_hist = 0usize;
    let mut hist_out = 0usize;
    let mut c0_crc = crc32fast::Hasher::new();
    let mut c0_out = 0u64;

    loop {
        let next_stop = {
            let mut st = shared.lock().unwrap();
            if st.fatal.is_some() {
                st.c0_active = false;
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                return;
            }
            while let Some(next_q) = st.commit_queue.front() {
                if next_q.start_bp < cur_bp {
                    let mut skipped = st.commit_queue.pop_front().unwrap();
                    if skipped.is_rf_flight {
                        st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                    }
                    if let Some(Ok(sl)) = skipped.done.take() {
                        st.free_tok_pool.push(sl);
                    }
                    st.fp_recoveries += 1;
                } else {
                    break;
                }
            }
            let n = st.starts.len() - 1;
            while st.next_p1_idx < n && st.starts[st.next_p1_idx] < cur_bp {
                st.next_p1_idx += 1;
                st.fp_recoveries += 1;
            }
            let next_bp = if let Some(next_q) = st.commit_queue.front() {
                next_q.start_bp
            } else if st.next_p1_idx < n {
                st.starts[st.next_p1_idx]
            } else {
                u64::MAX
            };
            if cur_bp > (body as u64 * 8) && cur_bp == next_bp {
                st.c0_active = false;
                std::mem::swap(&mut st.prev_win, &mut cur_win);
                st.cur_hist = cur_hist;
                st.member_crc.combine(&c0_crc);
                st.member_out_bytes += c0_out;
                st.member_tail_bytes += c0_out;
                st.direct_c0_chunks += 1;
                st.extinct_chunks += 1;
                st.chunks_kept += 1;
                st.next_seq = 1;
                st.next_write_seq = 1;
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                return;
            }
            if next_bp < u64::MAX {
                next_bp
            } else if st.bounded_by_candidate && (st.provisional_body_end as u64) * 8 > cur_bp {
                (st.provisional_body_end as u64) * 8
            } else {
                u64::MAX
            }
        };
        let stop_opt = if next_stop < u64::MAX { Some(next_stop) } else { None };
        let res = c0_dec.decode_stream_direct(
            padded,
            body_end,
            cur_bp,
            stop_opt,
            c0_roll,
            &cur_win,
            cur_hist,
            &mut win_out,
            &mut hist_out,
            sink,
            None,
        );
        match res {
            Ok(DirectOutcome::HitSplit { .. }) => unreachable!("no SplitHook supplied"),
            Err(e) => {
                let mut st = shared.lock().unwrap();
                st.c0_active = false;
                st.fatal = Some(e);
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                return;
            }
            Ok(DirectOutcome::Eof { out_len, end_bp, crc32, .. }) => {
                let ch = crc32fast::Hasher::new_with_initial_len(crc32, out_len as u64);
                c0_crc.combine(&ch);
                c0_out += out_len as u64;
                let mut st = shared.lock().unwrap();
                st.c0_active = false;
                st.member_done_dispatch = true;
                st.member_finished = true;
                st.member_end_bitpos = Some(end_bp);
                while let Some(mut later) = st.commit_queue.pop_front() {
                    if later.is_rf_flight {
                        st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                    }
                    if let Some(Ok(sl)) = later.done.take() {
                        st.free_tok_pool.push(sl);
                    }
                }
                st.member_crc.combine(&c0_crc);
                st.member_out_bytes += c0_out;
                st.member_tail_bytes += c0_out;
                st.direct_c0_chunks += 1;
                st.extinct_chunks += 1;
                st.chunks_kept += 1;
                st.next_seq = 1;
                st.next_write_seq = 1;
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                return;
            }
            Ok(DirectOutcome::Stopped { out_len, end_bp, crc32 }) => {
                let ch = crc32fast::Hasher::new_with_initial_len(crc32, out_len as u64);
                c0_crc.combine(&ch);
                c0_out += out_len as u64;
                std::mem::swap(&mut cur_win, &mut win_out);
                cur_hist = hist_out;
                cur_bp = end_bp;

                let extend_info = {
                    let mut st = shared.lock().unwrap();
                    if st.fatal.is_some() {
                        st.c0_active = false;
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        return;
                    }
                    while let Some(next_q) = st.commit_queue.front() {
                        if next_q.start_bp < end_bp {
                            let mut skipped = st.commit_queue.pop_front().unwrap();
                            if skipped.is_rf_flight {
                                st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                            }
                            if let Some(Ok(sl)) = skipped.done.take() {
                                st.free_tok_pool.push(sl);
                            }
                            st.fp_recoveries += 1;
                        } else {
                            break;
                        }
                    }
                    let n = st.starts.len() - 1;
                    while st.next_p1_idx < n && st.starts[st.next_p1_idx] < end_bp {
                        st.next_p1_idx += 1;
                        st.fp_recoveries += 1;
                    }
                    let next_bp = if let Some(next_q) = st.commit_queue.front() {
                        next_q.start_bp
                    } else if st.next_p1_idx < n {
                        st.starts[st.next_p1_idx]
                    } else {
                        u64::MAX
                    };
                    if end_bp == next_bp {
                        st.c0_active = false;
                        std::mem::swap(&mut st.prev_win, &mut cur_win);
                        st.cur_hist = cur_hist;
                        st.member_crc.combine(&c0_crc);
                        st.member_out_bytes += c0_out;
                        st.member_tail_bytes += c0_out;
                        st.direct_c0_chunks += 1;
                        st.extinct_chunks += 1;
                        st.chunks_kept += 1;
                        st.next_seq = 1;
                        st.next_write_seq = 1;
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        return;
                    } else if next_bp == u64::MAX && st.bounded_by_candidate {
                        let resume_byte = st.provisional_body_end.max((end_bp / 8) as usize);
                        let skip_cand_upto = st
                            .next_header_candidate
                            .map(|c| c.saturating_add(1))
                            .unwrap_or(0)
                            .max(resume_byte.saturating_add(8));
                        Some((resume_byte, skip_cand_upto))
                    } else {
                        None
                    }
                };
                if let Some((resume_byte, skip_cand_upto)) = extend_info {
                    let next_plan = run_find_chunks_after(
                        cfg, padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads,
                    );
                    let mut st = shared.lock().unwrap();
                    let st_ref = &mut *st;
                    let added = append_chunk_plan(
                        &mut st_ref.starts,
                        &mut st_ref.provisional_body_end,
                        &mut st_ref.bounded_by_candidate,
                        &mut st_ref.next_header_candidate,
                        next_plan,
                    );
                    st.chunks_found += added;
                    let n = st.starts.len() - 1;
                    if !st.member_finished && st.next_p1_idx < n {
                        st.member_done_dispatch = false;
                    }
                    signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn calling_thread_loop<W: Write>(
    padded: &[u8],
    data_len: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
    cap: usize,
    cfg: W6PipeConfig,
    sink: &mut W,
    shared: &Mutex<StreamState>,
    worker_cv: &Condvar,
    writer_cv: &Condvar,
) {
    let mut pending_item: Option<PipeItem> = None;
    loop {
        let item = if let Some(it) = pending_item.take() {
            it
        } else {
            let mut st = shared.lock().unwrap();
            loop {
                if st.fatal.is_some() {
                    break PipeItem::Done;
                }
                let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                let (act, _) = drain_commits(&mut st, None, cfg.sftok.handoff_prio(), cap);
                match act {
                    DrainAction::ContinueFront(slot, stop_bp) => {
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        break PipeItem::ContinueFront(slot, stop_bp);
                    }
                    DrainAction::ExtendPlan(resume_byte, skip_cand_upto) => {
                        signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                        break PipeItem::ExtendPlan(resume_byte, skip_cand_upto);
                    }
                    DrainAction::None => {}
                }
                if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                    signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                }
                if st.fatal.is_some() {
                    signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
                    break PipeItem::Done;
                }
                if !st.writing {
                    let seq = st.next_write_seq;
                    if let Some(job) = st.write_map.remove(&seq) {
                        st.writing = true;
                        break PipeItem::Write(job);
                    }
                }
                if let Some(it) = take_next_replay(&mut st, cap) {
                    break it;
                }
                if let Some(it) = take_next_p1(&mut st, cfg, threads) {
                    break it;
                }
                if pipe_all_done(&st, cap) {
                    break PipeItem::Done;
                }
                st.writer_waiting = true;
                st.cv_waits += 1;
                st = if cfg.split_cv {
                    writer_cv.wait(st).unwrap()
                } else {
                    worker_cv.wait(st).unwrap()
                };
                st.writer_waiting = false;
            }
        };

        match item {
            PipeItem::Done => break,
            PipeItem::Write(mut job) => {
                let mut write_res = Ok(());
                if job.prefix_len > 0 {
                    write_res = sink.write_all(&job.out_buf[..job.prefix_len]);
                }
                if write_res.is_ok() && job.tail_len > 0 {
                    write_res = sink.write_all(&job.tail_buf[WINDOW..WINDOW + job.tail_len]);
                }
                let mut st = shared.lock().unwrap();
                st.writing = false;
                if write_res.is_err() {
                    st.fatal = Some("sink write failed");
                } else {
                    let total_chunk = (job.prefix_len + job.tail_len) as u64;
                    let chunk_h = crc32fast::Hasher::new_with_initial_len(job.crc, total_chunk);
                    st.member_crc.combine(&chunk_h);
                    st.member_out_bytes += total_chunk;
                    st.next_write_seq += 1;
                }
                if job.has_out_buf {
                    job.out_buf.clear();
                    st.free_out_pool.push(job.out_buf);
                }
                if !job.tail_buf.is_empty() {
                    st.free_tail_pool.push(job.tail_buf);
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::ExtendPlan(resume_byte, skip_cand_upto) => {
                let next_plan = run_find_chunks_after(
                    cfg, padded, resume_byte, skip_cand_upto, data_len, chunk_bytes, threads,
                );
                let mut st = shared.lock().unwrap();
                if st.fatal.is_none() {
                    let st_ref = &mut *st;
                    let added = append_chunk_plan(
                        &mut st_ref.starts,
                        &mut st_ref.provisional_body_end,
                        &mut st_ref.bounded_by_candidate,
                        &mut st_ref.next_header_candidate,
                        next_plan,
                    );
                    st.chunks_found += added;
                    let n = st.starts.len() - 1;
                    if !st.member_finished && st.next_p1_idx < n {
                        st.member_done_dispatch = false;
                    }
                }
                st.extending_plan = false;
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::ContinueFront(mut slot, stop_bp) => {
                let prev_bp = slot.tok.end_bitpos;
                let r = run_slot_continue(&mut slot, padded, body_end, stop_bp, cfg.sftok);
                let mut st = shared.lock().unwrap();
                st.continuing_front = false;
                let mut start_bp_opt = None;
                match r {
                    Ok(()) => {
                        if !slot.tok.finished && slot.tok.end_bitpos <= prev_bp {
                            st.fatal = Some("chunk chaining made no progress");
                            st.free_tok_pool.push(slot);
                        } else if let Some(front) = st.commit_queue.front_mut() {
                            start_bp_opt = Some(front.start_bp);
                            front.done = Some(Ok(slot));
                        } else {
                            st.free_tok_pool.push(slot);
                        }
                    }
                    Err(e) => {
                        st.fatal = Some(e);
                        st.free_tok_pool.push(slot);
                    }
                }
                if cfg.l2_affinity && start_bp_opt.is_some() && st.fatal.is_none() {
                    let (act, mseq) = drain_commits(&mut st, start_bp_opt, cfg.sftok.handoff_prio(), cap);
                    match act {
                        DrainAction::ContinueFront(sl, nb) => {
                            pending_item = Some(PipeItem::ContinueFront(sl, nb));
                        }
                        DrainAction::ExtendPlan(rb, sc) => {
                            pending_item = Some(PipeItem::ExtendPlan(rb, sc));
                        }
                        DrainAction::None => {
                            if let Some(seq) = mseq {
                                if let Some(it) = take_preferred_replay(&mut st, cap, seq) {
                                    st.affinity_hits += 1;
                                    pending_item = Some(it);
                                }
                            }
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::Replay(rjob, out_buf) => {
                let seq = rjob.seq;
                let need_handoff = rjob.needs_window_handoff;
                let rf_flight = rjob.is_rf_flight;
                let (slot, mut out_buf, prefix_len, tail_buf, tail_len, out_win, final_r) =
                    run_replay_item(rjob, out_buf);
                let mut st = shared.lock().unwrap();
                st.free_tok_pool.push(slot);
                if rf_flight {
                    st.in_flight_rf = st.in_flight_rf.saturating_sub(1);
                }
                if need_handoff {
                    if let Some((nw, nh)) = out_win {
                        st.prev_win = nw;
                        st.cur_hist = nh;
                    }
                    st.waiting_rf_window = false;
                }
                match final_r {
                    Ok(crc) => {
                        st.write_map.insert(
                            seq,
                            WriteJob {
                                out_buf,
                                has_out_buf: true,
                                prefix_len,
                                tail_buf,
                                tail_len,
                                crc,
                            },
                        );
                    }
                    Err(e) => {
                        st.fatal = Some(e);
                        out_buf.clear();
                        st.free_out_pool.push(out_buf);
                        if !tail_buf.is_empty() {
                            st.free_tail_pool.push(tail_buf);
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
            PipeItem::StartP1(start_bp, stop_bp, mut slot, is_rf) => {
                let r = run_slot_start(&mut slot, padded, body_end, start_bp, stop_bp, is_rf, cfg.sftok);
                let mut st = shared.lock().unwrap();
                let mut completed_ok = false;
                if let Some(entry) = st
                    .commit_queue
                    .iter_mut()
                    .find(|e| e.start_bp == start_bp && e.done.is_none())
                {
                    match r {
                        Ok(()) => {
                            entry.done = Some(Ok(slot));
                            completed_ok = true;
                        }
                        Err(e) => {
                            entry.done = Some(Err(e));
                            st.free_tok_pool.push(slot);
                        }
                    }
                } else {
                    st.free_tok_pool.push(slot);
                }
                if cfg.l2_affinity && completed_ok && st.fatal.is_none() {
                    let (act, mseq) = drain_commits(&mut st, Some(start_bp), cfg.sftok.handoff_prio(), cap);
                    match act {
                        DrainAction::ContinueFront(sl, nb) => {
                            pending_item = Some(PipeItem::ContinueFront(sl, nb));
                        }
                        DrainAction::ExtendPlan(rb, sc) => {
                            pending_item = Some(PipeItem::ExtendPlan(rb, sc));
                        }
                        DrainAction::None => {
                            if let Some(seq) = mseq {
                                if let Some(it) = take_preferred_replay(&mut st, cap, seq) {
                                    st.affinity_hits += 1;
                                    pending_item = Some(it);
                                }
                            }
                        }
                    }
                }
                signal_state_change(&mut st, cfg, cap, worker_cv, writer_cv);
            }
        }
    }
}

fn make_initial_stream_state(
    starts: Vec<u64>,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
    next_header_candidate: Option<usize>,
    c0_active: bool,
    cap: usize,
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    free_tail_pool: Vec<Vec<u8>>,
) -> StreamState {
    let n_init = starts.len() - 1;
    StreamState {
        starts,
        provisional_body_end,
        bounded_by_candidate,
        next_header_candidate,
        chunks_found: n_init,
        extending_plan: false,
        c0_active,
        waiting_rf_window: false,
        in_flight_rf: 0,
        next_p1_idx: if c0_active { 1 } else { 0 },
        member_done_dispatch: if c0_active { n_init <= 1 } else { n_init == 0 },
        commit_queue: VecDeque::with_capacity(cap),
        continuing_front: false,
        next_seq: 0,
        prev_win: vec![0u8; WINDOW].try_into().unwrap(),
        next_win: vec![0u8; WINDOW].try_into().unwrap(),
        cur_hist: 0,
        replay_queue: VecDeque::with_capacity(cap),
        write_map: BTreeMap::new(),
        next_write_seq: 0,
        writing: false,
        free_tok_pool,
        free_out_pool,
        free_tail_pool,
        member_crc: crc32fast::Hasher::new(),
        member_out_bytes: 0,
        member_prefix_bytes: 0,
        member_tail_bytes: 0,
        member_end_bitpos: None,
        member_finished: false,
        fatal: None,
        chunks_kept: 0,
        fp_recoveries: 0,
        extinct_chunks: 0,
        extinct_by_stored: 0,
        direct_c0_chunks: 0,
        ringfree_chunks: 0,
        tok_bytes: 0,
        bt_calls: 0,
        bt_extinct: 0,
        bt_aborted: 0,
        bt_cmds_visited: 0,
        bt_bytes_walked: 0,
        late_extinct: 0,
        phi_ready_hits: 0,
        rf_waits: 0,
        idle_workers: 0,
        writer_waiting: false,
        cv_waits: 0,
        cv_wakes: 0,
        notify_all_calls: 0,
        affinity_hits: 0,
        worker_us: Vec::new(),
    }
}

/// Strict `t`-thread W6 streaming decoder supporting both `&[u8]` and `Arc<[u8]>` (for `W6-M2c`).
pub fn decode_stream_w6(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    cfg: W6PipeConfig,
    sink: impl Write,
    scratch: &mut W6StreamScratch,
) -> Result<W6RunStats, Err> {
    if cfg.persistent_pool {
        let arc: Arc<[u8]> = Arc::from(&padded[..data_len.saturating_add(IN_PAD).min(padded.len())]);
        return decode_stream_w6_arc(arc, data_len, threads, chunk_bytes, cap, cfg, sink, scratch);
    }
    decode_stream_w6_impl(padded, None, data_len, threads, chunk_bytes, cap, cfg, sink, scratch)
}

pub fn decode_stream_w6_arc(
    padded_arc: Arc<[u8]>,
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    cfg: W6PipeConfig,
    sink: impl Write,
    scratch: &mut W6StreamScratch,
) -> Result<W6RunStats, Err> {
    let slice_ptr = Arc::clone(&padded_arc);
    decode_stream_w6_impl(&slice_ptr, Some(padded_arc), data_len, threads, chunk_bytes, cap, cfg, sink, scratch)
}

#[allow(clippy::too_many_arguments)]
fn decode_stream_w6_impl(
    padded: &[u8],
    padded_arc: Option<Arc<[u8]>>,
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    cfg: W6PipeConfig,
    mut sink: impl Write,
    scratch: &mut W6StreamScratch,
) -> Result<W6RunStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let cap = cap.max(1);

    let mut stats = W6RunStats {
        cap,
        ..W6RunStats::default()
    };

    if scratch.rewind != Some(cfg.rewind) {
        scratch.free_tok_pool.clear();
        scratch.rewind = Some(cfg.rewind);
    }
    while scratch.free_tok_pool.len() < cap {
        scratch.free_tok_pool.push(TokenSlot::new(cfg.rewind));
    }
    while scratch.free_out_pool.len() < cap {
        scratch.free_out_pool.push(Vec::new());
    }
    let mut free_tok_pool = std::mem::take(&mut scratch.free_tok_pool);
    let mut free_out_pool = std::mem::take(&mut scratch.free_out_pool);
    let mut free_tail_pool = std::mem::take(&mut scratch.free_tail_pool);
    let mut extra_tok = free_tok_pool.split_off(cap);
    let mut extra_out = free_out_pool.split_off(cap);

    let mut worker_us_all: Vec<u64> = Vec::new();
    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;

        // Branch 1: W6-M2c persistent worker pool ablation.
        if cfg.persistent_pool {
            let t_f = Instant::now();
            let plan = run_find_chunks(cfg, padded, body, data_len, chunk_bytes, threads);
            stats.finder_us += t_f.elapsed().as_micros() as u64;
            let n_init = plan.starts.len() - 1;
            let spawned = if cfg.cap_workers && !plan.bounded_by_candidate {
                threads.min(cap).min(n_init).saturating_sub(1)
            } else {
                threads.min(cap).saturating_sub(1)
            };
            stats.spawned_workers_max = stats.spawned_workers_max.max(spawned);
            if scratch
                .persistent_pool
                .as_ref()
                .map(|p| p.num_workers < spawned)
                .unwrap_or(true)
            {
                scratch.persistent_pool = if spawned > 0 {
                    Some(PersistentPool::new(spawned))
                } else {
                    None
                };
            }
            let shared = Arc::new(Mutex::new(make_initial_stream_state(
                plan.starts,
                plan.provisional_body_end,
                plan.bounded_by_candidate,
                plan.next_header_candidate,
                cfg.zero_copy_c0,
                cap,
                std::mem::take(&mut free_tok_pool),
                std::mem::take(&mut free_out_pool),
                std::mem::take(&mut free_tail_pool),
            )));
            let worker_cv = Arc::new(Condvar::new());
            let writer_cv = Arc::new(Condvar::new());
            let active_pool_workers = scratch
                .persistent_pool
                .as_ref()
                .map(|p| p.num_workers)
                .unwrap_or(0);
            let done = Arc::new((Mutex::new(active_pool_workers), Condvar::new()));
            if let Some(pool) = scratch.persistent_pool.as_mut() {
                let arc_in = padded_arc
                    .as_ref()
                    .map(Arc::clone)
                    .unwrap_or_else(|| Arc::from(&padded[..data_len + IN_PAD]));
                pool.dispatch(PoolJob {
                    epoch: 0,
                    padded: arc_in,
                    data_len,
                    body_end,
                    chunk_bytes,
                    threads,
                    cap,
                    cfg,
                    shared: Arc::clone(&shared),
                    worker_cv: Arc::clone(&worker_cv),
                    writer_cv: Arc::clone(&writer_cv),
                    done: Arc::clone(&done),
                });
            }
            if cfg.zero_copy_c0 {
                let t_c0 = Instant::now();
                let c0_dec = scratch.c0_dec.get_or_insert_with(DirectDecoder::new);
                if scratch.c0_roll.len() < ROLL_CAP {
                    scratch.c0_roll.resize(ROLL_CAP, 0);
                }
                calling_thread_c0(
                    c0_dec,
                    &mut scratch.c0_roll,
                    padded,
                    body,
                    data_len,
                    body_end,
                    chunk_bytes,
                    threads,
                    cap,
                    cfg,
                    &mut sink,
                    &shared,
                    &worker_cv,
                    &writer_cv,
                );
                stats.c0_us += t_c0.elapsed().as_micros() as u64;
            }
            calling_thread_loop(
                padded,
                data_len,
                body_end,
                chunk_bytes,
                threads,
                cap,
                cfg,
                &mut sink,
                &shared,
                &worker_cv,
                &writer_cv,
            );
            {
                let (dlk, dcv) = &*done;
                let mut rem = dlk.lock().unwrap();
                while *rem > 0 {
                    rem = dcv.wait(rem).unwrap();
                }
            }
            if let Some(pool) = scratch.persistent_pool.as_mut() {
                pool.clear_job();
            }
            let st = Arc::try_unwrap(shared)
                .ok()
                .expect("pool workers finished")
                .into_inner()
                .unwrap();
            if let Some(e) = st.fatal {
                return Err(e);
            }
            let end_bitpos = st.member_end_bitpos.ok_or("unexpected EOF")?;
            let end_byte = verify_deflate_end_bounded(end_bitpos, body, data_len)?;
            let got_crc = st.member_crc.clone().finalize();
            pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, st.member_out_bytes as u32)?;
            accumulate_stats(&mut stats, &mut worker_us_all, &st, got_crc);
            free_tok_pool = st.free_tok_pool;
            free_out_pool = st.free_out_pool;
            free_tail_pool = st.free_tail_pool;
            continue;
        }

        // Branch 2: Single fused `std::thread::scope` per member (W6-M2).
        if cfg.fused_scope && threads > 1 && body_end.saturating_sub(body) > chunk_bytes {
            let t_f = Instant::now();
            let first_scan_from = body.saturating_add(8);
            let first_scan_end = body.saturating_add(8).saturating_add(chunk_bytes).min(data_len);
            let mut dec0 = HeaderDecoder::default();
            let (first_cand, first_end) = if first_scan_from < first_scan_end {
                if let Some(c) = scan_member_header_range(
                    &mut dec0,
                    padded,
                    data_len,
                    first_scan_from,
                    first_scan_end,
                    None,
                ) {
                    (Some(c), c.saturating_sub(8))
                } else {
                    (None, body_end)
                }
            } else {
                (None, body_end)
            };

            let n_max = ((first_end.saturating_sub(body)) + chunk_bytes - 1) / chunk_bytes;
            let spawned_workers = if cfg.cap_workers {
                threads.min(cap).min(n_max.max(1)).saturating_sub(1)
            } else {
                threads.min(cap).saturating_sub(1)
            };
            stats.spawned_workers_max = stats.spawned_workers_max.max(spawned_workers);

            let scan_start = body.saturating_add(chunk_bytes).min(data_len);
            let scan_end = data_len;
            let stripe = 262_144usize;
            let header_stripes = if first_cand.is_some() || scan_start >= scan_end {
                0
            } else {
                ((scan_end - scan_start) + stripe - 1) / stripe
            };
            let fcfg = FinderConfig {
                dyn_budget_bytes: cfg.dyn_budget_bytes,
                stored_probe_bytes: 65_544,
                member_aware: true,
            };
            let fstate = FusedFinderState {
                first_scan_done: first_cand.is_some(),
                bounded_by_candidate: first_cand.is_some(),
                next_header_candidate: first_cand,
                found_min_header: AtomicUsize::new(first_cand.unwrap_or(usize::MAX)),
                header_stripes,
                header_next: AtomicUsize::new(0),
                header_rem: AtomicUsize::new(spawned_workers),
                scan_start,
                scan_end,
                block_next: AtomicUsize::new(1),
                block_rem: AtomicUsize::new(0),
                block_found: Mutex::new(Vec::new()),
                plan_ready: Mutex::new((false, spawned_workers)),
                plan_cv: Condvar::new(),
            };
            // Pre-build StreamState placeholder wrapped in Option? Even cleaner: initialize directly
            // with dummy starts and swap in final plan once finder finishes (still single scope!).
            let shared = Mutex::new(make_initial_stream_state(
                vec![body as u64 * 8, u64::MAX],
                first_end,
                first_cand.is_some(),
                first_cand,
                cfg.zero_copy_c0,
                cap,
                std::mem::take(&mut free_tok_pool),
                std::mem::take(&mut free_out_pool),
                std::mem::take(&mut free_tail_pool),
            ));
            let worker_cv = Condvar::new();
            let writer_cv = Condvar::new();
            let lut = global_lut16_nib();
            let mut finder_us_member = 0u64;
            let mut c0_us_member = 0u64;

            // Step A: parallel header scan (unless first window already hit).
            let need_header_phase = !fstate.first_scan_done && header_stripes > 0;
            let phase = Mutex::new((if need_header_phase { 0u8 } else { 1u8 }, 1usize, first_end));
            let phase_cv = Condvar::new();

            std::thread::scope(|sc| {

                if !need_header_phase {
                    let n_eff = ((first_end.saturating_sub(body)) + chunk_bytes - 1) / chunk_bytes;
                    let mut bf = fstate.block_found.lock().unwrap();
                    bf.resize(n_eff.max(1), None);
                    bf[0] = Some(body as u64 * 8);
                    drop(bf);
                    fstate.block_rem.store(n_eff.saturating_sub(1), Ordering::Release);
                    *phase.lock().unwrap() = (1, n_eff, first_end);
                }

                for wid in 0..spawned_workers {
                    let fstate_r = &fstate;
                    let phase_r = &phase;
                    let phase_cv_r = &phase_cv;
                    let shared_r = &shared;
                    let wcv = &worker_cv;
                    let rcv = &writer_cv;
                    sc.spawn(move || {
                        let t_start = Instant::now();
                        let mut hdec = HeaderDecoder::default();
                        // Phase 0: parallel `1f 8b 08` scan.
                        if need_header_phase {
                            loop {
                                let s_idx = fstate_r.header_next.fetch_add(1, Ordering::Relaxed);
                                if s_idx >= fstate_r.header_stripes {
                                    break;
                                }
                                let lo = fstate_r.scan_start + s_idx * stripe;
                                if lo >= fstate_r.found_min_header.load(Ordering::Relaxed) {
                                    break;
                                }
                                let s_hi = (lo + stripe).min(fstate_r.scan_end);
                                let _ = scan_member_header_range(
                                    &mut hdec,
                                    padded,
                                    data_len,
                                    lo,
                                    s_hi,
                                    Some(&fstate_r.found_min_header),
                                );
                            }
                            if fstate_r.header_rem.fetch_sub(1, Ordering::AcqRel) == 1 {
                                let _g = phase_r.lock().unwrap();
                                phase_cv_r.notify_all();
                            }
                            // Wait for thread 0 to finalize header bound & publish `n_eff`.
                            let mut pg = phase_r.lock().unwrap();
                            while pg.0 == 0 {
                                pg = phase_cv_r.wait(pg).unwrap();
                            }
                        }

                        // Phase 1: parallel block discovery (`W6-M4` SWAR or repaired scalar).
                        let (n_eff, final_end) = {
                            let pg = phase_r.lock().unwrap();
                            (pg.1, pg.2)
                        };
                        if n_eff > 1 {
                            loop {
                                let k = fstate_r.block_next.fetch_add(1, Ordering::Relaxed);
                                if k >= n_eff {
                                    break;
                                }
                                let from = (body + k * chunk_bytes) as u64 * 8;
                                let to = ((body + (k + 1) * chunk_bytes).min(final_end)) as u64 * 8;
                                let bp = if cfg.swar_finder {
                                    find_block_swar(lut, &mut hdec, raw, from, to, final_end, fcfg)
                                } else {
                                    upigz_w5_candidate::repairs::repaired_finder::find_block_repaired(
                                        lut, &mut hdec, raw, from, to, final_end, fcfg,
                                    )
                                };
                                fstate_r.block_found.lock().unwrap()[k] = bp;
                                if fstate_r.block_rem.fetch_sub(1, Ordering::AcqRel) == 1 {
                                    let _g = fstate_r.plan_ready.lock().unwrap();
                                    fstate_r.plan_cv.notify_all();
                                }
                            }
                        }

                        // Wait for thread 0 to install final ChunkPlan and worker cap.
                        let allowed = {
                            let mut g = fstate_r.plan_ready.lock().unwrap();
                            while !g.0 {
                                g = fstate_r.plan_cv.wait(g).unwrap();
                            }
                            g.1
                        };
                        if wid >= allowed {
                            return;
                        }

                        // Phase 2: standard W6 decode/replay pipeline inside the SAME scope.
                        worker_loop_body(
                            padded,
                            data_len,
                            body_end,
                            chunk_bytes,
                            threads,
                            cap,
                            cfg,
                            shared_r,
                            wcv,
                            rcv,
                        );
                        let elapsed = t_start.elapsed().as_micros() as u64;
                        shared_r.lock().unwrap().worker_us.push(elapsed);
                    });
                }

                // Calling thread participates in header scan (if needed).
                let (final_end, bounded_by_cand, next_hdr_cand) = if need_header_phase {
                    let mut hdec = HeaderDecoder::default();
                    loop {
                        let s_idx = fstate.header_next.fetch_add(1, Ordering::Relaxed);
                        if s_idx >= fstate.header_stripes {
                            break;
                        }
                        let lo = fstate.scan_start + s_idx * stripe;
                        if lo >= fstate.found_min_header.load(Ordering::Relaxed) {
                            break;
                        }
                        let s_hi = (lo + stripe).min(fstate.scan_end);
                        let _ = scan_member_header_range(
                            &mut hdec,
                            padded,
                            data_len,
                            lo,
                            s_hi,
                            Some(&fstate.found_min_header),
                        );
                    }
                    let mut pg = phase.lock().unwrap();
                    while fstate.header_rem.load(Ordering::Acquire) > 0 {
                        pg = phase_cv.wait(pg).unwrap();
                    }
                    let mc = fstate.found_min_header.load(Ordering::Relaxed);
                    let (fe, bbc, nhc) = if mc < usize::MAX {
                        (mc.saturating_sub(8), true, Some(mc))
                    } else {
                        (body_end, false, None)
                    };
                    let n_eff = ((fe.saturating_sub(body)) + chunk_bytes - 1) / chunk_bytes;
                    let mut bf = fstate.block_found.lock().unwrap();
                    bf.resize(n_eff.max(1), None);
                    bf[0] = Some(body as u64 * 8);
                    drop(bf);
                    fstate.block_rem.store(n_eff.saturating_sub(1), Ordering::Release);
                    *pg = (1, n_eff, fe);
                    phase_cv.notify_all();
                    (fe, bbc, nhc)
                } else {
                    (first_end, fstate.bounded_by_candidate, fstate.next_header_candidate)
                };

                // Calling thread participates in block scan.
                let n_eff = phase.lock().unwrap().1;
                if n_eff > 1 {
                    let mut hdec = HeaderDecoder::default();
                    loop {
                        let k = fstate.block_next.fetch_add(1, Ordering::Relaxed);
                        if k >= n_eff {
                            break;
                        }
                        let from = (body + k * chunk_bytes) as u64 * 8;
                        let to = ((body + (k + 1) * chunk_bytes).min(final_end)) as u64 * 8;
                        let bp = if cfg.swar_finder {
                            find_block_swar(lut, &mut hdec, raw, from, to, final_end, fcfg)
                        } else {
                            upigz_w5_candidate::repairs::repaired_finder::find_block_repaired(
                                lut, &mut hdec, raw, from, to, final_end, fcfg,
                            )
                        };
                        fstate.block_found.lock().unwrap()[k] = bp;
                        fstate.block_rem.fetch_sub(1, Ordering::AcqRel);
                    }
                    let mut g = fstate.plan_ready.lock().unwrap();
                    while fstate.block_rem.load(Ordering::Acquire) > 0 {
                        g = fstate.plan_cv.wait(g).unwrap();
                    }
                }

                // Finalize ChunkPlan and release workers into Phase 2.
                let mut starts: Vec<u64> = fstate
                    .block_found
                    .lock()
                    .unwrap()
                    .iter()
                    .copied()
                    .flatten()
                    .collect();
                if starts.is_empty() {
                    starts.push(body as u64 * 8);
                }
                starts.push(u64::MAX);
                let n_init = starts.len() - 1;
                let allowed_workers = if cfg.cap_workers && !bounded_by_cand {
                    threads.min(cap).min(n_init).saturating_sub(1)
                } else {
                    spawned_workers
                };
                {
                    let mut st = shared.lock().unwrap();
                    st.starts = starts;
                    st.provisional_body_end = final_end;
                    st.bounded_by_candidate = bounded_by_cand;
                    st.next_header_candidate = next_hdr_cand;
                    st.chunks_found = n_init;
                    st.next_p1_idx = if cfg.zero_copy_c0 { 1 } else { 0 };
                    st.member_done_dispatch = if cfg.zero_copy_c0 { n_init <= 1 } else { n_init == 0 };
                }
                {
                    let mut g = fstate.plan_ready.lock().unwrap();
                    *g = (true, allowed_workers);
                    fstate.plan_cv.notify_all();
                }
                finder_us_member = t_f.elapsed().as_micros() as u64;

                if cfg.zero_copy_c0 {
                    let t_c0 = Instant::now();
                    let c0_dec = scratch.c0_dec.get_or_insert_with(DirectDecoder::new);
                    if scratch.c0_roll.len() < ROLL_CAP {
                        scratch.c0_roll.resize(ROLL_CAP, 0);
                    }
                    calling_thread_c0(
                        c0_dec,
                        &mut scratch.c0_roll,
                        padded,
                        body,
                        data_len,
                        body_end,
                        chunk_bytes,
                        threads,
                        cap,
                        cfg,
                        &mut sink,
                        &shared,
                        &worker_cv,
                        &writer_cv,
                    );
                    c0_us_member = t_c0.elapsed().as_micros() as u64;
                }

                calling_thread_loop(
                    padded,
                    data_len,
                    body_end,
                    chunk_bytes,
                    threads,
                    cap,
                    cfg,
                    &mut sink,
                    &shared,
                    &worker_cv,
                    &writer_cv,
                );
            });

            stats.finder_us += finder_us_member;
            stats.c0_us += c0_us_member;
            let st = shared.into_inner().unwrap();
            if let Some(e) = st.fatal {
                return Err(e);
            }
            let end_bitpos = st.member_end_bitpos.ok_or("unexpected EOF")?;
            let end_byte = verify_deflate_end_bounded(end_bitpos, body, data_len)?;
            let got_crc = st.member_crc.clone().finalize();
            pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, st.member_out_bytes as u32)?;
            accumulate_stats(&mut stats, &mut worker_us_all, &st, got_crc);
            free_tok_pool = st.free_tok_pool;
            free_out_pool = st.free_out_pool;
            free_tail_pool = st.free_tail_pool;
            continue;
        }

        // Branch 3: Separate Finder + per-member `std::thread::scope` (baseline / single-mechanism ablations).
        let t_f = Instant::now();
        let plan = run_find_chunks(cfg, padded, body, data_len, chunk_bytes, threads);
        stats.finder_us += t_f.elapsed().as_micros() as u64;
        let n_init = plan.starts.len() - 1;
        let spawned_workers = if cfg.cap_workers
            && (!plan.bounded_by_candidate
                || plan.provisional_body_end.saturating_sub(body) <= chunk_bytes)
        {
            threads.min(cap).min(n_init.max(1)).saturating_sub(1)
        } else {
            threads.min(cap).saturating_sub(1)
        };
        stats.spawned_workers_max = stats.spawned_workers_max.max(spawned_workers);

        let shared = Mutex::new(make_initial_stream_state(
            plan.starts,
            plan.provisional_body_end,
            plan.bounded_by_candidate,
            plan.next_header_candidate,
            cfg.zero_copy_c0,
            cap,
            std::mem::take(&mut free_tok_pool),
            std::mem::take(&mut free_out_pool),
            std::mem::take(&mut free_tail_pool),
        ));
        let worker_cv = Condvar::new();
        let writer_cv = Condvar::new();
        let mut c0_us_member = 0u64;

        std::thread::scope(|sc| {
            for _ in 0..spawned_workers {
                sc.spawn(|| {
                    let t_start = Instant::now();
                    worker_loop_body(
                        padded,
                        data_len,
                        body_end,
                        chunk_bytes,
                        threads,
                        cap,
                        cfg,
                        &shared,
                        &worker_cv,
                        &writer_cv,
                    );
                    let elapsed = t_start.elapsed().as_micros() as u64;
                    shared.lock().unwrap().worker_us.push(elapsed);
                });
            }
            if cfg.zero_copy_c0 {
                let t_c0 = Instant::now();
                let c0_dec = scratch.c0_dec.get_or_insert_with(DirectDecoder::new);
                if scratch.c0_roll.len() < ROLL_CAP {
                    scratch.c0_roll.resize(ROLL_CAP, 0);
                }
                calling_thread_c0(
                    c0_dec,
                    &mut scratch.c0_roll,
                    padded,
                    body,
                    data_len,
                    body_end,
                    chunk_bytes,
                    threads,
                    cap,
                    cfg,
                    &mut sink,
                    &shared,
                    &worker_cv,
                    &writer_cv,
                );
                c0_us_member = t_c0.elapsed().as_micros() as u64;
            }
            calling_thread_loop(
                padded,
                data_len,
                body_end,
                chunk_bytes,
                threads,
                cap,
                cfg,
                &mut sink,
                &shared,
                &worker_cv,
                &writer_cv,
            );
        });

        stats.c0_us += c0_us_member;
        let st = shared.into_inner().unwrap();
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bitpos = st.member_end_bitpos.ok_or("unexpected EOF")?;
        let end_byte = verify_deflate_end_bounded(end_bitpos, body, data_len)?;
        let got_crc = st.member_crc.clone().finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, st.member_out_bytes as u32)?;
        accumulate_stats(&mut stats, &mut worker_us_all, &st, got_crc);
        free_tok_pool = st.free_tok_pool;
        free_out_pool = st.free_out_pool;
        free_tail_pool = st.free_tail_pool;
    }

    if !worker_us_all.is_empty() {
        let max_u = *worker_us_all.iter().max().unwrap_or(&0);
        let sum_u: u64 = worker_us_all.iter().sum();
        let mean_u = sum_u / worker_us_all.len() as u64;
        stats.worker_max_us = max_u;
        stats.worker_mean_us = mean_u;
        stats.skew_ratio = if mean_u > 0 { max_u as f64 / mean_u as f64 } else { 1.0 };
    }

    free_tok_pool.append(&mut extra_tok);
    free_out_pool.append(&mut extra_out);
    scratch.free_tok_pool = free_tok_pool;
    scratch.free_out_pool = free_out_pool;
    scratch.free_tail_pool = free_tail_pool;
    Ok(stats)
}

fn accumulate_stats(stats: &mut W6RunStats, worker_us_all: &mut Vec<u64>, st: &StreamState, got_crc: u32) {
    stats.members += 1;
    stats.chunks_found += st.chunks_found;
    stats.chunks_kept += st.chunks_kept;
    stats.fp_recoveries += st.fp_recoveries;
    stats.extinct_chunks += st.extinct_chunks;
    stats.extinct_by_stored += st.extinct_by_stored;
    stats.direct_c0_chunks += st.direct_c0_chunks;
    stats.ringfree_chunks += st.ringfree_chunks;
    stats.cv_waits += st.cv_waits;
    stats.cv_wakes += st.cv_wakes;
    stats.notify_all_calls += st.notify_all_calls;
    stats.affinity_hits += st.affinity_hits;
    stats.out_bytes += st.member_out_bytes;
    stats.prefix_bytes += st.member_prefix_bytes;
    stats.tail_bytes += st.member_tail_bytes;
    stats.tok_bytes += st.tok_bytes;
    stats.bt_calls += st.bt_calls;
    stats.bt_extinct += st.bt_extinct;
    stats.bt_aborted += st.bt_aborted;
    stats.bt_cmds_visited += st.bt_cmds_visited;
    stats.bt_bytes_walked += st.bt_bytes_walked;
    stats.late_extinct += st.late_extinct;
    stats.phi_ready_hits += st.phi_ready_hits;
    stats.rf_waits += st.rf_waits;
    stats.crc32_last = got_crc;
    worker_us_all.extend_from_slice(&st.worker_us);
}

#[cfg(test)]
mod sftok_pipe_tests {
    use super::*;

    #[test]
    fn selector_respects_c0_last_drain_tail_and_t_cap() {
        // Off never selects any chunk.
        for idx in 0..20 {
            assert!(!should_use_ringfree(SfTokPolicy::Off, idx, 20, 4, false));
        }
        // LastOnly selects only idx == n-1 when not bounded_by_candidate.
        assert!(!should_use_ringfree(SfTokPolicy::LastOnlyDirect, 0, 1, 4, false));
        assert!(!should_use_ringfree(SfTokPolicy::LastOnlyDirect, 5, 10, 4, false));
        assert!(should_use_ringfree(SfTokPolicy::LastOnlyDirect, 9, 10, 4, false));
        assert!(!should_use_ringfree(SfTokPolicy::LastOnlyDirect, 9, 10, 4, true));
        // Selective: never C0, keeps (t-2) drain-tail chunks on BridgePhi, clamps t <= 10.
        assert!(!should_use_ringfree(SfTokPolicy::SelectiveDirect, 0, 12, 4, false));
        assert!(should_use_ringfree(SfTokPolicy::SelectiveDirect, 4, 12, 4, false));
        assert!(should_use_ringfree(SfTokPolicy::SelectiveDirect, 8, 12, 4, false));
        assert!(!should_use_ringfree(SfTokPolicy::SelectiveDirect, 9, 12, 4, false));
        assert!(!should_use_ringfree(SfTokPolicy::SelectiveDirect, 10, 12, 4, false));
        assert!(should_use_ringfree(SfTokPolicy::SelectiveDirect, 11, 12, 4, false));
        // At t = 20 (> 10), interior chunks disabled (only last chunk when unbounded).
        assert!(!should_use_ringfree(SfTokPolicy::SelectiveSlab, 20, 40, 20, false));
        assert!(should_use_ringfree(SfTokPolicy::SelectiveSlab, 39, 40, 20, false));
        // AllSpec: never C0, selects all speculative chunks idx >= 1 regardless of thread count.
        assert!(!should_use_ringfree(SfTokPolicy::AllSpecDirect, 0, 12, 4, false));
        assert!(!should_use_ringfree(SfTokPolicy::AllSpecSlab, 0, 12, 20, true));
        for idx in 1..12 {
            assert!(should_use_ringfree(SfTokPolicy::AllSpecDirect, idx, 12, 4, false));
            assert!(should_use_ringfree(SfTokPolicy::AllSpecSlab, idx, 12, 20, true));
        }
    }

    #[test]
    fn phase2_selectors_respect_wave0_drain_tail_and_inflight_cap() {
        // EvenHalf: C0=false, idx=1=false (BridgePhi leads wave 0), even idx>=2=true, last unbounded=true.
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 0, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 1, 12, 4, false, 0));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 2, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 3, 12, 4, false, 0));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 11, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, 11, 12, 4, true, 0));

        // SelPrio matches Selective selector exactly and sets handoff_prio=true.
        assert!(SfTokPolicy::Probe384kSelPrio.handoff_prio());
        assert!(!SfTokPolicy::Probe384kSelective.handoff_prio());
        for idx in 0..12 {
            assert_eq!(
                should_use_ringfree_ex(SfTokPolicy::Probe384kSelPrio, idx, 12, 4, false, 0),
                should_use_ringfree_ex(SfTokPolicy::Probe384kSelective, idx, 12, 4, false, 0)
            );
        }

        // InFlight1: t=4, n=12 => drain_start = 12 - 3 = 9; interior RF requires idx>=2, idx<9, in_flight_rf==0.
        assert!(SfTokPolicy::Probe384kInFlight1.handoff_prio());
        assert_eq!(SfTokPolicy::Probe384kInFlight1Late.late_mode(), 3);
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 1, 12, 4, false, 0));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 2, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 2, 12, 4, false, 1));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 8, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 9, 12, 4, false, 0));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 11, 12, 4, false, 1));
        // Short file n <= t + 2 disables interior RF.
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 2, 6, 4, false, 0));
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1, 5, 6, 4, false, 0));

        // InFlight1W1 allows idx=1 when in_flight_rf==0.
        assert!(should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1W1, 1, 12, 4, false, 0));
        assert!(!should_use_ringfree_ex(SfTokPolicy::Probe384kInFlight1W1, 1, 12, 4, false, 1));

        // Iter3 compositions: ehalf_late and sel_late match base selectors with handoff_prio=true and late_mode=3.
        assert!(SfTokPolicy::Probe384kEvenHalfLate.handoff_prio());
        assert_eq!(SfTokPolicy::Probe384kEvenHalfLate.late_mode(), 3);
        assert!(SfTokPolicy::Probe384kSelLate.handoff_prio());
        assert_eq!(SfTokPolicy::Probe384kSelLate.late_mode(), 3);
        for idx in 0..12 {
            assert_eq!(
                should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalfLate, idx, 12, 4, false, 0),
                should_use_ringfree_ex(SfTokPolicy::Probe384kEvenHalf, idx, 12, 4, false, 0)
            );
            assert_eq!(
                should_use_ringfree_ex(SfTokPolicy::Probe384kSelLate, idx, 12, 4, false, 0),
                should_use_ringfree_ex(SfTokPolicy::Probe384kSelective, idx, 12, 4, false, 0)
            );
        }
    }
}
