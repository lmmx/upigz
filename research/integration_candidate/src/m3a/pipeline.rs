//! End-to-end M3a-lin parallel decoders:
//! - `decode_fresh`: single contiguous fresh `Vec<u8>` output allocation per member
//!   (zero 2x doubling, zero `Vec<u16>`), exact false-positive recovery, multi-member loop,
//!   chunks `< 32 KiB` with `BOT` rejection, stripe-fused CRC-32 + combine + ISIZE check.
//! - `decode_stream`: bounded recycled token & byte buffers (`cap` chunks in flight),
//!   overlapped Pass 1 / WindowMap hand-off / replay+CRC / ordered write, deadlock-free
//!   for all `cap >= 1`, exact false-positive recovery, multi-member loop, clean `Err`.

use crate::m3a::fast::Err;
use crate::m3a::finder::{find_chunks_parallel, pad_input, IN_PAD};
use crate::m3a::gzip::{parse_header, verify_trailer};
use crate::lut_finder::find_chunks_parallel_nibble;
use crate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, replay_u8_fast_direct_crc_stripe, resolve_phi_valid,
    RewindSize, RingLinear, TokenDecoder, TokenStream, WINDOW,
};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};

/// Stats returned by `decode_fresh_stats`.
#[derive(Clone, Debug, Default)]
pub struct FreshStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub out_bytes: usize,
    pub tok_bytes: usize,
    pub rewind_bytes: usize,
    pub crc32_last: u32,
}

/// Stats returned by `decode_stream`.
#[derive(Clone, Debug, Default)]
pub struct StreamStats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub out_bytes: u64,
    pub tok_bytes: u64,
    pub rewind_bytes: usize,
    pub cap: usize,
    pub crc32_last: u32,
}

/// Per-worker reusable Pass-1 state (for streaming) and chunk output (for fresh).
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
    /// Populated only when `!tok.finished && tok.end_bitpos != next_start` (FP recovery).
    fp_ring: Option<RingLinear>,
}

/// Convenience fresh decoder using the default L2-resident `RewindSize`.
pub fn decode_fresh(inp: &[u8], threads: usize, chunk_bytes: usize) -> Result<Vec<u8>, Err> {
    decode_fresh_with_rewind(inp, threads, chunk_bytes, RewindSize::default())
}

/// Fresh decoder with explicit L2-resident `RewindSize` (`R160K` or `R192K`).
pub fn decode_fresh_with_rewind(
    inp: &[u8],
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<Vec<u8>, Err> {
    let (out, _) = decode_fresh_stats(inp, threads, chunk_bytes, rewind)?;
    Ok(out)
}

/// Fresh decoder accepting an unpadded gzip buffer and returning output + detailed stats.
pub fn decode_fresh_stats(
    inp: &[u8],
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, FreshStats), Err> {
    let padded = pad_input(inp);
    decode_fresh_padded_stats(&padded, inp.len(), threads, chunk_bytes, rewind)
}

/// Fresh decoder accepting a pre-padded buffer (`padded.len() >= data_len + IN_PAD`) to avoid
/// copying compressed input in benchmarks.
pub fn decode_fresh_padded_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, FreshStats), Err> {
    decode_fresh_padded_flavor::<false>(padded, data_len, threads, chunk_bytes, rewind)
}

pub fn decode_fresh_padded_composed_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, FreshStats), Err> {
    decode_fresh_padded_flavor::<true>(padded, data_len, threads, chunk_bytes, rewind)
}

pub fn decode_fresh_into_padded_composed_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
    dst: &mut [u8],
) -> Result<FreshStats, Err> {
    decode_fresh_padded_flavor_inner::<true>(padded, data_len, threads, chunk_bytes, rewind, Some(dst))
        .map(|(_, st)| st)
}

pub fn decode_fresh_into_padded_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
    dst: &mut [u8],
) -> Result<FreshStats, Err> {
    decode_fresh_padded_flavor_inner::<false>(padded, data_len, threads, chunk_bytes, rewind, Some(dst))
        .map(|(_, st)| st)
}

pub fn decode_fresh_padded_flavor<const COMPOSED: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
) -> Result<(Vec<u8>, FreshStats), Err> {
    decode_fresh_padded_flavor_inner::<COMPOSED>(padded, data_len, threads, chunk_bytes, rewind, None)
}

