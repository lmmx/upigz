//! Safe-Rust (`#![forbid(unsafe_code)]`) decoupled 2-thread functional pipeline +
//! matched `1T sequential barrier` ablation + `2T CRC-offload` control + `1T direct_u8`.
//!
//! Zero `unsafe`, zero block finder, zero `RingLinear`, zero `u16` markers, zero speculation.

use crate::tokens_only::{
    replay_slab_into_vec, Bits, Err, ReplayWindow, TokenSlab, TokensOnlyParser, DEFAULT_CMDS_CAP,
    DEFAULT_LITS_CAP, LIT_ONLY_TAG, MAX_LIT_ONLY,
};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex};
use upigz_integration_candidate::fast_bce;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub const RING_SLOTS: usize = 4;

/// Reusable scratch allocations for streaming decoupled / barrier decoding (zero alloc per call).
pub struct DecoupledScratch {
    pub parser: TokensOnlyParser,
    pub replay: ReplayWindow,
    pub slab: TokenSlab,
}

impl Default for DecoupledScratch {
    fn default() -> Self {
        Self {
            parser: TokensOnlyParser::default(),
            replay: ReplayWindow::new(65536),
            slab: TokenSlab::new(DEFAULT_LITS_CAP, DEFAULT_CMDS_CAP),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunStats {
    pub members: usize,
    pub slabs: usize,
    pub stored_blocks: usize,
    pub lits_bytes: u64,
    pub cmds_count: u64,
    pub out_bytes: u64,
    pub last_crc: u32,
}

/// Bounded 4-slot SPSC ring with bidirectional error/cancel propagation (100% safe, deadlock-free).
struct RingInner<T> {
    free: VecDeque<T>,
    ready: VecDeque<T>,
    producer_done: bool,
    err: Option<Err>,
    stop: bool,
}

struct SpscRing<T> {
    mu: Mutex<RingInner<T>>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl<T> SpscRing<T> {
    fn new(slots: Vec<T>) -> Self {
        let cap = slots.len();
        let mut free = VecDeque::with_capacity(cap);
        for s in slots {
            free.push_back(s);
        }
        Self {
            mu: Mutex::new(RingInner {
                free,
                ready: VecDeque::with_capacity(cap),
                producer_done: false,
                err: None,
                stop: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        }
    }

    #[inline]
    fn acquire_free(&self) -> Option<T> {
        let mut g = self.mu.lock().unwrap();
        loop {
            if g.stop || g.err.is_some() {
                return None;
            }
            if let Some(s) = g.free.pop_front() {
                return Some(s);
            }
            g = self.not_full.wait(g).unwrap();
        }
    }

    #[inline]
    fn push_ready(&self, s: T) -> bool {
        let mut g = self.mu.lock().unwrap();
        if g.stop || g.err.is_some() {
            return false;
        }
        g.ready.push_back(s);
        self.not_empty.notify_one();
        true
    }

    #[inline]
    fn finish_producer(&self, res: Result<(), Err>) {
        let mut g = self.mu.lock().unwrap();
        if let Err(e) = res {
            if g.err.is_none() {
                g.err = Some(e);
            }
        }
        g.producer_done = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }

    #[inline]
    fn pop_ready(&self) -> Option<T> {
        let mut g = self.mu.lock().unwrap();
        loop {
            if let Some(s) = g.ready.pop_front() {
                return Some(s);
            }
            if g.producer_done || g.err.is_some() || g.stop {
                return None;
            }
            g = self.not_empty.wait(g).unwrap();
        }
    }

    #[inline]
    fn release_free(&self, s: T) {
        let mut g = self.mu.lock().unwrap();
        g.free.push_back(s);
        self.not_full.notify_one();
    }

    #[inline]
    fn fail_consumer(&self, e: Err) {
        let mut g = self.mu.lock().unwrap();
        if g.err.is_none() {
            g.err = Some(e);
        }
        g.stop = true;
        self.not_full.notify_all();
        self.not_empty.notify_all();
    }

    fn take_err(&self) -> Option<Err> {
        self.mu.lock().unwrap().err
    }
}

fn check_padded(padded: &[u8], data_len: usize) -> Result<(), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    Ok(())
}

/// Core 0 producer loop: parses all concatenated RFC 1952 members sequentially into token slabs
/// and invokes `emit(slab) -> Result<slab, Err>` whenever a slab is full, a stored block arrives,
/// or a member ends. Strictly rejects truncation past `data_len - 8` and trailing garbage.
fn produce_all_members<F>(
    parser: &mut TokensOnlyParser,
    padded: &[u8],
    data_len: usize,
    mut cur: TokenSlab,
    mut emit: F,
) -> Result<(TokenSlab, usize, usize), Err>
where
    F: FnMut(TokenSlab) -> Result<TokenSlab, Err>,
{
    let raw = &padded[..data_len];
    let mut pos = 0usize;
    let mut members = 0usize;
    let mut stored_blocks = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        members += 1;
        let mut b = Bits::new(padded, body);
        let mut total_out = 0usize;
        let mut slab_start_out = 0usize;

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                stored_blocks += 1;
                b.align();
                let p = b.byte_pos();
                if p + 4 > data_len {
                    return Err("input overrun");
                }
                let h = padded.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > data_len {
                    return Err("input overrun");
                }
                let src = &padded[p + 4..p + 4 + len];
                if cur.lits_len > 0 || cur.cmds_len > 0 {
                    cur = emit(cur)?;
                    cur.clear();
                }
                if cur.lits.len() < len {
                    cur.lits.resize(len, 0);
                }
                if len > 0 {
                    cur.lits[..len].copy_from_slice(src);
                }
                cur.lits_len = len;
                cur.out_len = len;
                cur.is_stored = true;
                total_out += len;
                slab_start_out = total_out;
                b = Bits::new(padded, p + 4 + len);
                if !last {
                    cur = emit(cur)?;
                    cur.clear();
                }
            } else {
                parser.tables(&mut b, t)?;
                let mut lit_run = 0u32;
                loop {
                    match parser.body_tokens_only_slab(
                        &mut b,
                        &mut cur.lits,
                        &mut cur.cmds,
                        cur.lits_len,
                        cur.cmds_len,
                        lit_run,
                        total_out,
                    )? {
                        crate::tokens_only::BodyStop::End {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            slab_start_out = out_len;
                            break;
                        }
                        crate::tokens_only::BodyStop::SlabFull {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            slab_start_out = out_len;
                            cur = emit(cur)?;
                            cur.clear();
                            lit_run = 0;
                        }
                    }
                }
            }

            if last {
                b.align();
                let end_pos = b.byte_pos();
                if end_pos + 8 > data_len {
                    return Err("truncated gzip trailer");
                }
                let want_crc = u32::from_le_bytes(raw[end_pos..end_pos + 4].try_into().unwrap());
                let want_isize =
                    u32::from_le_bytes(raw[end_pos + 4..end_pos + 8].try_into().unwrap());
                cur.member_end = true;
                cur.expect_crc = want_crc;
                cur.expect_isize = want_isize;
                cur = emit(cur)?;
                cur.clear();
                pos = end_pos + 8;
                break;
            } else if b.byte_pos() > data_len {
                return Err("input overrun");
            }
        }
    }
    Ok((cur, members, stored_blocks))
}

/// 2T Decoupled Functional Pipeline (`stream` mode):
/// Core 0 (`TokensOnlyParser`) -> 4-slot 128 KiB L2-resident SPSC ring -> Core 1 (`ReplayWindow` + CRC-32 + sink).
pub fn decode_decoupled_2t_stream<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    sink: &mut W,
) -> Result<RunStats, Err> {
    decode_decoupled_2t_stream_sized(padded, data_len, DEFAULT_LITS_CAP, DEFAULT_CMDS_CAP, sink)
}

pub fn decode_decoupled_2t_stream_sized<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    lits_cap: usize,
    cmds_cap: usize,
    sink: &mut W,
) -> Result<RunStats, Err> {
    check_padded(padded, data_len)?;
    let slots: Vec<TokenSlab> = (0..RING_SLOTS)
        .map(|_| TokenSlab::new(lits_cap, cmds_cap))
        .collect();
    let ring = Arc::new(SpscRing::new(slots));
    let mut stats = RunStats::default();
    let mut prod_res: Result<(usize, usize), Err> = Ok((0, 0));

    std::thread::scope(|sc| {
        let ring_p = Arc::clone(&ring);
        let p_handle = sc.spawn(move || {
            let mut parser = TokensOnlyParser::default();
            let Some(first) = ring_p.acquire_free() else {
                ring_p.finish_producer(Ok(()));
                return Ok((0, 0));
            };
            let res = produce_all_members(&mut parser, padded, data_len, first, |slab| {
                if !ring_p.push_ready(slab) {
                    return Err("consumer aborted");
                }
                ring_p.acquire_free().ok_or("consumer aborted")
            });
            match res {
                Ok((leftover, members, stored)) => {
                    ring_p.release_free(leftover);
                    ring_p.finish_producer(Ok(()));
                    Ok((members, stored))
                }
                Err(e) => {
                    ring_p.finish_producer(Err(e));
                    Err(e)
                }
            }
        });

        let mut replay = ReplayWindow::new(65536);
        while let Some(slab) = ring.pop_ready() {
            stats.slabs += 1;
            stats.lits_bytes += slab.lits_len as u64;
            stats.cmds_count += slab.cmds_len as u64;
            let member_end = slab.member_end;
            let expect_crc = slab.expect_crc;
            let expect_isize = slab.expect_isize;

            if let Err(e) = replay.replay_slab_bce_crc_sink(&slab, sink) {
                ring.release_free(slab);
                ring.fail_consumer(e);
                break;
            }
            ring.release_free(slab);

            if member_end {
                match replay.finish_member_sink(sink) {
                    Ok((got_crc, got_len)) => {
                        if got_crc != expect_crc {
                            ring.fail_consumer("CRC-32 mismatch");
                            break;
                        }
                        if got_len as u32 != expect_isize {
                            ring.fail_consumer("ISIZE mismatch");
                            break;
                        }
                        stats.out_bytes += got_len as u64;
                        stats.last_crc = got_crc;
                    }
                    Err(e) => {
                        ring.fail_consumer(e);
                        break;
                    }
                }
            }
        }

        prod_res = p_handle.join().unwrap_or(Err("producer thread panicked"));
    });

    if let Some(e) = ring.take_err() {
        return Err(e);
    }
    let (members, stored) = prod_res?;
    stats.members = members;
    stats.stored_blocks = stored;
    Ok(stats)
}

