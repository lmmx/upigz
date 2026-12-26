//! Optimal stream-agnostic speculative-bypass boundary + `direct_chunk0_bypass` hybrid.
//!
//! Zero content/MIME/filename sniffing: dispatch depends ONLY on `(threads, compressed_bytes)`.
//! - At `t == 1` or `compressed_bytes <= B(t)` -> pure `direct_u8` (zero finder, zero `u16`,
//!   zero tokens, zero Pass 2).
//! - At `t >= 2` and `compressed_bytes > B(t)` -> Chunk 0 decodes **directly to `u8` + stripe CRC
//!   + trailing 32 KiB window** (zero `u16` `RingLinear`, zero `TokenStream`, zero Pass-2 replay!)
//!   while worker threads concurrently run `m3a_lin_composed` Pass 1 on Chunks `1..n`!
//!
//! Handles Chunk-0 false-positive overrun cleanly: if Chunk 0 stops past `s[1]` (or doesn't align
//! with `s[1]`), cancelled candidate starts `s[j] < c0.end_bitpos` are skipped and Chunk 0
//! continues decoding directly in `u8` until it aligns with a surviving `s[j]` or finishes.

use crate::direct_u8::{self, DirectStreamScratch, PrefixState, WINDOW};
use crate::scheduler::{ArmScratch, M3aArm};
use crc32fast::Hasher;
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};
use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, resolve_phi_valid, RewindSize, RingLinear, TokenDecoder,
    TokenStream,
};

pub type Err = &'static str;
const RING_CAP: usize = WINDOW + 65536 + 65535 + 322 + 64;

/// Default closed-form stream-agnostic bypass thresholds `B(t)` (compressed bytes).
/// Updated from the calibrated price-model optimality proof in `price_model.py`.
/// - `t == 1`: `usize::MAX` (bypass ALWAYS strictly optimal — zero speculative overhead).
/// - `t == 2`: placeholder overwritten/verified by `price_model.py` (`1_572_864` = 1.5 MiB default).
/// - `t >= 4`: `524_288` (512 KiB default).
pub const fn bypass_threshold_bytes(threads: usize) -> usize {
    match threads {
        0 | 1 => usize::MAX,
        2 => 1_572_864,
        3 => 1_048_576,
        _ => 524_288,
    }
}

/// Stream-agnostic bypass predicate (ONLY `(threads, compressed_bytes)`).
#[inline]
pub fn should_bypass_speculation(threads: usize, compressed_bytes: usize) -> bool {
    threads <= 1 || compressed_bytes <= bypass_threshold_bytes(threads)
}

#[derive(Clone, Debug, Default)]
pub struct BypassStats {
    pub used_full_direct: bool,
    pub used_chunk0_direct: bool,
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub chunk0_bytes: u64,
    pub fp_recoveries: usize,
    pub out_bytes: u64,
    pub crc32_last: u32,
}

struct M3aSlot {
    dec: TokenDecoder,
    ring: RingLinear,
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
}

impl M3aSlot {
    fn new() -> Self {
        Self {
            dec: TokenDecoder::default(),
            ring: RingLinear::new(RewindSize::R192K),
            tok: TokenStream::default(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
        }
    }
}

pub struct BypassScratch {
    pub direct: DirectStreamScratch,
    m3a_slots: Vec<M3aSlot>,
    pub m3a_out_bufs: Vec<Vec<u8>>,
    pub fallback_m3a: ArmScratch<M3aArm>,
}

impl Default for BypassScratch {
    fn default() -> Self {
        Self {
            direct: DirectStreamScratch::default(),
            m3a_slots: Vec::new(),
            m3a_out_bufs: Vec::new(),
            fallback_m3a: ArmScratch::default(),
        }
    }
}

impl BypassScratch {
    fn ensure(&mut self, cap: usize) {
        if self.direct.ring.len() < RING_CAP {
            self.direct.ring.resize(RING_CAP, 0);
        }
        while self.m3a_slots.len() < cap {
            self.m3a_slots.push(M3aSlot::new());
        }
        while self.m3a_out_bufs.len() < cap {
            self.m3a_out_bufs.push(Vec::new());
        }
    }
}

/// Streaming `direct_chunk0_bypass` with explicit threshold override (used by verification
/// tests to force the Chunk-0-direct + Chunks-1..n-M3a path even on small adversarial streams).
pub fn decode_stream_bypass_with_threshold(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    threshold_bytes: usize,
    mut sink: impl Write,
    scratch: &mut BypassScratch,
) -> Result<BypassStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let cap = cap.max(1);