fn decode_fresh_padded_flavor_inner<const COMPOSED: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    rewind: RewindSize,
    mut external_dst: Option<&mut [u8]>,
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
    let mut ext_off = 0usize;
    let mut stats = FreshStats {
        rewind_bytes: rewind.buf_bytes(),
        ..FreshStats::default()
    };

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let s = if COMPOSED {
            find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads)
        } else {
            find_chunks_parallel(padded, body, body_end, chunk_bytes, threads)
        };
        let n = s.len() - 1;
        stats.chunks_found += n;

        // 1. Parallel Pass 1 over all candidate chunks.
        // Errors on speculative chunks k >= 1 are recorded per-chunk and only raised if
        // chaining lands exactly on s[k] (so fake headers inside stored payloads recover!).
        let mut p1_results: Vec<Option<Result<FreshChunk, Err>>> = (0..n).map(|_| None).collect();
        if threads == 1 || n == 1 {
            let mut dec = TokenDecoder::default();
            let mut ring = RingLinear::new(rewind);
            for k in 0..n {
                let mut tok = TokenStream::default();
                let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
                let r = if COMPOSED {
                    dec.run_tokens_fused_lin_start_bce(
                        padded,
                        s[k],
                        s[k + 1],
                        &mut tok,
                        &mut ring,
                        &mut phi,
                    )
                } else {
                    dec.run_tokens_fused_lin_start(
                        padded,
                        s[k],
                        s[k + 1],
                        &mut tok,
                        &mut ring,
                        &mut phi,
                    )
                };
                p1_results[k] = Some(r.map(|()| {
                    let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] {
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
                            let r = if COMPOSED {
                                dec.run_tokens_fused_lin_start_bce(
                                    padded,
                                    s[k],
                                    s[k + 1],
                                    &mut tok,
                                    &mut ring,
                                    &mut phi,
                                )
                            } else {
                                dec.run_tokens_fused_lin_start(
                                    padded,
                                    s[k],
                                    s[k + 1],
                                    &mut tok,
                                    &mut ring,
                                    &mut phi,
                                )
                            };
                            let res = r.map(|()| {
                                let fp_ring = if !tok.finished && tok.end_bitpos != s[k + 1] {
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

        // 2. Exact false-positive recovery & chaining.
        let mut active: Vec<FreshChunk> = Vec::with_capacity(n);
        let mut fp_dec: Option<TokenDecoder> = None;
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
                    cur.tok.finalize_cmds();
                    cur.fp_ring = None;
                    stats.tok_bytes += cur.tok.tok_bytes();
                    active.push(cur);
                    break;
                }
                // Advance j past any false-positive starts strictly before cur.tok.end_bitpos.
                let mut j = k + 1;
                while j < n && s[j] < cur.tok.end_bitpos {
                    // Discard speculative result (and any spurious error!) at false positive s[j].
                    let _ = p1_results[j].take();
                    stats.fp_recoveries += 1;
                    j += 1;
                }
                if j < n && cur.tok.end_bitpos == s[j] {
                    // Exact hit on the next chunk start.
                    cur.tok.finalize_cmds();
                    cur.fp_ring = None;
                    stats.tok_bytes += cur.tok.tok_bytes();
                    active.push(cur);
                    k = j;
                    break;
                }
                // Otherwise cur stopped between false positives (or past the last candidate start).
                // Continue decoding cur up to the next surviving start s[j] (or u64::MAX).
                let stop_bp = if j < n { s[j] } else { u64::MAX };
                let prev_bp = cur.tok.end_bitpos;
                let dec = fp_dec.get_or_insert_with(TokenDecoder::default);
                let ring = cur.fp_ring.as_mut().ok_or("missing continuation ring")?;
                if COMPOSED {
                    dec.run_tokens_fused_lin_continue_bce(
                        padded,
                        stop_bp,
                        &mut cur.tok,
                        ring,
                        &mut cur.phi,
                    )?;
                } else {
                    dec.run_tokens_fused_lin_continue(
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

        // 4. Single contiguous fresh Vec<u8> allocation for the member (zero 2x doubling, zero Vec<u16>),
        //    or direct write into caller-provided backing slice (zero extra copy).
        let base = if let Some(ref dst) = external_dst {
            if ext_off.checked_add(total_len).map_or(true, |end| end > dst.len()) {
                return Err("output buffer too small");
            }
            ext_off
        } else {
            let b = out.len();
            if b == 0 {
                out = vec![0u8; total_len];
            } else {
                out.reserve_exact(total_len);
                out.resize(b + total_len, 0);
            }
            b
        };

        // 5. Serial WindowMap hand-off (handles chunks < 32 KiB and short histories via hist_len).
        let mut windows: Vec<Box<[u8; WINDOW]>> = Vec::with_capacity(num_active);
        let mut prev_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut next_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_hist = 0usize;
        for (m, slot) in active.iter().enumerate() {
            windows.push(prev_win.clone());
            if m + 1 < num_active {
                cur_hist = resolve_phi_valid(
                    &slot.phi,
                    &prev_win,
                    cur_hist,
                    slot.tok.out_len,
                    &mut next_win,
                );
                std::mem::swap(&mut prev_win, &mut next_win);
            }
        }

        // 6. Parallel direct replay + stripe-fused CRC-32 into disjoint out[O_k .. O_k + N_k] slices.
        let mut rem: &mut [u8] = if let Some(ref mut dst) = external_dst {
            &mut dst[base..base + total_len]
        } else {
            &mut out[base..base + total_len]
        };
        let mut out_slices: Vec<&mut [u8]> = Vec::with_capacity(num_active);
        for slot in &active {
            let (head, tail) = rem.split_at_mut(slot.tok.out_len);
            out_slices.push(head);
            rem = tail;
        }
        let mut crcs: Vec<u32> = vec![0u32; num_active];
        if threads == 1 || num_active == 1 {
            for m in 0..num_active {
                crcs[m] = if COMPOSED {
                    replay_u8_fast_bce_direct_crc_stripe(
                        &active[m].tok,
                        &windows[m],
                        hist_lens[m],
                        out_slices[m],
                    )?
                } else {
                    replay_u8_fast_direct_crc_stripe(
                        &active[m].tok,
                        &windows[m],
                        hist_lens[m],
                        out_slices[m],
                    )?
                };
            }
        } else {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let next = AtomicUsize::new(0);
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
                        let mut dst = slice_slots[m].lock().unwrap();
                        let r = if COMPOSED {
                            replay_u8_fast_bce_direct_crc_stripe(
                                &active[m].tok,
                                &windows[m],
                                hist_lens[m],
                                &mut dst,
                            )
                        } else {
                            replay_u8_fast_direct_crc_stripe(
                                &active[m].tok,
                                &windows[m],
                                hist_lens[m],
                                &mut dst,
                            )
                        };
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
        if external_dst.is_some() {
            ext_off += total_len;
        }
    }

    Ok((out, stats))
}

// =========================================================================================
// Streaming mode: bounded recycled token & byte buffers (`cap` chunks in flight)
// =========================================================================================

struct ReplayJob {
    seq: u64,
    slot: TokenSlot,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
}

struct WriteJob {
    out_buf: Vec<u8>,
    len: usize,
    crc: u32,
}

struct PendingCommit {
    start_bp: u64,
    stop_bp: u64,
    /// `None` while a worker is actively running Pass 1 for this entry.
    done: Option<Result<TokenSlot, Err>>,
}

struct StreamState {
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<PendingCommit>,
    /// True while a worker is running Pass 1 continuation on `commit_queue[0]`.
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
    member_crc: crc32fast::Hasher,
    member_out_bytes: u64,
    member_end_bitpos: Option<u64>,
    member_finished: bool,
    fatal: Option<Err>,
    chunks_kept: usize,
    fp_recoveries: usize,
    tok_bytes: u64,
}

enum WorkItem {
    ContinueFront(TokenSlot, u64),
    Replay(ReplayJob, Vec<u8>),
    StartP1(u64, u64, TokenSlot),
    Done,
}

/// Convenience streaming decoder using the default L2-resident `RewindSize`.
pub fn decode_stream(
    inp: &[u8],
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    sink: impl Write,
) -> Result<StreamStats, Err> {
    decode_stream_with_rewind(inp, threads, chunk_bytes, cap, RewindSize::default(), sink)
}

/// Streaming decoder with explicit L2-resident `RewindSize` (`R160K` or `R192K`).
pub fn decode_stream_with_rewind(
    inp: &[u8],
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    sink: impl Write,
) -> Result<StreamStats, Err> {
    let padded = pad_input(inp);
    decode_stream_padded(&padded, inp.len(), threads, chunk_bytes, cap, rewind, sink)
}

/// Reusable pool for steady-state bounded-memory M3a-lin streaming.
#[derive(Default)]
pub struct M3aStreamScratch {
    free_tok_pool: Vec<TokenSlot>,
    free_out_pool: Vec<Vec<u8>>,
    rewind: Option<RewindSize>,
}

/// Streaming decoder accepting a pre-padded buffer (`padded.len() >= data_len + IN_PAD`).
pub fn decode_stream_padded(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    sink: impl Write,
) -> Result<StreamStats, Err> {
    let mut sc = M3aStreamScratch::default();
    decode_stream_padded_with_scratch(padded, data_len, threads, chunk_bytes, cap, rewind, sink, &mut sc)
}

/// Streaming decoder reusing caller-owned `M3aStreamScratch` across calls (zero steady-state
/// pool allocation/faults).
pub fn decode_stream_padded_with_scratch(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    sink: impl Write,
    scratch: &mut M3aStreamScratch,
) -> Result<StreamStats, Err> {
    decode_stream_padded_flavor_with_scratch::<false>(
        padded, data_len, threads, chunk_bytes, cap, rewind, sink, scratch,
    )
}

pub fn decode_stream_padded_composed_with_scratch(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    sink: impl Write,
    scratch: &mut M3aStreamScratch,
) -> Result<StreamStats, Err> {
    decode_stream_padded_flavor_with_scratch::<true>(
        padded, data_len, threads, chunk_bytes, cap, rewind, sink, scratch,
    )
}

pub fn decode_stream_padded_flavor_with_scratch<const COMPOSED: bool>(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    rewind: RewindSize,
    mut sink: impl Write,
    scratch: &mut M3aStreamScratch,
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
        rewind_bytes: rewind.buf_bytes(),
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

    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let s = if COMPOSED {
            find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads)
        } else {
            find_chunks_parallel(padded, body, body_end, chunk_bytes, threads)
        };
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
            member_crc: crc32fast::Hasher::new(),
            member_out_bytes: 0,
            member_end_bitpos: None,
            member_finished: false,
            fatal: None,
            chunks_kept: 0,
            fp_recoveries: 0,
            tok_bytes: 0,
        });
        let cv = Condvar::new();

        // Helper: drain ready committed chunks from front of commit_queue (serial WindowMap hand-off).
        fn drain_commits(st: &mut StreamState, s: &[u64], n: usize) -> Option<(TokenSlot, u64)> {
            while let Some(front) = st.commit_queue.front() {
                if st.continuing_front {
                    break;
                }
                if front.done.is_none() {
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
                    // Member finished! Cancel every queued chunk after front.
                    let end_bp = slot.tok.end_bitpos;
                    st.member_done_dispatch = true;
                    st.member_end_bitpos = Some(end_bp);
                    while let Some(mut later) = st.commit_queue.pop_front() {
                        if let Some(Ok(sl)) = later.done.take() {
                            st.free_tok_pool.push(sl);
                        }
                    }
                    // Commit front for replay.
                    slot.tok.finalize_cmds();
                    st.tok_bytes += slot.tok.tok_bytes() as u64;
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

                // Not finished: check chaining against next surviving boundary.
                let end_bp = slot.tok.end_bitpos;
                // Cancel any queued entries strictly before end_bp.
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
                    // Exact match! Commit front and advance WindowMap serially.
                    slot.tok.finalize_cmds();
                    st.tok_bytes += slot.tok.tok_bytes() as u64;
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
                    st.replay_queue.push_back(ReplayJob {
                        seq,
                        slot,
                        window: win,
                        hist_len: hist,
                    });
                } else {
                    // Need exact false-positive recovery continuation on `front` up to `next_bp`!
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
                            if let Some((slot, stop_bp)) = drain_commits(&mut st, &s, n) {
                                cv.notify_all();
                                break WorkItem::ContinueFront(slot, stop_bp);
                            }
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break WorkItem::Done;
                            }
                            // Priority 1: replay ready chunk if within bounded window & out buffer available.
                            if let Some(front_r) = st.replay_queue.front() {
                                if front_r.seq < st.next_write_seq + cap as u64 {
                                    if let Some(out_buf) = st.free_out_pool.pop() {
                                        let rjob = st.replay_queue.pop_front().unwrap();
                                        break WorkItem::Replay(rjob, out_buf);
                                    }
                                }
                            }
                            // Priority 2: start next Pass-1 chunk if token slot available.
                            if !st.member_done_dispatch && st.next_p1_idx < n {
                                if let Some(slot) = st.free_tok_pool.pop() {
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
                            // Check complete termination for this member.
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
                            let r = if COMPOSED {
                                slot.dec.run_tokens_fused_lin_continue_bce(
                                    padded,
                                    stop_bp,
                                    &mut slot.tok,
                                    &mut slot.ring,
                                    &mut slot.phi,
                                )
                            } else {
                                slot.dec.run_tokens_fused_lin_continue(
                                    padded,
                                    stop_bp,
                                    &mut slot.tok,
                                    &mut slot.ring,
                                    &mut slot.phi,
                                )
                            };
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
                        WorkItem::Replay(rjob, mut out_buf) => {
                            let len = rjob.slot.tok.out_len;
                            if out_buf.len() < len {
                                out_buf.resize(len, 0);
                            }
                            let r = if COMPOSED {
                                replay_u8_fast_bce_direct_crc_stripe(
                                    &rjob.slot.tok,
                                    &rjob.window,
                                    rjob.hist_len,
                                    &mut out_buf[..len],
                                )
                            } else {
                                replay_u8_fast_direct_crc_stripe(
                                    &rjob.slot.tok,
                                    &rjob.window,
                                    rjob.hist_len,
                                    &mut out_buf[..len],
                                )
                            };
                            let mut st = shared.lock().unwrap();
                            // Recycle TokenSlot IMMEDIATELY after replay (don't wait for sink write!).
                            st.free_tok_pool.push(rjob.slot);
                            match r {
                                Ok(crc) => {
                                    st.write_map.insert(
                                        rjob.seq,
                                        WriteJob { out_buf, len, crc },
                                    );
                                }
                                Err(e) => {
                                    st.fatal = Some(e);
                                    out_buf.clear();
                                    st.free_out_pool.push(out_buf);
                                }
                            }
                            cv.notify_all();
                        }
                        WorkItem::StartP1(start_bp, stop_bp, mut slot) => {
                            let r = if COMPOSED {
                                slot.dec.run_tokens_fused_lin_start_bce(
                                    padded,
                                    start_bp,
                                    stop_bp,
                                    &mut slot.tok,
                                    &mut slot.ring,
                                    &mut slot.phi,
                                )
                            } else {
                                slot.dec.run_tokens_fused_lin_start(
                                    padded,
                                    start_bp,
                                    stop_bp,
                                    &mut slot.tok,
                                    &mut slot.ring,
                                    &mut slot.phi,
                                )
                            };
                            let mut st = shared.lock().unwrap();
                            // Check if this speculative chunk is still tracked in commit_queue.
                            // (If cancelled by an earlier chunk's FP overrun or EOF, recycle slot
                            // and discard any speculative error.)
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

            // Calling thread drives ordered writes to `sink` (no `Send` bound required on `sink`).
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
                let write_res = sink.write_all(&job.out_buf[..job.len]);
                let mut st = shared.lock().unwrap();
                st.writing = false;
                if write_res.is_err() {
                    st.fatal = Some("sink write failed");
                    job.out_buf.clear();
                    st.free_out_pool.push(job.out_buf);
                    cv.notify_all();
                    break;
                }
                let chunk_h = crc32fast::Hasher::new_with_initial_len(job.crc, job.len as u64);
                st.member_crc.combine(&chunk_h);
                st.member_out_bytes += job.len as u64;
                st.next_write_seq += 1;
                job.out_buf.clear();
                st.free_out_pool.push(job.out_buf);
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
        stats.out_bytes += st.member_out_bytes;
        stats.tok_bytes += st.tok_bytes;
        stats.crc32_last = got_crc;

        free_tok_pool = st.free_tok_pool;
        free_out_pool = st.free_out_pool;
    }

    scratch.free_tok_pool = free_tok_pool;
    scratch.free_out_pool = free_out_pool;
    Ok(stats)
}