/// 2T Decoupled Functional Pipeline (`fresh` mode):
/// Core 0 (`TokensOnlyParser`) -> 4-slot 128 KiB SPSC ring -> Core 1 (`replay_slab_into_vec` + CRC-32).
pub fn decode_decoupled_2t_fresh(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    decode_decoupled_2t_fresh_sized(padded, data_len, DEFAULT_LITS_CAP, DEFAULT_CMDS_CAP)
}

pub fn decode_decoupled_2t_fresh_sized(
    padded: &[u8],
    data_len: usize,
    lits_cap: usize,
    cmds_cap: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    check_padded(padded, data_len)?;
    let raw_hint = if data_len >= 4 {
        u32::from_le_bytes(padded[data_len - 4..data_len].try_into().unwrap()) as usize
    } else {
        0
    };
    let mut out = Vec::with_capacity(raw_hint.min(512 << 20).saturating_add(512));
    let slots: Vec<TokenSlab> = (0..RING_SLOTS)
        .map(|_| TokenSlab::new(lits_cap, cmds_cap))
        .collect();
    let ring = Arc::new(SpscRing::new(slots));
    let mut stats = RunStats::default();
    let mut prod_res: Result<(usize, usize), Err> = Ok((0, 0));

    std::thread::scope(|sc| {
        let ring_p = Arc::clone(&ring);
        let p_handle = sc.spawn(move || {
            let mut parser = TokensOnlyParser::default();
            let Some(first) = ring_p.acquire_free() else {
                ring_p.finish_producer(Ok(()));
                return Ok((0, 0));
            };
            let res = produce_all_members(&mut parser, padded, data_len, first, |slab| {
                if !ring_p.push_ready(slab) {
                    return Err("consumer aborted");
                }
                ring_p.acquire_free().ok_or("consumer aborted")
            });
            match res {
                Ok((leftover, members, stored)) => {
                    ring_p.release_free(leftover);
                    ring_p.finish_producer(Ok(()));
                    Ok((members, stored))
                }
                Err(e) => {
                    ring_p.finish_producer(Err(e));
                    Err(e)
                }
            }
        });

        let mut member_start = 0usize;
        let mut hashed = 0usize;
        let mut hasher = crc32fast::Hasher::new();

        while let Some(slab) = ring.pop_ready() {
            stats.slabs += 1;
            stats.lits_bytes += slab.lits_len as u64;
            stats.cmds_count += slab.cmds_len as u64;
            let member_end = slab.member_end;
            let expect_crc = slab.expect_crc;
            let expect_isize = slab.expect_isize;

            if let Err(e) =
                replay_slab_into_vec(&slab, &mut out, member_start, &mut hasher, &mut hashed)
            {
                ring.release_free(slab);
                ring.fail_consumer(e);
                break;
            }
            ring.release_free(slab);

            if member_end {
                if hashed < out.len() {
                    hasher.update(&out[hashed..]);
                    hashed = out.len();
                }
                let got_crc = hasher.clone().finalize();
                let got_len = out.len() - member_start;
                if got_crc != expect_crc {
                    ring.fail_consumer("CRC-32 mismatch");
                    break;
                }
                if got_len as u32 != expect_isize {
                    ring.fail_consumer("ISIZE mismatch");
                    break;
                }
                stats.out_bytes += got_len as u64;
                stats.last_crc = got_crc;
                member_start = out.len();
                hasher = crc32fast::Hasher::new();
            }
        }

        prod_res = p_handle.join().unwrap_or(Err("producer thread panicked"));
    });

    if let Some(e) = ring.take_err() {
        return Err(e);
    }
    let (members, stored) = prod_res?;
    stats.members = members;
    stats.stored_blocks = stored;
    Ok((out, stats))
}