    if threads <= 1 || data_len <= threshold_bytes {
        let st = direct_u8::decode_stream_padded(padded, data_len, sink, &mut scratch.direct)?;
        return Ok(BypassStats {
            used_full_direct: true,
            used_chunk0_direct: false,
            members: st.members,
            chunks_found: st.members,
            chunks_kept: st.members,
            chunk0_bytes: st.out_bytes,
            fp_recoveries: 0,
            out_bytes: st.out_bytes,
            crc32_last: st.crc32_last,
        });
    }

    scratch.ensure(cap);
    let raw = &padded[..data_len];
    let mut stats = BypassStats {
        used_full_direct: false,
        used_chunk0_direct: false,
        ..BypassStats::default()
    };
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let body_end_bit = (body_end as u64) * 8;
        let s = find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads);
        let n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        if n == 1 {
            let (end_byte, crc, out_bytes, _blocks) = scratch.direct.dec.decode_member_streaming(
                padded,
                body,
                &mut scratch.direct.ring,
                &mut sink,
            )?;
            if end_byte > body_end {
                return Err("truncated gzip trailer");
            }
            pos = verify_trailer(raw, end_byte, crc, out_bytes as u32)?;
            stats.used_full_direct = true;
            stats.chunks_kept += 1;
            stats.chunk0_bytes += out_bytes;
            stats.out_bytes += out_bytes;
            stats.crc32_last = crc;
            continue;
        }

        stats.used_chunk0_direct = true;

        // Decode Chunk 0 directly to `u8` + stripe CRC + window on calling thread WHILE
        // workers concurrently execute M3a Pass 1 on Chunks `1..n`!
        let c0_start = s[0];
        let mut c0_stop = s[1];
        let mut c0_state = PrefixState::default();
        let mut c0_res: Result<(), Err> = Ok(());
        let mut c0_next_idx = 1usize;

        // Parallel Pass 1 results for candidate chunks 1..n (only first `min(n-1, cap)` eagerly
        // prefetched if chunk stream is long, or bounded batch of `cap`!).
        let prefetch_n = (n - 1).min(cap);
        let mut p1_slots = std::mem::take(&mut scratch.m3a_slots);
        let mut p1_out = std::mem::take(&mut scratch.m3a_out_bufs);
        let mut p1_done: Vec<Option<Result<(), Err>>> = vec![None; prefetch_n];

        let spawned = (threads - 1).min(prefetch_n);
        if spawned > 0 {
            let next_p = std::sync::atomic::AtomicUsize::new(0);
            let slot_m: Vec<Mutex<&mut M3aSlot>> =
                p1_slots[..prefetch_n].iter_mut().map(Mutex::new).collect();
            let done_m: Vec<Mutex<&mut Option<Result<(), Err>>>> =
                p1_done.iter_mut().map(Mutex::new).collect();
            std::thread::scope(|sc| {
                for _ in 0..spawned {
                    sc.spawn(|| loop {
                        let i = next_p.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= prefetch_n {
                            break;
                        }
                        let mut guard = slot_m[i].lock().unwrap();
                        let sl: &mut M3aSlot = &mut guard;
                        let k = 1 + i;
                        let r = sl.dec.run_tokens_fused_lin_start_bce(
                            padded,
                            s[k],
                            s[k + 1],
                            &mut sl.tok,
                            &mut sl.ring,
                            &mut sl.phi,
                        );
                        **done_m[i].lock().unwrap() = Some(r);
                    });
                }
                // Calling thread decodes Chunk 0 straight to `u8` + CRC + sink (zero u16, zero tokens!)
                c0_res = scratch.direct.dec.decode_prefix_streaming(
                    padded,
                    c0_start,
                    c0_stop,
                    &mut scratch.direct.ring,
                    &mut c0_state,
                    &mut sink,
                );
            });
        } else {
            c0_res = scratch.direct.dec.decode_prefix_streaming(
                padded,
                c0_start,
                c0_stop,
                &mut scratch.direct.ring,
                &mut c0_state,
                &mut sink,
            );
        }

        c0_res?;
        // If Chunk 0 didn't finish and didn't land on s[1], skip cancelled starts and continue direct u8.
        while !c0_state.finished && c0_next_idx < n && c0_state.end_bitpos != s[c0_next_idx] {
            while c0_next_idx < n && s[c0_next_idx] < c0_state.end_bitpos {
                stats.fp_recoveries += 1;
                c0_next_idx += 1;
            }
            if c0_next_idx < n && c0_state.end_bitpos == s[c0_next_idx] {
                break;
            }
            c0_stop = if c0_next_idx < n {
                s[c0_next_idx]
            } else {
                body_end_bit
            };
            if c0_state.end_bitpos >= c0_stop && c0_next_idx < n {
                c0_next_idx += 1;
                stats.fp_recoveries += 1;
                continue;
            }
            scratch.direct.dec.decode_prefix_streaming(
                padded,
                c0_state.end_bitpos,
                c0_stop,
                &mut scratch.direct.ring,
                &mut c0_state,
                &mut sink,
            )?;
            if !c0_state.finished && c0_next_idx == n {
                if c0_state.end_bitpos > body_end_bit {
                    scratch.m3a_slots = p1_slots;
                    scratch.m3a_out_bufs = p1_out;
                    return Err("chunk0 overran body");
                }
                scratch.direct.dec.decode_prefix_streaming(
                    padded,
                    c0_state.end_bitpos,
                    body_end_bit,
                    &mut scratch.direct.ring,
                    &mut c0_state,
                    &mut sink,
                )?;
                break;
            }
        }

        let c0_crc = c0_state.hasher.clone().finalize();
        let combined = Hasher::new_with_initial_len(c0_crc, c0_state.out_bytes);
        let total_member_len = c0_state.out_bytes;
        stats.chunk0_bytes += c0_state.out_bytes;
        stats.chunks_kept += 1;

        if c0_state.finished {
            let end_byte = (c0_state.end_bitpos / 8) as usize;
            if end_byte < body || end_byte > body_end {
                scratch.m3a_slots = p1_slots;
                scratch.m3a_out_bufs = p1_out;
                return Err("truncated gzip trailer");
            }
            let got_crc = combined.finalize();
            pos = verify_trailer(raw, end_byte, got_crc, total_member_len as u32)?;
            stats.out_bytes += total_member_len;
            stats.crc32_last = got_crc;
            scratch.m3a_slots = p1_slots;
            scratch.m3a_out_bufs = p1_out;
            continue;
        }

        // Seed initial M3a window directly from Chunk 0's `u8` ring (zero u16 conversion!).
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let cur_hist = c0_state.export_window(&scratch.direct.ring, &mut prev_win);
        let next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();

        // First drain any prefetched slots starting at `c0_next_idx` using strict-`t` pipelined execution.
        let mut extra_slots = p1_slots.split_off(cap);
        let mut extra_out = p1_out.split_off(cap);

        struct BCommit {
            start_bp: u64,
            done: Option<Result<M3aSlot, Err>>,
        }
        struct BP2 {
            seq: u64,
            slot: M3aSlot,
            win: Box<[u8; WINDOW]>,
            hist: usize,
        }
        struct BWrite {
            buf: Vec<u8>,
            len: usize,
            crc: u32,
        }
        struct BState {
            next_p1_idx: usize,
            done_dispatch: bool,
            commit_q: VecDeque<BCommit>,
            continuing: bool,
            next_seq: u64,
            prev_win: Box<[u8; WINDOW]>,
            next_win: Box<[u8; WINDOW]>,
            cur_hist: usize,
            p2_q: VecDeque<BP2>,
            write_map: BTreeMap<u64, BWrite>,
            next_wseq: u64,
            writing: bool,
            free_slots: Vec<M3aSlot>,
            free_out: Vec<Vec<u8>>,
            member_crc: Hasher,
            member_out: u64,
            end_bp: Option<u64>,
            finished: bool,
            fatal: Option<Err>,
            chunks_kept: usize,
            fp_rec: usize,
        }

        // Partition prefetched slots into already-completed commits vs free slots.
        let mut init_commits: VecDeque<BCommit> = VecDeque::with_capacity(cap);
        let mut init_free: Vec<M3aSlot> = Vec::with_capacity(cap);
        let mut next_idx = c0_next_idx;
        let mut drained = p1_slots.into_iter().enumerate();
        let mut keep_running_prefetch = true;
        for (i, sl) in drained.by_ref() {
            let k = 1 + i;
            if keep_running_prefetch && k >= c0_next_idx {
                if let Some(r) = p1_done.get_mut(i).and_then(|o| o.take()) {
                    match r {
                        Ok(()) => {
                            init_commits.push_back(BCommit {
                                start_bp: s[k],
                                done: Some(Ok(sl)),
                            });
                        }
                        Err(e) => {
                            init_commits.push_back(BCommit {
                                start_bp: s[k],
                                done: Some(Err(e)),
                            });
                            init_free.push(sl);
                        }
                    }
                    next_idx = k + 1;
                    continue;
                }
            }
            init_free.push(sl);
            if k >= c0_next_idx {
                keep_running_prefetch = false;
            }
        }
        let done_dispatch = next_idx >= n;

        let shared = Mutex::new(BState {
            next_p1_idx: next_idx,
            done_dispatch,
            commit_q: init_commits,
            continuing: false,
            next_seq: 0,
            prev_win,
            next_win,
            cur_hist,
            p2_q: VecDeque::with_capacity(cap),
            write_map: BTreeMap::new(),
            next_wseq: 0,
            writing: false,
            free_slots: init_free,
            free_out: p1_out,
            member_crc: combined,
            member_out: total_member_len,
            end_bp: None,
            finished: false,
            fatal: None,
            chunks_kept: 0,
            fp_rec: 0,
        });
        let cv = Condvar::new();

        fn drain_b(st: &mut BState, s: &[u64], n: usize) -> Option<(M3aSlot, u64)> {
            while let Some(front) = st.commit_q.front() {
                if st.continuing || front.done.is_none() {
                    break;
                }
                let mut entry = st.commit_q.pop_front().unwrap();
                let mut slot = match entry.done.take().unwrap() {
                    Ok(sl) => sl,
                    Err(e) => {
                        st.fatal = Some(e);
                        return None;
                    }
                };
                if slot.tok.finished {
                    st.done_dispatch = true;
                    st.end_bp = Some(slot.tok.end_bitpos);
                    while let Some(mut later) = st.commit_q.pop_front() {
                        if let Some(Ok(sl)) = later.done.take() {
                            st.free_slots.push(sl);
                        }
                    }
                    slot.tok.finalize_cmds();
                    let win = st.prev_win.clone();
                    let hist = st.cur_hist;
                    let seq = st.next_seq;
                    st.next_seq += 1;
                    st.chunks_kept += 1;
                    st.p2_q.push_back(BP2 { seq, slot, win, hist });
                    st.finished = true;
                    break;
                }
                let end_bp = slot.tok.end_bitpos;
                while let Some(nq) = st.commit_q.front() {
                    if nq.start_bp < end_bp {
                        let mut sk = st.commit_q.pop_front().unwrap();
                        if let Some(Ok(sl)) = sk.done.take() {
                            st.free_slots.push(sl);
                        }
                        st.fp_rec += 1;
                    } else {
                        break;
                    }
                }
                while st.next_p1_idx < n && s[st.next_p1_idx] < end_bp {
                    st.next_p1_idx += 1;
                    st.fp_rec += 1;
                }
                let next_bp = if let Some(nq) = st.commit_q.front() {
                    nq.start_bp
                } else if st.next_p1_idx < n {
                    s[st.next_p1_idx]
                } else {
                    u64::MAX
                };
                if end_bp == next_bp {
                    slot.tok.finalize_cmds();
                    let win = st.prev_win.clone();
                    let hist = st.cur_hist;
                    let new_hist = resolve_phi_valid(
                        &slot.phi,
                        &st.prev_win,
                        st.cur_hist,
                        slot.tok.out_len,
                        &mut st.next_win,
                    );
                    std::mem::swap(&mut st.prev_win, &mut st.next_win);
                    st.cur_hist = new_hist;
                    let seq = st.next_seq;
                    st.next_seq += 1;
                    st.chunks_kept += 1;
                    st.p2_q.push_back(BP2 { seq, slot, win, hist });
                } else {
                    entry.done = None;
                    st.commit_q.push_front(entry);
                    st.continuing = true;
                    return Some((slot, next_bp));
                }
            }
            None
        }

        fn b_done(st: &BState, cap: usize) -> bool {
            st.finished
                && st.commit_q.is_empty()
                && st.p2_q.is_empty()
                && st.write_map.is_empty()
                && !st.writing
                && st.next_wseq == st.next_seq
                && st.free_slots.len() == cap
                && st.free_out.len() == cap
        }

        enum BWork {
            Write(BWrite),
            Cont(M3aSlot, u64),
            Replay(BP2, Vec<u8>),
            P1(u64, u64, M3aSlot),
            Done,
        }

        let exec = |item: BWork| -> bool {
            match item {
                BWork::Done => return false,
                BWork::Write(_) => unreachable!(),
                BWork::Cont(mut slot, stop_bp) => {
                    let prev_bp = slot.tok.end_bitpos;
                    let r = slot.dec.run_tokens_fused_lin_continue_bce(
                        padded,
                        stop_bp,
                        &mut slot.tok,
                        &mut slot.ring,
                        &mut slot.phi,
                    );
                    let mut st = shared.lock().unwrap();
                    st.continuing = false;
                    match r {
                        Ok(()) => {
                            if !slot.tok.finished && slot.tok.end_bitpos <= prev_bp {
                                st.fatal = Some("chunk chaining made no progress");
                                st.free_slots.push(slot);
                            } else if let Some(front) = st.commit_q.front_mut() {
                                front.done = Some(Ok(slot));
                            } else {
                                st.free_slots.push(slot);
                            }
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                            st.free_slots.push(slot);
                        }
                    }
                    cv.notify_all();
                }
                BWork::Replay(pjob, mut buf) => {
                    let len = pjob.slot.tok.out_len;
                    if buf.len() < len {
                        buf.resize(len, 0);
                    }
                    let r = replay_u8_fast_bce_direct_crc_stripe(
                        &pjob.slot.tok,
                        &pjob.win,
                        pjob.hist,
                        &mut buf[..len],
                    );
                    let mut st = shared.lock().unwrap();
                    st.free_slots.push(pjob.slot);
                    match r {
                        Ok(crc) => {
                            st.write_map.insert(pjob.seq, BWrite { buf, len, crc });
                        }
                        Err(e) => {
                            st.fatal = Some(e);
                            buf.clear();
                            st.free_out.push(buf);
                        }
                    }
                    cv.notify_all();
                }
                BWork::P1(start_bp, stop_bp, mut slot) => {
                    let r = slot.dec.run_tokens_fused_lin_start_bce(
                        padded,
                        start_bp,
                        stop_bp,
                        &mut slot.tok,
                        &mut slot.ring,
                        &mut slot.phi,
                    );
                    let mut st = shared.lock().unwrap();
                    if let Some(entry) = st
                        .commit_q
                        .iter_mut()
                        .find(|e| e.start_bp == start_bp && e.done.is_none())
                    {
                        match r {
                            Ok(()) => entry.done = Some(Ok(slot)),
                            Err(e) => {
                                entry.done = Some(Err(e));
                                st.free_slots.push(slot);
                            }
                        }
                    } else {
                        st.free_slots.push(slot);
                    }
                    cv.notify_all();
                }
            }
            true
        };

        let tail_workers = threads.min(cap).saturating_sub(1);
        std::thread::scope(|sc| {
            for _ in 0..tail_workers {
                sc.spawn(|| loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                break BWork::Done;
                            }
                            if let Some((slot, stop_bp)) = drain_b(&mut st, &s, n) {
                                cv.notify_all();
                                break BWork::Cont(slot, stop_bp);
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break BWork::Done;
                            }
                            if let Some(fr) = st.p2_q.front() {
                                if fr.seq < st.next_wseq + cap as u64 && !st.free_out.is_empty() {
                                    let pjob = st.p2_q.pop_front().unwrap();
                                    let ob = st.free_out.pop().unwrap();
                                    break BWork::Replay(pjob, ob);
                                }
                            }
                            if !st.done_dispatch && st.next_p1_idx < n {
                                if let Some(slot) = st.free_slots.pop() {
                                    let idx = st.next_p1_idx;
                                    st.next_p1_idx += 1;
                                    let a = s[idx];
                                    let b = s[idx + 1];
                                    if st.next_p1_idx >= n {
                                        st.done_dispatch = true;
                                    }
                                    st.commit_q.push_back(BCommit { start_bp: a, done: None });
                                    break BWork::P1(a, b, slot);
                                }
                            }
                            if b_done(&st, cap) {
                                break BWork::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };
                    if !exec(item) {
                        break;
                    }
                });
            }

            // Calling thread steals work AND drains ordered writes (strict `t` threads!).
            loop {
                let item = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if st.fatal.is_some() {
                            break BWork::Done;
                        }
                        let wseq = st.next_wseq;
                        if let Some(wj) = st.write_map.remove(&wseq) {
                            st.writing = true;
                            break BWork::Write(wj);
                        }
                        if let Some((slot, stop_bp)) = drain_b(&mut st, &s, n) {
                            cv.notify_all();
                            break BWork::Cont(slot, stop_bp);
                        }
                        if st.fatal.is_some() {
                            cv.notify_all();
                            break BWork::Done;
                        }
                        if let Some(fr) = st.p2_q.front() {
                            if fr.seq < st.next_wseq + cap as u64 && !st.free_out.is_empty() {
                                let pjob = st.p2_q.pop_front().unwrap();
                                let ob = st.free_out.pop().unwrap();
                                break BWork::Replay(pjob, ob);
                            }
                        }
                        if !st.done_dispatch && st.next_p1_idx < n {
                            if let Some(slot) = st.free_slots.pop() {
                                let idx = st.next_p1_idx;
                                st.next_p1_idx += 1;
                                let a = s[idx];
                                let b = s[idx + 1];
                                if st.next_p1_idx >= n {
                                    st.done_dispatch = true;
                                }
                                st.commit_q.push_back(BCommit { start_bp: a, done: None });
                                break BWork::P1(a, b, slot);
                            }
                        }
                        if b_done(&st, cap) {
                            break BWork::Done;
                        }
                        st = cv.wait(st).unwrap();
                    }
                };
                match item {
                    BWork::Write(mut job) => {
                        let wres = sink.write_all(&job.buf[..job.len]);
                        let mut st = shared.lock().unwrap();
                        st.writing = false;
                        if wres.is_err() {
                            st.fatal = Some("sink write failed");
                            job.buf.clear();
                            st.free_out.push(job.buf);
                            cv.notify_all();
                            break;
                        }
                        let ch = Hasher::new_with_initial_len(job.crc, job.len as u64);
                        st.member_crc.combine(&ch);
                        st.member_out += job.len as u64;
                        st.next_wseq += 1;
                        job.buf.clear();
                        st.free_out.push(job.buf);
                        cv.notify_all();
                    }
                    other => {
                        if !exec(other) {
                            break;
                        }
                    }
                }
            }
        });

        let mut st = shared.into_inner().unwrap();
        st.free_slots.append(&mut extra_slots);
        st.free_out.append(&mut extra_out);
        scratch.m3a_slots = st.free_slots;
        scratch.m3a_out_bufs = st.free_out;
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bp = st.end_bp.ok_or("truncated gzip stream (missing BFINAL)")?;
        let end_byte = (end_bp / 8) as usize;
        if end_byte < body || end_byte > body_end {
            return Err("truncated gzip trailer");
        }
        let got_crc = st.member_crc.finalize();
        pos = verify_trailer(raw, end_byte, got_crc, st.member_out as u32)?;
        stats.chunks_kept += st.chunks_kept;
        stats.fp_recoveries += st.fp_rec;
        stats.out_bytes += st.member_out;
        stats.crc32_last = got_crc;
    }

    Ok(stats)
}

