//! Strict `t`-thread `pipelined_t` and `barrier` schedulers composing
//! `M3a-lin R192K` + `6A Direct-After-Death` + `L2` + `L983_FIX` + `PAD_LITS`
//! + optional `DIRECT_C0` folded directly inside the shared `Condvar` pipeline.
//! Zero `unsafe`, zero hidden `(t+1)`-th writer thread.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use crate::repairs::repaired_finder::{find_chunks_repaired, find_chunks_repaired_after, ChunkPlan, FinderConfig};
use upigz_integration_candidate::m3a::finder::IN_PAD;
use crate::repairs::repaired_gzip::{parse_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded};

use crate::highthread::fast_tables::Err;
use crate::highthread::tokens::{
    replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};

/// Strict `t`-thread parallel loop (calling thread acts as worker #0).
pub fn par_for_strict<F>(threads: usize, n: usize, f: F)
where
    F: Fn(usize) + Sync,
{
    if n == 0 {
        return;
    }
    let t = threads.max(1).min(n);
    if t == 1 {
        for i in 0..n {
            f(i);
        }
        return;
    }
    let next = AtomicUsize::new(0);
    let spawned = t - 1;
    std::thread::scope(|sc| {
        for _ in 0..spawned {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                f(i);
            });
        }
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            f(i);
        }
    });
}

#[derive(Default, Clone, Debug)]
pub struct RunStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub extinct_chunks: usize,
    pub extinct_by_stored: usize,
    pub direct_c0_chunks: usize,
    pub out_bytes: u64,
    pub prefix_bytes: u64,
    pub tail_bytes: u64,
    pub tok_bytes: u64,
    pub crc32_last: u32,
    pub cap: usize,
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
}