/// Matched 1T Sequential Barrier ablation (`parse batch -> replay batch`, reusing ONE 128 KiB slab).
pub fn decode_barrier_1t_stream<W: Write>(
    padded: &[u8],
    data_len: usize,
    sink: &mut W,
    sc: &mut DecoupledScratch,
) -> Result<RunStats, Err> {
    check_padded(padded, data_len)?;
    sc.replay.reset_member();
    sc.slab.clear();
    let slab = std::mem::replace(&mut sc.slab, TokenSlab::new(0, 0));
    let mut stats = RunStats::default();
    let (leftover, members, stored) =
        produce_all_members(&mut sc.parser, padded, data_len, slab, |s| {
            stats.slabs += 1;
            stats.lits_bytes += s.lits_len as u64;
            stats.cmds_count += s.cmds_len as u64;
            let member_end = s.member_end;
            let expect_crc = s.expect_crc;
            let expect_isize = s.expect_isize;
            sc.replay.replay_slab_bce_crc_sink(&s, sink)?;
            if member_end {
                let (got_crc, got_len) = sc.replay.finish_member_sink(sink)?;
                if got_crc != expect_crc {
                    return Err("CRC-32 mismatch");
                }
                if got_len as u32 != expect_isize {
                    return Err("ISIZE mismatch");
                }
                stats.out_bytes += got_len as u64;
                stats.last_crc = got_crc;
            }
            Ok(s)
        })?;
    sc.slab = leftover;
    stats.members = members;
    stats.stored_blocks = stored;
    Ok(stats)
}