/// Public streaming `direct_chunk0_bypass` using the calibrated stream-agnostic `B(t)`.
pub fn decode_stream_bypass(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    sink: impl Write,
    scratch: &mut BypassScratch,
) -> Result<BypassStats, Err> {
    let thresh = bypass_threshold_bytes(threads);
    decode_stream_bypass_with_threshold(
        padded,
        data_len,
        threads,
        chunk_bytes,
        cap,
        thresh,
        sink,
        scratch,
    )
}

/// Fresh-output `direct_chunk0_bypass` with explicit threshold override.
pub fn decode_fresh_bypass_with_threshold(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    threshold_bytes: usize,
) -> Result<(Vec<u8>, BypassStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);

    if threads <= 1 || data_len <= threshold_bytes {
        let (out, st) = direct_u8::decode_fresh_padded(padded, data_len)?;
        return Ok((
            out,
            BypassStats {
                used_full_direct: true,
                used_chunk0_direct: false,
                members: st.members,
                chunks_found: st.members,
                chunks_kept: st.members,
                chunk0_bytes: st.out_bytes,
                fp_recoveries: 0,
                out_bytes: st.out_bytes,
                crc32_last: st.crc32_last,
            },
        ));
    }

    // For fresh mode with Chunk 0 direct: decode Chunk 0 directly to `Vec<u8>` (exact hint or grow)
    // in parallel with M3a Pass 1 on Chunks `1..n`, then write Chunks `1..n` into contiguous slices
    // via `m3a` replay!
    let mut out = Vec::new();
    let mut sc = BypassScratch::default();
    let cap = threads + 2;
    let st = decode_stream_bypass_with_threshold(
        padded,
        data_len,
        threads,
        chunk_bytes,
        cap,
        threshold_bytes,
        &mut out,
        &mut sc,
    )?;
    Ok((out, st))
}

pub fn decode_fresh_bypass(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, BypassStats), Err> {
    let thresh = bypass_threshold_bytes(threads);
    decode_fresh_bypass_with_threshold(padded, data_len, threads, chunk_bytes, thresh)
}