impl TokenSlot {
    fn new(rewind: RewindSize) -> Self {
        Self {
            dec: TokenDecoder::default(),
            tok: TokenStream::default(),
            ring: RingLinear::new(rewind),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }
}

#[derive(Default)]
pub struct W5StreamScratch {
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    free_tail_pool: Vec<Vec<u8>>,
    rewind: Option<RewindSize>,
}

struct PendingCommit {
    start_bp: u64,
    stop_bp: u64,
    is_direct_c0: bool,
    done: Option<Result<TokenSlot, Err>>,
}

struct ReplayJob {
    seq: u64,
    slot: TokenSlot,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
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
    tok_bytes: u64,
}

enum PipeItem {
    Write(WriteJob),
    ContinueFront(TokenSlot, u64),
    ExtendPlan(usize, usize),
    Replay(ReplayJob, Vec<u8>),
    StartP1(u64, u64, bool, TokenSlot),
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
    st.member_finished
        && !st.extending_plan
        && st.commit_queue.is_empty()
        && st.replay_queue.is_empty()
        && st.write_map.is_empty()
        && !st.writing
        && st.next_write_seq == st.next_seq
        && st.free_tok_pool.len() == cap
        && st.free_out_pool.len() == cap
}

fn drain_commits<const EXT: bool, const DIRECT_C0: bool>(
    st: &mut StreamState,
) -> DrainAction {
    while let Some(front) = st.commit_queue.front() {
        if st.continuing_front || st.extending_plan || front.done.is_none() {
            break;
        }
        let mut entry = st.commit_queue.pop_front().unwrap();
        let mut slot = match entry.done.take().unwrap() {
            Ok(sl) => sl,
            Err(e) => {
                st.fatal = Some(e);
                return DrainAction::None;
            }
        };
        let end_bp = slot.tok.end_bitpos;
        if slot.tok.finished {
            st.member_done_dispatch = true;
            st.member_end_bitpos = Some(end_bp);
            while let Some(mut later) = st.commit_queue.pop_front() {
                if let Some(Ok(sl)) = later.done.take() {
                    st.free_tok_pool.push(sl);
                }
            }
            if DIRECT_C0 && entry.is_direct_c0 {
                let tl = slot.tok.tail_len;
                let crc = slot.tok.finalize_tail_crc();
                let tb = if tl > 0 {
                    std::mem::take(&mut slot.tok.tail_buf)
                } else {
                    Vec::new()
                };
                st.direct_c0_chunks += 1;
                st.extinct_chunks += 1;
                st.member_tail_bytes += tl as u64;
                let seq = st.next_seq;
                st.next_seq += 1;
                st.chunks_kept += 1;
                st.free_tok_pool.push(slot);
                st.write_map.insert(
                    seq,
                    WriteJob {
                        out_buf: Vec::new(),
                        has_out_buf: false,
                        prefix_len: 0,
                        tail_buf: tb,
                        tail_len: tl,
                        crc,
                    },
                );
            } else {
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
                st.replay_queue.push_back(ReplayJob {
                    seq,
                    slot,
                    window: win,
                    hist_len: hist,
                });
            }
            st.member_finished = true;
            break;
        }

        // Cancel speculative entries strictly before `end_bp`.
        while let Some(next_q) = st.commit_queue.front() {
            if next_q.start_bp < end_bp {
                let mut skipped = st.commit_queue.pop_front().unwrap();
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
            // Disproved fake header candidate: keep slot in commit_queue and extend plan outside lock.
            let resume_byte = st.provisional_body_end.max((end_bp / 8) as usize);
            let skip_cand_upto = st
                .next_header_candidate
                .map(|c| c.saturating_add(1))
                .unwrap_or(0)
                .max(resume_byte.saturating_add(8));
            entry.done = Some(Ok(slot));
            st.commit_queue.push_front(entry);
            st.extending_plan = true;
            return DrainAction::ExtendPlan(resume_byte, skip_cand_upto);
        }
        if end_bp == next_bp {
            if DIRECT_C0 && entry.is_direct_c0 {
                let tl = slot.tok.tail_len;
                let copy_len = tl.min(WINDOW);
                if copy_len > 0 {
                    let src_end = WINDOW + tl;
                    let src_start = src_end - copy_len;
                    let dst_start = WINDOW - copy_len;
                    st.next_win[dst_start..WINDOW]
                        .copy_from_slice(&slot.tok.tail_buf[src_start..src_end]);
                    std::mem::swap(&mut st.prev_win, &mut st.next_win);
                }
                st.cur_hist = copy_len;
                let crc = slot.tok.finalize_tail_crc();
                let tb = if tl > 0 {
                    std::mem::take(&mut slot.tok.tail_buf)
                } else {
                    Vec::new()
                };
                st.direct_c0_chunks += 1;
                st.extinct_chunks += 1;
                st.member_tail_bytes += tl as u64;
                let seq = st.next_seq;
                st.next_seq += 1;
                st.chunks_kept += 1;
                st.free_tok_pool.push(slot);
                st.write_map.insert(
                    seq,
                    WriteJob {
                        out_buf: Vec::new(),
                        has_out_buf: false,
                        prefix_len: 0,
                        tail_buf: tb,
                        tail_len: tl,
                        crc,
                    },
                );
            } else {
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
                let new_hist = if EXT && slot.tok.extinct {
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
                st.replay_queue.push_back(ReplayJob {
                    seq,
                    slot,
                    window: win,
                    hist_len: hist,
                });
            }
        } else {
            entry.stop_bp = next_bp;
            entry.done = None;
            st.commit_queue.push_front(entry);
            st.continuing_front = true;
            return DrainAction::ContinueFront(slot, next_bp);
        }
    }
    DrainAction::None
}

fn execute_pipe_item<
    const EXT: bool,
    const L2: bool,
    const L983_FIX: bool,
    const PAD_LITS: bool,
>(
    item: PipeItem,
    padded: &[u8],
    data_len: usize,
    body_end: usize,
    chunk_bytes: usize,
    threads: usize,
    shared: &Mutex<StreamState>,
    cv: &Condvar,
) -> bool {
    match item {
        PipeItem::Done => return false,
        PipeItem::Write(_) => unreachable!("Write handled on calling thread"),
        PipeItem::ExtendPlan(resume_byte, skip_cand_upto) => {
            let next_plan = find_chunks_repaired_after(
                padded,
                resume_byte,
                skip_cand_upto,
                data_len,
                chunk_bytes,
                threads,
                FinderConfig::default(),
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
            cv.notify_all();
        }
        PipeItem::ContinueFront(mut slot, stop_bp) => {
            let prev_bp = slot.tok.end_bitpos;
            let r = slot.dec.run_continue::<EXT, L2, L983_FIX>(
                padded,
                body_end,
                stop_bp,
                &mut slot.tok,
                &mut slot.ring,
                &mut slot.phi,
            );
            let mut st = shared.lock().unwrap();
            st.continuing_front = false;
            match r {
                Ok(()) => {
                    if !slot.tok.finished && slot.tok.end_bitpos <= prev_bp {
                        st.fatal = Some("chunk chaining made no progress");
                        st.free_tok_pool.push(slot);
                    } else if let Some(front) = st.commit_queue.front_mut() {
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
            cv.notify_all();
        }
        PipeItem::Replay(mut rjob, mut out_buf) => {
            let prefix_len = rjob.slot.tok.prefix_len;
            if out_buf.len() < prefix_len {
                out_buf.resize(prefix_len, 0);
            }
            let r = replay_prefix_bce_crc_stripe::<L2, PAD_LITS>(
                &rjob.slot.tok,
                &rjob.window,
                rjob.hist_len,
                &mut out_buf[..prefix_len],
            );
            let (tail_buf, tail_len, final_r) = match r {
                Ok(prefix_crc) => {
                    if EXT && rjob.slot.tok.extinct {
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
            let mut st = shared.lock().unwrap();
            st.free_tok_pool.push(rjob.slot);
            match final_r {
                Ok(crc) => {
                    st.write_map.insert(
                        rjob.seq,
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
            cv.notify_all();
        }
        PipeItem::StartP1(start_bp, stop_bp, is_direct_c0, mut slot) => {
            let r = if is_direct_c0 {
                slot.dec.run_direct_c0::<L2, L983_FIX>(
                    padded,
                    body_end,
                    start_bp,
                    stop_bp,
                    &mut slot.tok,
                    &mut slot.ring,
                    &mut slot.phi,
                )
            } else {
                slot.dec.run_start::<EXT, L2, L983_FIX>(
                    padded,
                    body_end,
                    start_bp,
                    stop_bp,
                    &mut slot.tok,
                    &mut slot.ring,
                    &mut slot.phi,
                )
            };
            let mut st = shared.lock().unwrap();
            if let Some(entry) = st
                .commit_queue
                .iter_mut()
                .find(|e| e.start_bp == start_bp && e.done.is_none())
            {
                match r {
                    Ok(()) => entry.done = Some(Ok(slot)),
                    Err(e) => {
                        entry.done = Some(Err(e));
                        st.free_tok_pool.push(slot);
                    }
                }
            } else {
                st.free_tok_pool.push(slot);
            }
            cv.notify_all();
        }
    }
    true
}

/// Strict `t`-thread `pipelined_t` streaming decoder (`cap = t + 2` typical, zero extra writer).
pub fn decode_stream_pipelined_w5<
    const EXT: bool,
    const L2: bool,
    const L983_FIX: bool,
    const DIRECT_C0: bool,
    const PAD_LITS: bool,
>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    mut sink: impl Write,
    scratch: &mut W5StreamScratch,
) -> Result<RunStats, Err> {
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

    let mut stats = RunStats {
        cap,
        ..RunStats::default()
    };

    if scratch.rewind != Some(rewind) {
        scratch.free_tok_pool.clear();
        scratch.rewind = Some(rewind);
    }
    while scratch.free_tok_pool.len() < cap {
        scratch.free_tok_pool.push(TokenSlot::new(rewind));
    }
    while scratch.free_out_pool.len() < cap {
        scratch.free_out_pool.push(Vec::new());
    }
    let mut free_tok_pool = std::mem::take(&mut scratch.free_tok_pool);
    let mut free_out_pool = std::mem::take(&mut scratch.free_out_pool);
    let mut free_tail_pool = std::mem::take(&mut scratch.free_tail_pool);
    let mut extra_tok = free_tok_pool.split_off(cap);
    let mut extra_out = free_out_pool.split_off(cap);

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let plan = find_chunks_repaired(padded, body, data_len, chunk_bytes, threads, FinderConfig::default());
        let n_init = plan.starts.len() - 1;

        let shared = Mutex::new(StreamState {
            starts: plan.starts,
            provisional_body_end: plan.provisional_body_end,
            bounded_by_candidate: plan.bounded_by_candidate,
            next_header_candidate: plan.next_header_candidate,
            chunks_found: n_init,
            extending_plan: false,
            next_p1_idx: 0,
            member_done_dispatch: false,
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
            free_tok_pool: std::mem::take(&mut free_tok_pool),
            free_out_pool: std::mem::take(&mut free_out_pool),
            free_tail_pool: std::mem::take(&mut free_tail_pool),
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
            tok_bytes: 0,
        });
        let cv = Condvar::new();

        // Strict `t` threads: calling thread is worker #0 and drains ready ordered writes!
        let spawned_workers = threads.min(cap).saturating_sub(1);
        std::thread::scope(|sc| {
            for _ in 0..spawned_workers {
                sc.spawn(|| loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                break PipeItem::Done;
                            }
                            let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                            match drain_commits::<EXT, DIRECT_C0>(&mut st) {
                                DrainAction::ContinueFront(slot, stop_bp) => {
                                    cv.notify_all();
                                    break PipeItem::ContinueFront(slot, stop_bp);
                                }
                                DrainAction::ExtendPlan(resume_byte, skip_cand_upto) => {
                                    cv.notify_all();
                                    break PipeItem::ExtendPlan(resume_byte, skip_cand_upto);
                                }
                                DrainAction::None => {}
                            }
                            if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                                cv.notify_all();
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break PipeItem::Done;
                            }
                            if let Some(front_r) = st.replay_queue.front() {
                                if front_r.seq < st.next_write_seq + cap as u64 {
                                    if let Some(out_buf) = st.free_out_pool.pop() {
                                        let rjob = st.replay_queue.pop_front().unwrap();
                                        break PipeItem::Replay(rjob, out_buf);
                                    }
                                }
                            }
                            let n_cur = st.starts.len() - 1;
                            if !st.member_done_dispatch && st.next_p1_idx < n_cur {
                                if let Some(mut slot) = st.free_tok_pool.pop() {
                                    let idx = st.next_p1_idx;
                                    st.next_p1_idx += 1;
                                    let is_direct_c0 = DIRECT_C0 && idx == 0;
                                    if (EXT || is_direct_c0) && slot.tok.tail_buf.is_empty() {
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
                                    if st.next_p1_idx >= n_cur {
                                        st.member_done_dispatch = true;
                                    }
                                    st.commit_queue.push_back(PendingCommit {
                                        start_bp,
                                        stop_bp,
                                        is_direct_c0,
                                        done: None,
                                    });
                                    break PipeItem::StartP1(start_bp, stop_bp, is_direct_c0, slot);
                                }
                            }
                            if pipe_all_done(&st, cap) {
                                break PipeItem::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };
                    if !execute_pipe_item::<EXT, L2, L983_FIX, PAD_LITS>(
                        item, padded, data_len, body_end, chunk_bytes, threads, &shared, &cv,
                    ) {
                        break;
                    }
                });
            }

            // Calling thread (worker #0): drains ordered writes first, else steals compute work!
            loop {
                let item = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break PipeItem::Done;
                        }
                        let q_before = (st.next_seq, st.member_finished, st.fatal.is_some());
                        match drain_commits::<EXT, DIRECT_C0>(&mut st) {
                            DrainAction::ContinueFront(slot, stop_bp) => {
                                cv.notify_all();
                                break PipeItem::ContinueFront(slot, stop_bp);
                            }
                            DrainAction::ExtendPlan(resume_byte, skip_cand_upto) => {
                                cv.notify_all();
                                break PipeItem::ExtendPlan(resume_byte, skip_cand_upto);
                            }
                            DrainAction::None => {}
                        }
                        if q_before != (st.next_seq, st.member_finished, st.fatal.is_some()) {
                            cv.notify_all();
                        }
                        if st.fatal.is_some() {
                            cv.notify_all();
                            break PipeItem::Done;
                        }
                        if !st.writing {
                            let seq = st.next_write_seq;
                            if let Some(job) = st.write_map.remove(&seq) {
                                st.writing = true;
                                break PipeItem::Write(job);
                            }
                        }
                        if let Some(front_r) = st.replay_queue.front() {
                            if front_r.seq < st.next_write_seq + cap as u64 {
                                if let Some(out_buf) = st.free_out_pool.pop() {
                                    let rjob = st.replay_queue.pop_front().unwrap();
                                    break PipeItem::Replay(rjob, out_buf);
                                }
                            }
                        }
                        let n_cur = st.starts.len() - 1;
                        if !st.member_done_dispatch && st.next_p1_idx < n_cur {
                            if let Some(mut slot) = st.free_tok_pool.pop() {
                                let idx = st.next_p1_idx;
                                st.next_p1_idx += 1;
                                let is_direct_c0 = DIRECT_C0 && idx == 0;
                                if (EXT || is_direct_c0) && slot.tok.tail_buf.is_empty() {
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
                                if st.next_p1_idx >= n_cur {
                                    st.member_done_dispatch = true;
                                }
                                st.commit_queue.push_back(PendingCommit {
                                    start_bp,
                                    stop_bp,
                                    is_direct_c0,
                                    done: None,
                                });
                                break PipeItem::StartP1(start_bp, stop_bp, is_direct_c0, slot);
                            }
                        }
                        if pipe_all_done(&st, cap) {
                            break PipeItem::Done;
                        }
                        st = cv.wait(st).unwrap();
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
                            write_res =
                                sink.write_all(&job.tail_buf[WINDOW..WINDOW + job.tail_len]);
                        }
                        let mut st = shared.lock().unwrap();
                        st.writing = false;
                        if write_res.is_err() {
                            st.fatal = Some("sink write failed");
                        } else {
                            let total_chunk = (job.prefix_len + job.tail_len) as u64;
                            let chunk_h =
                                crc32fast::Hasher::new_with_initial_len(job.crc, total_chunk);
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
                        cv.notify_all();
                    }
                    other => {
                        if !execute_pipe_item::<EXT, L2, L983_FIX, PAD_LITS>(
                            other, padded, data_len, body_end, chunk_bytes, threads, &shared, &cv,
                        ) {
                            break;
                        }
                    }
                }
            }
        });

        let st = shared.into_inner().unwrap();
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bitpos = st.member_end_bitpos.ok_or("unexpected EOF")?;
        let end_byte = verify_deflate_end_bounded(end_bitpos, body, data_len)?;
        let got_crc = st.member_crc.finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, st.member_out_bytes as u32)?;

        stats.members += 1;
        stats.chunks_found += st.chunks_found;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_recoveries;
        stats.extinct_chunks += st.extinct_chunks;
        stats.extinct_by_stored += st.extinct_by_stored;
        stats.direct_c0_chunks += st.direct_c0_chunks;
        stats.out_bytes += st.member_out_bytes;
        stats.prefix_bytes += st.member_prefix_bytes;
        stats.tail_bytes += st.member_tail_bytes;
        stats.tok_bytes += st.tok_bytes;
        stats.crc32_last = got_crc;

        free_tok_pool = st.free_tok_pool;
        free_out_pool = st.free_out_pool;
        free_tail_pool = st.free_tail_pool;
    }

    free_tok_pool.append(&mut extra_tok);
    free_out_pool.append(&mut extra_out);
    scratch.free_tok_pool = free_tok_pool;
    scratch.free_out_pool = free_out_pool;
    scratch.free_tail_pool = free_tail_pool;
    Ok(stats)
}

/// Strict `t`-thread synchronous `barrier` streaming decoder (`cap = t + 2`).
pub fn decode_stream_barrier_w5<
    const EXT: bool,
    const L2: bool,
    const L983_FIX: bool,
    const DIRECT_C0: bool,
    const PAD_LITS: bool,
>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    mut sink: impl Write,
    scratch: &mut W5StreamScratch,
) -> Result<RunStats, Err> {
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
    let mut stats = RunStats {
        cap,
        ..RunStats::default()
    };

    if scratch.rewind != Some(rewind) {
        scratch.free_tok_pool.clear();
        scratch.rewind = Some(rewind);
    }
    while scratch.free_tok_pool.len() < cap {
        scratch.free_tok_pool.push(TokenSlot::new(rewind));
    }
    while scratch.free_out_pool.len() < cap {
        scratch.free_out_pool.push(Vec::new());
    }

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let plan = find_chunks_repaired(padded, body, data_len, chunk_bytes, threads, FinderConfig::default());
        let mut s = plan.starts;
        let mut provisional_body_end = plan.provisional_body_end;
        let mut bounded_by_candidate = plan.bounded_by_candidate;
        let mut next_header_candidate = plan.next_header_candidate;
        let mut n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_hist = 0usize;
        let mut member_crc = crc32fast::Hasher::new();
        let mut member_out = 0u64;
        let mut last_end_bp = 0u64;
        let mut finished_member = false;
        let mut k = 0usize;

        while k < n && !finished_member {
            let batch_n = (n - k).min(cap);
            let mut results: Vec<Result<(), Err>> = vec![Ok(()); batch_n];
            {
                let slot_m: Vec<Mutex<&mut TokenSlot>> = scratch.free_tok_pool[..batch_n]
                    .iter_mut()
                    .map(Mutex::new)
                    .collect();
                let res_m: Vec<Mutex<&mut Result<(), Err>>> =
                    results.iter_mut().map(Mutex::new).collect();
                par_for_strict(threads, batch_n, |bi| {
                    let idx = k + bi;
                    let stop_bp = chunk_stop_bp(&s, idx, provisional_body_end, bounded_by_candidate);
                    let mut sl = slot_m[bi].lock().unwrap();
                    let sl = &mut *sl;
                    let r = if DIRECT_C0 && idx == 0 {
                        sl.dec.run_direct_c0::<L2, L983_FIX>(
                            padded,
                            body_end,
                            s[idx],
                            stop_bp,
                            &mut sl.tok,
                            &mut sl.ring,
                            &mut sl.phi,
                        )
                    } else {
                        sl.dec.run_start::<EXT, L2, L983_FIX>(
                            padded,
                            body_end,
                            s[idx],
                            stop_bp,
                            &mut sl.tok,
                            &mut sl.ring,
                            &mut sl.phi,
                        )
                    };
                    **res_m[bi].lock().unwrap() = r;
                });
            }

            let mut active: Vec<(usize, Box<[u8; WINDOW]>, usize, bool)> = Vec::new();
            let mut bi = 0usize;
            let mut next_k = k + batch_n;
            while bi < batch_n {
                results[bi]?;
                let is_c0 = DIRECT_C0 && (k + bi == 0);
                let mut end_bp = scratch.free_tok_pool[bi].tok.end_bitpos;
                let mut fin = scratch.free_tok_pool[bi].tok.finished;
                if fin {
                    last_end_bp = end_bp;
                    finished_member = true;
                } else {
                    let mut j = bi + 1;
                    while j < batch_n && s[k + j] < end_bp {
                        j += 1;
                        stats.fp_recoveries += 1;
                    }
                    let mut next_idx = k + j;
                    while !fin {
                        while next_idx < n && s[next_idx] < end_bp {
                            next_idx += 1;
                            stats.fp_recoveries += 1;
                        }
                        if next_idx >= n && bounded_by_candidate {
                            let resume_byte = provisional_body_end.max((end_bp / 8) as usize);
                            let skip_cand_upto = next_header_candidate
                                .map(|c| c.saturating_add(1))
                                .unwrap_or(0)
                                .max(resume_byte.saturating_add(8));
                            let next_plan = find_chunks_repaired_after(
                                padded,
                                resume_byte,
                                skip_cand_upto,
                                data_len,
                                chunk_bytes,
                                threads,
                                FinderConfig::default(),
                            );
                            let added = append_chunk_plan(
                                &mut s,
                                &mut provisional_body_end,
                                &mut bounded_by_candidate,
                                &mut next_header_candidate,
                                next_plan,
                            );
                            stats.chunks_found += added;
                            n = s.len() - 1;
                            if added > 0 {
                                // Stop current batch here so the next batch dispatches newly discovered chunks in parallel.
                                while next_idx < n && s[next_idx] < end_bp {
                                    next_idx += 1;
                                    stats.fp_recoveries += 1;
                                }
                                if next_idx < n {
                                    if end_bp == s[next_idx] {
                                        break;
                                    }
                                    let prev_bp = end_bp;
                                    let sl = &mut scratch.free_tok_pool[bi];
                                    sl.dec.run_continue::<EXT, L2, L983_FIX>(
                                        padded,
                                        body_end,
                                        s[next_idx],
                                        &mut sl.tok,
                                        &mut sl.ring,
                                        &mut sl.phi,
                                    )?;
                                    end_bp = sl.tok.end_bitpos;
                                    fin = sl.tok.finished;
                                    if !fin && end_bp <= prev_bp {
                                        return Err("chunk chaining made no progress");
                                    }
                                    continue;
                                }
                            }
                            if bounded_by_candidate {
                                continue;
                            }
                        }
                        let stop_bp = if next_idx < n { s[next_idx] } else { u64::MAX };
                        if end_bp == stop_bp {
                            break;
                        }
                        let prev_bp = end_bp;
                        let sl = &mut scratch.free_tok_pool[bi];
                        sl.dec.run_continue::<EXT, L2, L983_FIX>(
                            padded,
                            body_end,
                            stop_bp,
                            &mut sl.tok,
                            &mut sl.ring,
                            &mut sl.phi,
                        )?;
                        end_bp = sl.tok.end_bitpos;
                        fin = sl.tok.finished;
                        if !fin && end_bp <= prev_bp {
                            return Err("chunk chaining made no progress");
                        }
                    }
                    if fin {
                        last_end_bp = end_bp;
                        finished_member = true;
                    }
                    next_k = next_idx;
                }
                let sl = &mut scratch.free_tok_pool[bi];
                if !sl.tok.extinct {
                    sl.tok.finalize_cmds();
                } else {
                    stats.extinct_chunks += 1;
                    if sl.tok.extinct_by_stored {
                        stats.extinct_by_stored += 1;
                    }
                    if is_c0 {
                        stats.direct_c0_chunks += 1;
                    }
                }
                stats.tok_bytes += sl.tok.tok_bytes() as u64;
                stats.prefix_bytes += sl.tok.prefix_len as u64;
                stats.tail_bytes += sl.tok.tail_len as u64;
                stats.chunks_kept += 1;
                let win_snap = prev_win.clone();
                let hist_snap = cur_hist;
                if is_c0 {
                    let tl = sl.tok.tail_len;
                    let copy_len = tl.min(WINDOW);
                    if copy_len > 0 {
                        let se = WINDOW + tl;
                        next_win[WINDOW - copy_len..WINDOW]
                            .copy_from_slice(&sl.tok.tail_buf[se - copy_len..se]);
                        std::mem::swap(&mut prev_win, &mut next_win);
                    }
                    cur_hist = copy_len;
                } else if EXT && sl.tok.extinct {
                    let end = WINDOW + sl.tok.tail_len;
                    next_win.copy_from_slice(&sl.tok.tail_buf[end - WINDOW..end]);
                    std::mem::swap(&mut prev_win, &mut next_win);
                    cur_hist = (cur_hist + sl.tok.out_len).min(WINDOW);
                } else {
                    cur_hist = resolve_phi_valid(
                        &sl.phi,
                        &prev_win,
                        cur_hist,
                        sl.tok.out_len,
                        &mut next_win,
                    );
                    std::mem::swap(&mut prev_win, &mut next_win);
                }
                active.push((bi, win_snap, hist_snap, is_c0));
                if fin {
                    break;
                }
                let mut nj = bi + 1;
                while nj < batch_n && s[k + nj] < end_bp {
                    nj += 1;
                }
                if nj < batch_n && s[k + nj] == end_bp {
                    bi = nj;
                } else {
                    break;
                }
            }
            if !finished_member {
                k = next_k;
            }

            let a_len = active.len();
            let mut crcs = vec![0u32; a_len];
            {
                let slot_m: Vec<Mutex<&mut TokenSlot>> = scratch.free_tok_pool[..batch_n]
                    .iter_mut()
                    .map(Mutex::new)
                    .collect();
                let out_m: Vec<Mutex<&mut Vec<u8>>> = scratch.free_out_pool[..batch_n]
                    .iter_mut()
                    .map(Mutex::new)
                    .collect();
                let crc_m: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
                let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
                par_for_strict(threads, a_len, |ai| {
                    let (bi, ref win_snap, hist_snap, is_c0) = active[ai];
                    let mut sl = slot_m[bi].lock().unwrap();
                    let r = if is_c0 {
                        Ok(sl.tok.finalize_tail_crc())
                    } else {
                        let prefix_len = sl.tok.prefix_len;
                        let mut ob = out_m[bi].lock().unwrap();
                        if ob.len() < prefix_len {
                            ob.resize(prefix_len, 0);
                        }
                        replay_prefix_bce_crc_stripe::<L2, PAD_LITS>(
                            &sl.tok,
                            win_snap,
                            hist_snap,
                            &mut ob[..prefix_len],
                        )
                        .map(|pcrc| {
                            if EXT && sl.tok.extinct {
                                let tl = sl.tok.tail_len;
                                let tcrc = sl.tok.finalize_tail_crc();
                                combine_prefix_tail_crc(pcrc, prefix_len, tcrc, tl)
                            } else {
                                pcrc
                            }
                        })
                    };
                    match r {
                        Ok(c) => **crc_m[ai].lock().unwrap() = c,
                        Err(e) => *err.lock().unwrap() = Err(e),
                    }
                });
                err.into_inner().unwrap()?;
            }

            for ai in 0..a_len {
                let (bi, _, _, is_c0) = active[ai];
                let sl = &scratch.free_tok_pool[bi];
                if !is_c0 && sl.tok.prefix_len > 0 {
                    sink.write_all(&scratch.free_out_pool[bi][..sl.tok.prefix_len])
                        .map_err(|_| "sink write failed")?;
                }
                if (EXT || is_c0) && sl.tok.tail_len > 0 {
                    sink.write_all(&sl.tok.tail_buf[WINDOW..WINDOW + sl.tok.tail_len])
                        .map_err(|_| "sink write failed")?;
                }
                let total_chunk = (sl.tok.prefix_len + sl.tok.tail_len) as u64;
                let rhs = crc32fast::Hasher::new_with_initial_len(crcs[ai], total_chunk);
                member_crc.combine(&rhs);
                member_out += total_chunk;
            }
        }

        if !finished_member {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let end_byte = verify_deflate_end_bounded(last_end_bp, body, data_len)?;
        let got_crc = member_crc.finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, member_out as u32)?;
        stats.out_bytes += member_out;
        stats.crc32_last = got_crc;
    }

    Ok(stats)
}

/// Contiguous `fresh` decoder (single contiguous `Vec<u8>` output, worker-local Pass 1).
struct FreshChunk {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    fp_ring: Option<RingLinear>,
    is_c0: bool,
}

pub fn decode_fresh_w5<
    const EXT: bool,
    const L2: bool,
    const L983_FIX: bool,
    const DIRECT_C0: bool,
    const PAD_LITS: bool,
>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, RunStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut stats = RunStats::default();
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let plan = find_chunks_repaired(
            padded,
            body,
            data_len,
            chunk_bytes,
            threads,
            FinderConfig::default(),
        );
        let mut s = plan.starts;
        let mut provisional_body_end = plan.provisional_body_end;
        let mut bounded_by_candidate = plan.bounded_by_candidate;
        let mut next_header_candidate = plan.next_header_candidate;
        let mut n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        let mut p1_results: Vec<Option<Result<FreshChunk, Err>>> = (0..n).map(|_| None).collect();
        let run_range = |start_idx: usize, end_idx: usize, s_ref: &[u64], prov_end: usize, bbc: bool, dst: &mut [Option<Result<FreshChunk, Err>>]| {
            let count = end_idx - start_idx;
            if count == 0 {
                return;
            }
            if threads <= 1 || count == 1 {
                let mut dec = TokenDecoder::default();
                let mut ring = RingLinear::new(rewind);
                for off in 0..count {
                    let i = start_idx + off;
                    let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                    let is_c0 = DIRECT_C0 && i == 0;
                    let mut tok = TokenStream::default();
                    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                    let r = if is_c0 {
                        dec.run_direct_c0::<L2, L983_FIX>(padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi)
                    } else {
                        dec.run_start::<EXT, L2, L983_FIX>(padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi)
                    };
                    let keep_ring = r.is_ok()
                        && !tok.finished
                        && (tok.end_bitpos != stop_bp || (i + 1 == s_ref.len() - 1 && bbc));
                    dst[off] = Some(r.map(|()| {
                        let fp_ring = if keep_ring {
                            Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                        } else {
                            None
                        };
                        FreshChunk { tok, phi, fp_ring, is_c0 }
                    }));
                }
            } else {
                let next = AtomicUsize::new(0);
                let slots_m: Vec<Mutex<&mut Option<Result<FreshChunk, Err>>>> =
                    dst.iter_mut().map(Mutex::new).collect();
                let worker_count = threads.min(count);
                std::thread::scope(|sc| {
                    for _ in 0..worker_count {
                        sc.spawn(|| {
                            let mut dec = TokenDecoder::default();
                            let mut ring = RingLinear::new(rewind);
                            loop {
                                let off = next.fetch_add(1, Ordering::Relaxed);
                                if off >= count {
                                    break;
                                }
                                let i = start_idx + off;
                                let stop_bp = chunk_stop_bp(s_ref, i, prov_end, bbc);
                                let is_c0 = DIRECT_C0 && i == 0;
                                let mut tok = TokenStream::default();
                                let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                                let r = if is_c0 {
                                    dec.run_direct_c0::<L2, L983_FIX>(padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi)
                                } else {
                                    dec.run_start::<EXT, L2, L983_FIX>(padded, body_end, s_ref[i], stop_bp, &mut tok, &mut ring, &mut phi)
                                };
                                let keep_ring = r.is_ok()
                                    && !tok.finished
                                    && (tok.end_bitpos != stop_bp || (i + 1 == s_ref.len() - 1 && bbc));
                                let res = r.map(|()| {
                                    let fp_ring = if keep_ring {
                                        Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                                    } else {
                                        None
                                    };
                                    FreshChunk { tok, phi, fp_ring, is_c0 }
                                });
                                **slots_m[off].lock().unwrap() = Some(res);
                            }
                        });
                    }
                });
            }
        };

        run_range(0, n, &s, provisional_body_end, bounded_by_candidate, &mut p1_results[..n]);

        let mut active: Vec<FreshChunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<TokenDecoder> = None;
        let mut i = 0usize;
        let mut last_end_bp = 0u64;
        let mut finished = false;
        while i < n {
            let mut cur = p1_results[i].take().unwrap()?;
            let mut next_idx = i + 1;
            while !cur.tok.finished {
                while next_idx < n && s[next_idx] < cur.tok.end_bitpos {
                    let _ = p1_results[next_idx].take();
                    next_idx += 1;
                    stats.fp_recoveries += 1;
                }
                if next_idx >= n && bounded_by_candidate {
                    let old_n = n;
                    let resume_byte = provisional_body_end.max((cur.tok.end_bitpos / 8) as usize);
                    let skip_cand_upto = next_header_candidate
                        .map(|c| c.saturating_add(1))
                        .unwrap_or(0)
                        .max(resume_byte.saturating_add(8));
                    let next_plan = find_chunks_repaired_after(
                        padded,
                        resume_byte,
                        skip_cand_upto,
                        data_len,
                        chunk_bytes,
                        threads,
                        FinderConfig::default(),
                    );
                    let added = append_chunk_plan(
                        &mut s,
                        &mut provisional_body_end,
                        &mut bounded_by_candidate,
                        &mut next_header_candidate,
                        next_plan,
                    );
                    stats.chunks_found += added;
                    n = s.len() - 1;
                    if added > 0 {
                        p1_results.resize_with(n, || None);
                        run_range(
                            old_n,
                            n,
                            &s,
                            provisional_body_end,
                            bounded_by_candidate,
                            &mut p1_results[old_n..n],
                        );
                        continue;
                    }
                    if bounded_by_candidate {
                        continue;
                    }
                }
                let stop_bp = if next_idx < n { s[next_idx] } else { u64::MAX };
                if cur.tok.end_bitpos == stop_bp {
                    break;
                }
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                let ring = cur.fp_ring.get_or_insert_with(|| RingLinear::new(rewind));
                dec.run_continue::<EXT, L2, L983_FIX>(
                    padded,
                    body_end,
                    stop_bp,
                    &mut cur.tok,
                    ring,
                    &mut cur.phi,
                )?;
                if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            cur.fp_ring = None;
            let fin = cur.tok.finished;
            let end_bp = cur.tok.end_bitpos;
            active.push(cur);
            if fin {
                last_end_bp = end_bp;
                finished = true;
                break;
            }
            i = next_idx;
        }
        if !finished {
            return Err("truncated gzip stream (missing BFINAL)");
        }

        let num_active = active.len();
        let mut windows: Vec<Box<[u8; WINDOW]>> = Vec::with_capacity(num_active);
        let mut hist_lens: Vec<usize> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_hist = 0usize;
        let mut total_member_len = 0usize;

        for (m, ch) in active.iter_mut().enumerate() {
            if !ch.tok.extinct {
                ch.tok.finalize_cmds();
            } else {
                stats.extinct_chunks += 1;
                if ch.tok.extinct_by_stored {
                    stats.extinct_by_stored += 1;
                }
                if ch.is_c0 {
                    stats.direct_c0_chunks += 1;
                }
            }
            stats.tok_bytes += ch.tok.tok_bytes() as u64;
            stats.prefix_bytes += ch.tok.prefix_len as u64;
            stats.tail_bytes += ch.tok.tail_len as u64;
            stats.chunks_kept += 1;
            total_member_len += ch.tok.out_len;
            windows.push(prev_win.clone());
            hist_lens.push(cur_hist);
            if m + 1 < num_active {
                if ch.is_c0 {
                    let tl = ch.tok.tail_len;
                    let copy_len = tl.min(WINDOW);
                    if copy_len > 0 {
                        let se = WINDOW + tl;
                        next_win[WINDOW - copy_len..WINDOW]
                            .copy_from_slice(&ch.tok.tail_buf[se - copy_len..se]);
                        std::mem::swap(&mut prev_win, &mut next_win);
                    }
                    cur_hist = copy_len;
                } else if EXT && ch.tok.extinct {
                    let end = WINDOW + ch.tok.tail_len;
                    next_win.copy_from_slice(&ch.tok.tail_buf[end - WINDOW..end]);
                    std::mem::swap(&mut prev_win, &mut next_win);
                    cur_hist = (cur_hist + ch.tok.out_len).min(WINDOW);
                } else {
                    cur_hist = resolve_phi_valid(
                        &ch.phi,
                        &prev_win,
                        cur_hist,
                        ch.tok.out_len,
                        &mut next_win,
                    );
                    std::mem::swap(&mut prev_win, &mut next_win);
                }
            }
        }

        let base = out.len();
        if base == 0 {
            out = vec![0u8; total_member_len];
        } else {
            out.reserve_exact(total_member_len);
            out.resize(base + total_member_len, 0);
        }
        let mut rem = &mut out[base..base + total_member_len];
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for ch in &active {
            let (head, tail) = rem.split_at_mut(ch.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        let mut crcs = vec![0u32; num_active];
        {
            let slice_m: Vec<Mutex<&mut [u8]>> =
                out_slices.into_iter().map(Mutex::new).collect();
            let crc_m: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
            par_for_strict(threads, num_active, |m| {
                let ch = &active[m];
                let mut dst = slice_m[m].lock().unwrap();
                let r = if ch.is_c0 {
                    let tl = ch.tok.tail_len;
                    if tl > 0 {
                        dst[..tl].copy_from_slice(&ch.tok.tail_buf[WINDOW..WINDOW + tl]);
                    }
                    let mut h = crc32fast::Hasher::new();
                    if tl > 0 {
                        h.update(&ch.tok.tail_buf[WINDOW..WINDOW + tl]);
                    }
                    Ok(h.finalize())
                } else {
                    replay_prefix_bce_crc_stripe::<L2, PAD_LITS>(
                        &ch.tok,
                        &windows[m],
                        hist_lens[m],
                        &mut dst[..ch.tok.prefix_len],
                    )
                    .map(|pcrc| {
                        if EXT && ch.tok.extinct {
                            let tl = ch.tok.tail_len;
                            let mut h = crc32fast::Hasher::new();
                            if tl > 0 {
                                dst[ch.tok.prefix_len..ch.tok.prefix_len + tl]
                                    .copy_from_slice(&ch.tok.tail_buf[WINDOW..WINDOW + tl]);
                                h.update(&ch.tok.tail_buf[WINDOW..WINDOW + tl]);
                            }
                            combine_prefix_tail_crc(pcrc, ch.tok.prefix_len, h.finalize(), tl)
                        } else {
                            pcrc
                        }
                    })
                };
                match r {
                    Ok(c) => **crc_m[m].lock().unwrap() = c,
                    Err(e) => *err.lock().unwrap() = Err(e),
                }
            });
            err.into_inner().unwrap()?;
        }

        let mut member_crc = crc32fast::Hasher::new();
        for (m, ch) in active.iter().enumerate() {
            let chunk_len = ch.tok.out_len as u64;
            let rhs = crc32fast::Hasher::new_with_initial_len(crcs[m], chunk_len);
            member_crc.combine(&rhs);
        }
        let end_byte = verify_deflate_end_bounded(last_end_bp, body, data_len)?;
        let got_crc = member_crc.finalize();
        pos = verify_trailer_bounded(raw, end_byte, data_len, got_crc, total_member_len as u32)?;
        stats.out_bytes += total_member_len as u64;
        stats.crc32_last = got_crc;
    }

    Ok((out, stats))
}
