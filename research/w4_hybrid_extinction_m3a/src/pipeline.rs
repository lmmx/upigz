//! End-to-end Wave 4 M3a-lin parallel decoders (fresh + streaming) with const-generic
//! ablation knobs:
//! - `EXT = false, SLICE = false`: exact `ca4c8a7` `m3a_lin_composed` baseline
//! - `EXT = true,  SLICE = false`: Mechanism 6A only (`Direct-After-Death`, `rws192`)
//! - `EXT = false, SLICE = true`:  Mechanism 6B only (slice-backed token constructor)
//! - `EXT = true,  SLICE = true`:  `6A + 6B` combined
//!
//! Zero `unsafe` (`#![forbid(unsafe_code)]`).

use crate::fast_tables::Err;
use crate::tokens::{
    replay_prefix_bce_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream, WINDOW,
};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};
use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

#[derive(Clone, Debug, Default)]
pub struct FreshStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub extinct_chunks: usize,
    pub extinct_by_stored: usize,
    pub out_bytes: usize,
    pub prefix_bytes: usize,
    pub tail_bytes: usize,
    pub tok_bytes: usize,
    pub crc32_last: u32,
}

#[derive(Clone, Debug, Default)]
pub struct StreamStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub extinct_chunks: usize,
    pub extinct_by_stored: usize,
    pub out_bytes: u64,
    pub prefix_bytes: u64,
    pub tail_bytes: u64,
    pub tok_bytes: u64,
    pub cap: usize,
    pub crc32_last: u32,
}

#[inline]
fn combine_prefix_tail_crc(prefix_crc: u32, prefix_len: usize, tail_crc: u32, tail_len: usize) -> u32 {
    if tail_len == 0 {
        return prefix_crc;
    }
    if prefix_len == 0 {
        return tail_crc;
    }
    let mut h = crc32fast::Hasher::new_with_initial_len(prefix_crc, prefix_len as u64);
    let th = crc32fast::Hasher::new_with_initial_len(tail_crc, tail_len as u64);
    h.combine(&th);
    h.finalize()
}

struct TokenSlot {
    dec: TokenDecoder,
    ring: RingLinear,
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
}