/// Matched 1T Sequential Barrier ablation (`fresh` mode).
pub fn decode_barrier_1t_fresh(padded: &[u8], data_len: usize) -> Result<(Vec<u8>, RunStats), Err> {
    check_padded(padded, data_len)?;
    let raw_hint = if data_len >= 4 {
        u32::from_le_bytes(padded[data_len - 4..data_len].try_into().unwrap()) as usize
    } else {
        0
    };
    let mut out = Vec::with_capacity(raw_hint.min(512 << 20).saturating_add(512));
    let mut parser = TokensOnlyParser::default();
    let slab = TokenSlab::new(DEFAULT_LITS_CAP, DEFAULT_CMDS_CAP);
    let mut stats = RunStats::default();
    let mut member_start = 0usize;
    let mut hashed = 0usize;
    let mut hasher = crc32fast::Hasher::new();

    let (_leftover, members, stored) =
        produce_all_members(&mut parser, padded, data_len, slab, |s| {
            stats.slabs += 1;
            stats.lits_bytes += s.lits_len as u64;
            stats.cmds_count += s.cmds_len as u64;
            let member_end = s.member_end;
            let expect_crc = s.expect_crc;
            let expect_isize = s.expect_isize;
            replay_slab_into_vec(&s, &mut out, member_start, &mut hasher, &mut hashed)?;
            if member_end {
                if hashed < out.len() {
                    hasher.update(&out[hashed..]);
                    hashed = out.len();
                }
                let got_crc = hasher.clone().finalize();
                let got_len = out.len() - member_start;
                if got_crc != expect_crc {
                    return Err("CRC-32 mismatch");
                }
                if got_len as u32 != expect_isize {
                    return Err("ISIZE mismatch");
                }
                stats.out_bytes += got_len as u64;
                stats.last_crc = got_crc;
                member_start = out.len();
                hasher = crc32fast::Hasher::new();
            }
            Ok(s)
        })?;
    stats.members = members;
    stats.stored_blocks = stored;
    Ok((out, stats))
}