impl TokenSlot {
    fn new(rewind: RewindSize) -> Self {
        Self {
            dec: TokenDecoder::default(),
            ring: RingLinear::new(rewind),
            tok: TokenStream::default(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }
}

struct FreshChunk {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    fp_ring: Option<RingLinear>,
}

pub fn decode_fresh_padded_w4<const EXT: bool, const SLICE: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, FreshStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut out = Vec::new();
    let mut stats = FreshStats::default();

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.chunks_found += n;

        // 1. Parallel Pass 1 over all candidate chunks.
        let mut p1_results: Vec<Option<Result<FreshChunk, Err>>> = (0..n).map(|_| None).collect();
        if threads == 1 || n == 1 {
            let mut dec = TokenDecoder::default();
            let mut ring = RingLinear::new(rewind);
            for k in 0..n {
                let mut tok = TokenStream::default();
                let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                let r = dec.run_start::<EXT, SLICE>(
                    padded,
                    s[k],
                    s[k + 1],
                    &mut tok,
                    &mut ring,
                    &mut phi,
                );
                p1_results[k] = Some(r.map(|()| {
                    let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] && !tok.extinct {
                        Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                    } else {
                        None
                    };
                    FreshChunk { tok, phi, fp_ring }
                }));
            }
        } else {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let next = AtomicUsize::new(0);
            let slots: Vec<Mutex<&mut Option<Result<FreshChunk, Err>>>> =
                p1_results.iter_mut().map(Mutex::new).collect();
            let worker_count = threads.min(n);
            std::thread::scope(|sc| {
                for _ in 0..worker_count {
                    sc.spawn(|| {
                        let mut dec = TokenDecoder::default();
                        let mut ring = RingLinear::new(rewind);
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            if k >= n {
                                break;
                            }
                            let mut tok = TokenStream::default();
                            let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                            let r = dec.run_start::<EXT, SLICE>(
                                padded,
                                s[k],
                                s[k + 1],
                                &mut tok,
                                &mut ring,
                                &mut phi,
                            );
                            let res = r.map(|()| {
                                let fp_ring =
                                    if !tok.finished && tok.end_bitpos != s[k + 1] && !tok.extinct {
                                        Some(std::mem::replace(&mut ring, RingLinear::new(rewind)))
                                    } else {
                                        None
                                    };
                                FreshChunk { tok, phi, fp_ring }
                            });
                            **slots[k].lock().unwrap() = Some(res);
                        }
                    });
                }
            });
            drop(slots);
        }

        // 2. Exact false-positive recovery & chaining (including direct `u8` continuation after extinction!).
        let mut active: Vec<FreshChunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<TokenDecoder> = None;
        let mut fp_dummy_ring: Option<RingLinear> = None;
        let mut k = 0usize;
        let mut member_end_bitpos: u64 = 0;
        loop {
            let mut cur = match p1_results[k].take().unwrap() {
                Ok(chunk) => chunk,
                Err(e) => return Err(e),
            };
            loop {
                if cur.tok.finished {
                    member_end_bitpos = cur.tok.end_bitpos;
                    if !cur.tok.extinct {
                        cur.tok.finalize_cmds();
                    }
                    cur.fp_ring = None;
                    stats.tok_bytes += cur.tok.tok_bytes();
                    if cur.tok.extinct {
                        stats.extinct_chunks += 1;
                        if cur.tok.extinct_by_stored {
                            stats.extinct_by_stored += 1;
                        }
                    }
                    stats.prefix_bytes += cur.tok.prefix_len;
                    stats.tail_bytes += cur.tok.tail_len;
                    active.push(cur);
                    break;
                }
                let mut j = k + 1;
                while j < n && s[j] < cur.tok.end_bitpos {
                    let _ = p1_results[j].take();
                    stats.fp_recoveries += 1;
                    j += 1;
                }
                if j < n && cur.tok.end_bitpos == s[j] {
                    if !cur.tok.extinct {
                        cur.tok.finalize_cmds();
                    }
                    cur.fp_ring = None;
                    stats.tok_bytes += cur.tok.tok_bytes();
                    if cur.tok.extinct {
                        stats.extinct_chunks += 1;
                        if cur.tok.extinct_by_stored {
                            stats.extinct_by_stored += 1;
                        }
                    }
                    stats.prefix_bytes += cur.tok.prefix_len;
                    stats.tail_bytes += cur.tok.tail_len;
                    active.push(cur);
                    k = j;
                    break;
                }
                let stop_bp = if j < n { s[j] } else { u64::MAX };
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                if cur.tok.extinct {
                    // Direct `u8` continuation: never touches `ring` or `phi`.
                    let dummy = fp_dummy_ring.get_or_insert_with(|| RingLinear::new(rewind));
                    dec.run_continue::<EXT, SLICE>(
                        padded,
                        stop_bp,
                        &mut cur.tok,
                        dummy,
                        &mut cur.phi,
                    )?;
                } else {
                    let ring = cur.fp_ring.as_mut().ok_or("missing continuation ring")?;
                    dec.run_continue::<EXT, SLICE>(
                        padded,
                        stop_bp,
                        &mut cur.tok,
                        ring,
                        &mut cur.phi,
                    )?;
                }
                if !cur.tok.finished && cur.tok.end_bitpos <= prev_bp {
                    return Err("chunk chaining made no progress");
                }
            }
            if active.last().unwrap().tok.finished {
                break;
            }
        }
        drop(p1_results);
        stats.chunks_kept += active.len();

        // 3. Exact prefix-sum output offsets and history lengths.
        let num_active = active.len();
        let mut total_len = 0usize;
        let mut hist_lens: Vec<usize> = Vec::with_capacity(num_active);
        for slot in &active {
            hist_lens.push(total_len.min(WINDOW));
            total_len = total_len
                .checked_add(slot.tok.out_len)
                .ok_or("output size overflow")?;
        }

        // 4. Single contiguous fresh Vec<u8> allocation for the member.
        let base = out.len();
        if base == 0 {
            out = vec![0u8; total_len];
        } else {
            out.reserve_exact(total_len);
            out.resize(base + total_len, 0);
        }

        // 5. Serial WindowMap hand-off (concrete fast-path when chunk ended extinct!).
        let mut windows: Vec<Box<[u8; WINDOW]>> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_hist = 0usize;
        for (m, slot) in active.iter().enumerate() {
            windows.push(prev_win.clone());
            if m + 1 < num_active {
                if EXT && slot.tok.extinct {
                    let end = WINDOW + slot.tok.tail_len;
                    next_win.copy_from_slice(&slot.tok.tail_buf[end - WINDOW..end]);
                    cur_hist = (cur_hist + slot.tok.out_len).min(WINDOW);
                } else {
                    cur_hist = resolve_phi_valid(
                        &slot.phi,
                        &prev_win,
                        cur_hist,
                        slot.tok.out_len,
                        &mut next_win,
                    );
                }
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }

        // 6. Parallel Pass 2: replay prefix + copy/combine concrete tail (if extinct).
        let mut rem = &mut out[base..base + total_len];
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for slot in &active {
            let (head, tail) = rem.split_at_mut(slot.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        let mut crcs: Vec<u32> = vec![0u32; num_active];
        if threads == 1 || num_active == 1 {
            for m in 0..num_active {
                let tok = &mut active[m].tok;
                let dst = &mut out_slices[m];
                let prefix_crc =
                    replay_prefix_bce_crc_stripe(tok, &windows[m], hist_lens[m], &mut dst[..tok.prefix_len])?;
                crcs[m] = if EXT && tok.extinct {
                    let tail_len = tok.tail_len;
                    if tail_len > 0 {
                        dst[tok.prefix_len..tok.prefix_len + tail_len]
                            .copy_from_slice(&tok.tail_buf[WINDOW..WINDOW + tail_len]);
                    }
                    let tail_crc = tok.finalize_tail_crc();
                    combine_prefix_tail_crc(prefix_crc, tok.prefix_len, tail_crc, tail_len)
                } else {
                    prefix_crc
                };
            }
        } else {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let next = AtomicUsize::new(0);
            let tok_slots: Vec<Mutex<&mut FreshChunk>> =
                active.iter_mut().map(Mutex::new).collect();
            let slice_slots: Vec<Mutex<&mut [u8]>> =
                out_slices.into_iter().map(Mutex::new).collect();
            let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            let err: Mutex<Option<Err>> = Mutex::new(None);
            let worker_count = threads.min(num_active);
            std::thread::scope(|sc| {
                for _ in 0..worker_count {
                    sc.spawn(|| loop {
                        let m = next.fetch_add(1, Ordering::Relaxed);
                        if m >= num_active {
                            break;
                        }
                        if err.lock().unwrap().is_some() {
                            break;
                        }
                        let mut fc = tok_slots[m].lock().unwrap();
                        let tok = &mut fc.tok;
                        let mut dst = slice_slots[m].lock().unwrap();
                        let r = replay_prefix_bce_crc_stripe(
                            tok,
                            &windows[m],
                            hist_lens[m],
                            &mut dst[..tok.prefix_len],
                        )
                        .map(|prefix_crc| {
                            if EXT && tok.extinct {
                                let tail_len = tok.tail_len;
                                if tail_len > 0 {
                                    dst[tok.prefix_len..tok.prefix_len + tail_len]
                                        .copy_from_slice(&tok.tail_buf[WINDOW..WINDOW + tail_len]);
                                }
                                let tail_crc = tok.finalize_tail_crc();
                                combine_prefix_tail_crc(
                                    prefix_crc,
                                    tok.prefix_len,
                                    tail_crc,
                                    tail_len,
                                )
                            } else {
                                prefix_crc
                            }
                        });
                        match r {
                            Ok(c) => **crc_slots[m].lock().unwrap() = c,
                            Err(e) => {
                                let mut g = err.lock().unwrap();
                                if g.is_none() {
                                    *g = Some(e);
                                }
                            }
                        }
                    });
                }
            });
            drop(tok_slots);
            drop(slice_slots);
            drop(crc_slots);
            if let Some(e) = err.into_inner().unwrap() {
                return Err(e);
            }
        }

        // 7. CRC-32 combine + ISIZE mod 2^32 verification.
        let mut h = crc32fast::Hasher::new();
        for (m, slot) in active.iter().enumerate() {
            let chunk_h = crc32fast::Hasher::new_with_initial_len(crcs[m], slot.tok.out_len as u64);
            h.combine(&chunk_h);
        }
        let got_crc = h.finalize();
        let end_byte = (member_end_bitpos / 8) as usize;
        pos = verify_trailer(raw, end_byte, got_crc, total_len as u32)?;
        stats.members += 1;
        stats.out_bytes += total_len;
        stats.crc32_last = got_crc;
    }

    Ok((out, stats))
}

// =========================================================================================
// Streaming mode: bounded recycled token, prefix, and tail buffers (`cap` chunks in flight)
// =========================================================================================

struct ReplayJob {
    seq: u64,
    slot: TokenSlot,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
}

struct WriteJob {
    out_buf: Vec<u8>,
    prefix_len: usize,
    tail_buf: Vec<u8>,
    tail_len: usize,
    crc: u32,
}

struct PendingCommit {
    start_bp: u64,
    stop_bp: u64,
    done: Option<Result<TokenSlot, Err>>,
}

struct StreamState {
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
    tok_bytes: u64,
}

enum WorkItem {
    ContinueFront(TokenSlot, u64),
    Replay(ReplayJob, Vec<u8>),
    StartP1(u64, u64, TokenSlot),
    Done,
}

#[derive(Default)]
pub struct W4StreamScratch {
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    free_tail_pool: Vec<Vec<u8>>,
    rewind: Option<RewindSize>,
}

pub fn decode_stream_padded_w4<const EXT: bool, const SLICE: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    mut sink: impl Write,
    scratch: &mut W4StreamScratch,
) -> Result<StreamStats, Err> {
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

    let mut stats = StreamStats {
        cap,
        ..StreamStats::default()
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

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.chunks_found += n;

        let shared = Mutex::new(StreamState {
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
            tok_bytes: 0,
        });
        let cv = Condvar::new();

        fn drain_commits<const EXT: bool>(
            st: &mut StreamState,
            s: &[u64],
            n: usize,
        ) -> Option<(TokenSlot, u64)> {
            while let Some(front) = st.commit_queue.front() {
                if st.continuing_front || front.done.is_none() {
                    break;
                }
                let mut entry = st.commit_queue.pop_front().unwrap();
                let mut slot = match entry.done.take().unwrap() {
                    Ok(sl) => sl,
                    Err(e) => {
                        st.fatal = Some(e);
                        return None;
                    }
                };
                if slot.tok.finished {
                    let end_bp = slot.tok.end_bitpos;
                    st.member_done_dispatch = true;
                    st.member_end_bitpos = Some(end_bp);
                    while let Some(mut later) = st.commit_queue.pop_front() {
                        if let Some(Ok(sl)) = later.done.take() {
                            st.free_tok_pool.push(sl);
                        }
                    }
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
                    st.member_finished = true;
                    break;
                }

                let end_bp = slot.tok.end_bitpos;
                while let Some(next_q) = st.commit_queue.front_mut() {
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
                while st.next_p1_idx < n && s[st.next_p1_idx] < end_bp {
                    st.next_p1_idx += 1;
                    st.fp_recoveries += 1;
                }
                let next_bp = if let Some(next_q) = st.commit_queue.front() {
                    next_q.start_bp
                } else if st.next_p1_idx < n {
                    s[st.next_p1_idx]
                } else {
                    u64::MAX
                };
                if end_bp == next_bp {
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
                } else {
                    entry.stop_bp = next_bp;
                    entry.done = None;
                    st.commit_queue.push_front(entry);
                    st.continuing_front = true;
                    return Some((slot, next_bp));
                }
            }
            None
        }

        let worker_count = threads.min(cap.max(1));
        std::thread::scope(|sc| {
            for _ in 0..worker_count {
                sc.spawn(|| loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                break WorkItem::Done;
                            }
                            if let Some((slot, stop_bp)) = drain_commits::<EXT>(&mut st, &s, n) {
                                cv.notify_all();
                                break WorkItem::ContinueFront(slot, stop_bp);
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break WorkItem::Done;
                            }
                            if let Some(front_r) = st.replay_queue.front() {
                                if front_r.seq < st.next_write_seq + cap as u64 {
                                    if let Some(out_buf) = st.free_out_pool.pop() {
                                        let rjob = st.replay_queue.pop_front().unwrap();
                                        break WorkItem::Replay(rjob, out_buf);
                                    }
                                }
                            }
                            if !st.member_done_dispatch && st.next_p1_idx < n {
                                if let Some(mut slot) = st.free_tok_pool.pop() {
                                    if EXT && slot.tok.tail_buf.is_empty() {
                                        if let Some(tb) = st.free_tail_pool.pop() {
                                            slot.tok.tail_buf = tb;
                                        }
                                    }
                                    let idx = st.next_p1_idx;
                                    st.next_p1_idx += 1;
                                    let start_bp = s[idx];
                                    let stop_bp = s[idx + 1];
                                    if st.next_p1_idx >= n {
                                        st.member_done_dispatch = true;
                                    }
                                    st.commit_queue.push_back(PendingCommit {
                                        start_bp,
                                        stop_bp,
                                        done: None,
                                    });
                                    break WorkItem::StartP1(start_bp, stop_bp, slot);
                                }
                            }
                            if st.member_finished
                                && st.commit_queue.is_empty()
                                && st.replay_queue.is_empty()
                                && st.write_map.is_empty()
                                && !st.writing
                                && st.next_write_seq == st.next_seq
                                && st.free_tok_pool.len() == cap
                                && st.free_out_pool.len() == cap
                            {
                                break WorkItem::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };

                    match item {
                        WorkItem::Done => break,
                        WorkItem::ContinueFront(mut slot, stop_bp) => {
                            let prev_bp = slot.tok.end_bitpos;
                            let r = slot.dec.run_continue::<EXT, SLICE>(
                                padded,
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
                        WorkItem::Replay(mut rjob, mut out_buf) => {
                            let prefix_len = rjob.slot.tok.prefix_len;
                            if out_buf.len() < prefix_len {
                                out_buf.resize(prefix_len, 0);
                            }
                            let r = replay_prefix_bce_crc_stripe(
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
                                        let tb = std::mem::take(&mut rjob.slot.tok.tail_buf);
                                        let crc = combine_prefix_tail_crc(
                                            prefix_crc, prefix_len, tail_crc, tl,
                                        );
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
                        WorkItem::StartP1(start_bp, stop_bp, mut slot) => {
                            let r = slot.dec.run_start::<EXT, SLICE>(
                                padded,
                                start_bp,
                                stop_bp,
                                &mut slot.tok,
                                &mut slot.ring,
                                &mut slot.phi,
                            );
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
                });
            }

            // Calling thread drives ordered writes directly to `sink` (zero tail copy!).
            loop {
                let maybe_job = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break None;
                        }
                        let seq = st.next_write_seq;
                        if let Some(job) = st.write_map.remove(&seq) {
                            st.writing = true;
                            break Some(job);
                        }
                        if st.member_finished
                            && st.commit_queue.is_empty()
                            && st.replay_queue.is_empty()
                            && st.write_map.is_empty()
                            && st.next_write_seq == st.next_seq
                            && st.free_tok_pool.len() == cap
                            && st.free_out_pool.len() == cap
                        {
                            break None;
                        }
                        st = cv.wait(st).unwrap();
                    }
                };
                let Some(mut job) = maybe_job else {
                    break;
                };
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
                    job.out_buf.clear();
                    st.free_out_pool.push(job.out_buf);
                    if !job.tail_buf.is_empty() {
                        st.free_tail_pool.push(job.tail_buf);
                    }
                    cv.notify_all();
                    break;
                }
                let total_chunk = (job.prefix_len + job.tail_len) as u64;
                let chunk_h = crc32fast::Hasher::new_with_initial_len(job.crc, total_chunk);
                st.member_crc.combine(&chunk_h);
                st.member_out_bytes += total_chunk;
                st.next_write_seq += 1;
                job.out_buf.clear();
                st.free_out_pool.push(job.out_buf);
                if !job.tail_buf.is_empty() {
                    st.free_tail_pool.push(job.tail_buf);
                }
                cv.notify_all();
            }
        });

        let st = shared.into_inner().unwrap();
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bitpos = st.member_end_bitpos.ok_or("unexpected EOF")?;
        let got_crc = st.member_crc.finalize();
        let end_byte = (end_bitpos / 8) as usize;
        pos = verify_trailer(raw, end_byte, got_crc, st.member_out_bytes as u32)?;

        stats.members += 1;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_recoveries;
        stats.extinct_chunks += st.extinct_chunks;
        stats.extinct_by_stored += st.extinct_by_stored;
        stats.out_bytes += st.member_out_bytes;
        stats.prefix_bytes += st.member_prefix_bytes;
        stats.tail_bytes += st.member_tail_bytes;
        stats.tok_bytes += st.tok_bytes;
        stats.crc32_last = got_crc;

        free_tok_pool = st.free_tok_pool;
        free_out_pool = st.free_out_pool;
        free_tail_pool = st.free_tail_pool;
    }

    scratch.free_tok_pool = free_tok_pool;
    scratch.free_out_pool = free_out_pool;
    scratch.free_tail_pool = free_tail_pool;
    Ok(stats)
}