/// Fast safe `1T direct_u8` (`fast_bce::Decoder` + stripe-fused CRC-32).
pub fn decode_direct_u8_1t_fresh(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, RunStats), Err> {
    check_padded(padded, data_len)?;
    let raw = &padded[..data_len];
    let mut dec = fast_bce::Decoder::default();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut stats = RunStats::default();
    let mut member_buf = Vec::new();

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let r = dec.run::<u8>(padded, (body as u64) * 8, &mut member_buf, 0, u64::MAX)?;
        if !r.finished {
            return Err("truncated deflate stream");
        }
        let end_pos = (r.end_bitpos / 8) as usize;
        let mut h = crc32fast::Hasher::new();
        h.update(&member_buf[..r.o]);
        let crc = h.finalize();
        pos = verify_trailer(raw, end_pos, crc, r.o as u32)?;
        out.extend_from_slice(&member_buf[..r.o]);
        stats.members += 1;
        stats.out_bytes += r.o as u64;
        stats.last_crc = crc;
    }
    Ok((out, stats))
}

/// Fast safe `1T direct_u8` (`stream` mode).
pub fn decode_direct_u8_1t_stream<W: Write>(
    padded: &[u8],
    data_len: usize,
    sink: &mut W,
) -> Result<RunStats, Err> {
    check_padded(padded, data_len)?;
    let raw = &padded[..data_len];
    let mut dec = fast_bce::Decoder::default();
    let mut member_buf = Vec::new();
    let mut pos = 0usize;
    let mut stats = RunStats::default();

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let r = dec.run::<u8>(padded, (body as u64) * 8, &mut member_buf, 0, u64::MAX)?;
        if !r.finished {
            return Err("truncated deflate stream");
        }
        let end_pos = (r.end_bitpos / 8) as usize;
        let mut h = crc32fast::Hasher::new();
        let mut off = 0usize;
        while off < r.o {
            let end = (off + 65536).min(r.o);
            let stripe = &member_buf[off..end];
            h.update(stripe);
            sink.write_all(stripe).map_err(|_| "sink write failed")?;
            off = end;
        }
        let crc = h.finalize();
        pos = verify_trailer(raw, end_pos, crc, r.o as u32)?;
        stats.members += 1;
        stats.out_bytes += r.o as u64;
        stats.last_crc = crc;
    }
    Ok(stats)
}

struct RawChunk {
    buf: Vec<u8>,
    len: usize,
    member_end: bool,
    expect_crc: u32,
    expect_isize: u32,
}

/// `2T CRC-Offload` control (`stream` mode):
/// Core 0: `fast_bce::Decoder::run::<u8>` -> 4-slot 64 KiB raw-byte SPSC ring -> Core 1: CRC-32 + sink.
pub fn decode_crc_offload_2t_stream<W: Write + Send>(
    padded: &[u8],
    data_len: usize,
    sink: &mut W,
) -> Result<RunStats, Err> {
    check_padded(padded, data_len)?;
    let raw = &padded[..data_len];
    let slots: Vec<RawChunk> = (0..RING_SLOTS)
        .map(|_| RawChunk {
            buf: vec![0u8; 65536],
            len: 0,
            member_end: false,
            expect_crc: 0,
            expect_isize: 0,
        })
        .collect();
    let ring = Arc::new(SpscRing::new(slots));
    let mut stats = RunStats::default();
    let mut prod_res: Result<usize, Err> = Ok(0);

    std::thread::scope(|sc| {
        let ring_p = Arc::clone(&ring);
        let p_handle = sc.spawn(move || {
            let mut dec = fast_bce::Decoder::default();
            let mut member_buf = Vec::new();
            let mut pos = 0usize;
            let mut members = 0usize;
            while pos < data_len {
                let body = match parse_header(raw, pos) {
                    Ok(v) => v,
                    Err(e) => {
                        ring_p.finish_producer(Err(e));
                        return Err(e);
                    }
                };
                if body + 8 > data_len {
                    let e = "truncated gzip trailer";
                    ring_p.finish_producer(Err(e));
                    return Err(e);
                }
                let r = match dec.run::<u8>(padded, (body as u64) * 8, &mut member_buf, 0, u64::MAX)
                {
                    Ok(v) => v,
                    Err(e) => {
                        ring_p.finish_producer(Err(e));
                        return Err(e);
                    }
                };
                if !r.finished {
                    let e = "truncated deflate stream";
                    ring_p.finish_producer(Err(e));
                    return Err(e);
                }
                let end_pos = (r.end_bitpos / 8) as usize;
                if end_pos + 8 > data_len {
                    let e = "truncated gzip trailer";
                    ring_p.finish_producer(Err(e));
                    return Err(e);
                }
                let want_crc = u32::from_le_bytes(raw[end_pos..end_pos + 4].try_into().unwrap());
                let want_isize =
                    u32::from_le_bytes(raw[end_pos + 4..end_pos + 8].try_into().unwrap());
                members += 1;
                if r.o == 0 {
                    let Some(mut slot) = ring_p.acquire_free() else {
                        return Err("consumer aborted");
                    };
                    slot.len = 0;
                    slot.member_end = true;
                    slot.expect_crc = want_crc;
                    slot.expect_isize = want_isize;
                    if !ring_p.push_ready(slot) {
                        return Err("consumer aborted");
                    }
                } else {
                    let mut off = 0usize;
                    while off < r.o {
                        let end = (off + 65536).min(r.o);
                        let n = end - off;
                        let Some(mut slot) = ring_p.acquire_free() else {
                            return Err("consumer aborted");
                        };
                        slot.buf[..n].copy_from_slice(&member_buf[off..end]);
                        slot.len = n;
                        slot.member_end = end == r.o;
                        slot.expect_crc = want_crc;
                        slot.expect_isize = want_isize;
                        if !ring_p.push_ready(slot) {
                            return Err("consumer aborted");
                        }
                        off = end;
                    }
                }
                pos = end_pos + 8;
            }
            ring_p.finish_producer(Ok(()));
            Ok(members)
        });

        let mut h = crc32fast::Hasher::new();
        let mut member_len = 0usize;
        while let Some(slot) = ring.pop_ready() {
            stats.slabs += 1;
            let data = &slot.buf[..slot.len];
            if !data.is_empty() {
                h.update(data);
                if let Err(_) = sink.write_all(data) {
                    ring.release_free(slot);
                    ring.fail_consumer("sink write failed");
                    break;
                }
                member_len += data.len();
            }
            let member_end = slot.member_end;
            let expect_crc = slot.expect_crc;
            let expect_isize = slot.expect_isize;
            ring.release_free(slot);
            if member_end {
                let got_crc = h.clone().finalize();
                if got_crc != expect_crc {
                    ring.fail_consumer("CRC-32 mismatch");
                    break;
                }
                if member_len as u32 != expect_isize {
                    ring.fail_consumer("ISIZE mismatch");
                    break;
                }
                stats.out_bytes += member_len as u64;
                stats.last_crc = got_crc;
                member_len = 0;
                h = crc32fast::Hasher::new();
            }
        }
        prod_res = p_handle.join().unwrap_or(Err("producer thread panicked"));
    });

    if let Some(e) = ring.take_err() {
        return Err(e);
    }
    stats.members = prod_res?;
    Ok(stats)
}
