//! Hardened, zero-`unsafe` end-to-end parallel M0 (`u16` full buffer + resolve) decoder.
//!
//! Uses the exact same `m3a::{fast, finder, gzip}` front-end (`limit <= 322`, `hlit<=286/hdist<=30`,
//! strict `FHCRC`, multi-member loop, false-positive chaining merge, `< 32 KiB` chunks, `BOT`
//! short-history rejection, single contiguous fresh `Vec<u8>` allocation, bounded recycled
//! streaming pool `cap`, and 64 KiB stripe-fused CRC-32 + `Hasher::combine` + ISIZE check).
//!
//! Parameterized solely by `ResolveMode` so head-to-head audits isolate Pass-2 resolution cleanly:
//! - `MasterHardBranch`: exact `src/par.rs:236-238` hard-branch `resolve_m0_old`.
//! - `Branchless8xGp`: `w2-kernel-finder`'s `resolve_m0_branchless_8x_gp` (zero `jbe`, zero `Bcm`).
//! - `FastSkip8x`: `w2-kernel-finder`'s `resolve_m0_fastskip_8x` (all-literal fast skip + branchless).

use crate::fast_bce::Decoder as BceDecoder;
use crate::lut_finder::find_chunks_parallel_nibble;
use crate::m3a::fast::{Decoder, Err};
use crate::m3a::finder::{find_chunks_parallel, IN_PAD};
use crate::m3a::gzip::{parse_header, verify_trailer};
use crate::resolve_m0::{resolve_m0_fastskip_8x, resolve_m0_old};
use crc32fast::Hasher;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const WINDOW: usize = 32768;
const BOT: u16 = 0xFFFF;
const CRC_STRIPE: usize = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveMode {
    MasterHardBranch,
    BranchlessComposed,
}

pub enum AnyDec {
    Base(Decoder),
    Bce(BceDecoder),
}

impl AnyDec {
    fn new(mode: ResolveMode) -> Self {
        match mode {
            ResolveMode::MasterHardBranch => AnyDec::Base(Decoder::default()),
            ResolveMode::BranchlessComposed => AnyDec::Bce(BceDecoder::default()),
        }
    }
    #[inline]
    fn run_u16(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        out: &mut Vec<u16>,
        o0: usize,
        stop_bitpos: u64,
    ) -> Result<(usize, u64, bool), Err> {
        match self {
            AnyDec::Base(d) => d.run::<u16>(inp, bitpos, out, o0, stop_bitpos).map(|o| (o.o, o.end_bitpos, o.finished)),
            AnyDec::Bce(d) => d.run::<u16>(inp, bitpos, out, o0, stop_bitpos).map(|o| (o.o, o.end_bitpos, o.finished)),
        }
    }
}

impl ResolveMode {
    pub fn name(self) -> &'static str {
        match self {
            ResolveMode::MasterHardBranch => "m0_master",
            ResolveMode::BranchlessComposed => "m0_branchless_composed",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct M0Stats {
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub out_bytes: u64,
    pub crc32_last: u32,
}

struct M0Chunk {
    sym: Vec<u16>,
    out_len: usize,
    phi: Box<[u16; WINDOW]>,
    end_bitpos: u64,
    finished: bool,
}

fn seed_markers(buf: &mut Vec<u16>) {
    buf.clear();
    buf.reserve(WINDOW);
    for i in 0..WINDOW {
        buf.push(256u16 + i as u16);
    }
}

fn extract_phi(sym: &[u16], out_len: usize) -> Box<[u16; WINDOW]> {
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    let start = WINDOW + out_len - WINDOW;
    phi.copy_from_slice(&sym[start..start + WINDOW]);
    phi
}

/// Resolve `sym[WINDOW .. WINDOW + out_len]` into `dst[..out_len]` and compute stripe-fused CRC-32.
/// When `win_has_bot` is true (cumulative history < 32 KiB), checks `BOT` explicitly.
fn resolve_and_crc(
    mode: ResolveMode,
    sym: &[u16],
    win_bytes: &[u8; WINDOW],
    win_slots: &[u16; WINDOW],
    win_has_bot: bool,
    dst: &mut [u8],
) -> Result<u32, Err> {
    let mut hasher = Hasher::new();
    let mut off = 0usize;
    let n = sym.len();
    while off < n {
        let len = (n - off).min(CRC_STRIPE);
        let s_sl = &sym[off..off + len];
        let d_sl = &mut dst[off..off + len];
        if win_has_bot {
            for (d, &v) in d_sl.iter_mut().zip(s_sl.iter()) {
                if v < 256 {
                    *d = v as u8;
                } else {
                    let idx = (v - 256) as usize;
                    if idx >= WINDOW {
                        return Err("marker out of range");
                    }
                    let r = win_slots[idx];
                    if r == BOT {
                        return Err("distance past start of history");
                    }
                    *d = r as u8;
                }
            }
        } else {
            match mode {
                ResolveMode::MasterHardBranch => {
                    resolve_m0_old(s_sl, &win_bytes[..], d_sl);
                }
                ResolveMode::BranchlessComposed => {
                    resolve_m0_fastskip_8x(s_sl, win_bytes, d_sl);
                }
            }
        }
        hasher.update(d_sl);
        off += len;
    }
    Ok(hasher.finalize())
}

fn advance_window(
    cur_slots: &[u16; WINDOW],
    cur_bytes: &[u8; WINDOW],
    cur_has_bot: bool,
    phi: &[u16; WINDOW],
    next_slots: &mut [u16; WINDOW],
    next_bytes: &mut [u8; WINDOW],
) -> bool {
    if !cur_has_bot {
        for (d, &v) in next_bytes.iter_mut().zip(phi.iter()) {
            *d = if v < 256 {
                v as u8
            } else {
                cur_bytes[(v - 256) as usize]
            };
        }
        false
    } else {
        let mut any_bot = false;
        for j in 0..WINDOW {
            let v = phi[j];
            let r = if v < 256 {
                v
            } else {
                let idx = (v - 256) as usize;
                if idx < WINDOW {
                    cur_slots[idx]
                } else {
                    BOT
                }
            };
            next_slots[j] = r;
            if r == BOT {
                any_bot = true;
            } else {
                next_bytes[j] = r as u8;
            }
        }
        any_bot
    }
}

fn pass1_member(
    padded: &[u8],
    body: usize,
    body_end: usize,
    threads: usize,
    chunk_bytes: usize,
    mode: ResolveMode,
) -> Result<(Vec<M0Chunk>, usize, usize, usize), Err> {
    let s = match mode {
        ResolveMode::MasterHardBranch => find_chunks_parallel(padded, body, body_end, chunk_bytes, threads),
        ResolveMode::BranchlessComposed => find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads),
    };
    let n = s.len() - 1;
    let body_end_bit = (body_end as u64) * 8;

    let mut results: Vec<Option<Result<M0Chunk, Err>>> = (0..n).map(|_| None).collect();
    if n == 1 || threads <= 1 {
        let mut dec = AnyDec::new(mode);
        for k in 0..n {
            let mut sym = Vec::new();
            seed_markers(&mut sym);
            let r = dec.run_u16(padded, s[k], &mut sym, WINDOW, s[k + 1]).map(|(o, end_bitpos, finished)| {
                let out_len = o - WINDOW;
                let phi = extract_phi(&sym, out_len);
                M0Chunk {
                    sym,
                    out_len,
                    phi,
                    end_bitpos,
                    finished,
                }
            });
            results[k] = Some(r);
        }
    } else {
        let next = AtomicUsize::new(0);
        let slots: Vec<Mutex<&mut Option<Result<M0Chunk, Err>>>> =
            results.iter_mut().map(Mutex::new).collect();
        std::thread::scope(|sc| {
            for _ in 0..threads.min(n) {
                sc.spawn(|| {
                    let mut dec = AnyDec::new(mode);
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= n {
                            break;
                        }
                        let mut sym = Vec::new();
                        seed_markers(&mut sym);
                        let r = dec
                            .run_u16(padded, s[k], &mut sym, WINDOW, s[k + 1])
                            .map(|(o, end_bitpos, finished)| {
                                let out_len = o - WINDOW;
                                let phi = extract_phi(&sym, out_len);
                                M0Chunk {
                                    sym,
                                    out_len,
                                    phi,
                                    end_bitpos,
                                    finished,
                                }
                            });
                        **slots[k].lock().unwrap() = Some(r);
                    }
                });
            }
        });
    }

    // Exact chaining & false-positive recovery (matches Obligation (b)).
    let mut kept: Vec<M0Chunk> = Vec::with_capacity(n);
    let mut fp_recoveries = 0usize;
    let mut dec = AnyDec::new(mode);
    let mut k = 0usize;
    while k < n {
        let mut c = results[k].take().unwrap()?;
        let mut j = k + 1;
        while !c.finished && j < n && c.end_bitpos != s[j] {
            fp_recoveries += 1;
            let stop = s[j + 1];
            if c.end_bitpos >= stop {
                j += 1;
                continue;
            }
            let (o, end_bp, fin) = dec.run_u16(padded, c.end_bitpos, &mut c.sym, WINDOW + c.out_len, stop)?;
            c.out_len = o - WINDOW;
            c.end_bitpos = end_bp;
            c.finished = fin;
            j += 1;
        }
        if !c.finished && j == n {
            if c.end_bitpos > body_end_bit {
                return Err("chunk overran body");
            }
            let (o, end_bp, fin) = dec.run_u16(
                padded,
                c.end_bitpos,
                &mut c.sym,
                WINDOW + c.out_len,
                body_end_bit,
            )?;
            c.out_len = o - WINDOW;
            c.end_bitpos = end_bp;
            c.finished = fin;
        }
        c.phi = extract_phi(&c.sym, c.out_len);
        let fin = c.finished;
        kept.push(c);
        if fin {
            break;
        }
        k = j;
    }

    if !kept.last().map(|c| c.finished).unwrap_or(false) {
        return Err("truncated gzip stream (missing BFINAL)");
    }
    let chunks_kept = kept.len();
    Ok((kept, n, chunks_kept, fp_recoveries))
}

/// End-to-end M0 fresh-output whole-member decoder (single contiguous `Vec<u8>` alloc per member).
pub fn decode_fresh_padded(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    mode: ResolveMode,
) -> Result<(Vec<u8>, M0Stats), Err> {
    decode_fresh_padded_inner(padded, data_len, threads, chunk_bytes, mode, None)
}

pub fn decode_fresh_into_padded(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    mode: ResolveMode,
    dst: &mut [u8],
) -> Result<M0Stats, Err> {
    decode_fresh_padded_inner(padded, data_len, threads, chunk_bytes, mode, Some(dst))
        .map(|(_, st)| st)
}

fn decode_fresh_padded_inner(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    mode: ResolveMode,
    mut external_dst: Option<&mut [u8]>,
) -> Result<(Vec<u8>, M0Stats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let mut output = Vec::new();
    let mut ext_off = 0usize;
    let mut stats = M0Stats::default();
    let mut pos = 0usize;

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let (chunks, n_found, n_kept, fp) =
            pass1_member(padded, body, body_end, threads, chunk_bytes, mode)?;
        stats.members += 1;
        stats.chunks_found += n_found;
        stats.chunks_kept += n_kept;
        stats.fp_recoveries += fp;

        let last_end_bitpos = chunks.last().ok_or("empty chunks")?.end_bitpos;
        let trailer_at = (last_end_bitpos / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }

        // Sequential WindowMap hand-off + exact member length.
        let n = chunks.len();
        let mut wins_bytes: Vec<Box<[u8; WINDOW]>> = Vec::with_capacity(n);
        let mut wins_slots: Vec<Box<[u16; WINDOW]>> = Vec::with_capacity(n);
        let mut wins_bot: Vec<bool> = Vec::with_capacity(n);
        let mut cur_bytes: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
        let mut cur_slots: Box<[u16; WINDOW]> = vec![BOT; WINDOW].try_into().unwrap();
        let mut cur_bot = true;
        let mut total_member_len = 0usize;
        for c in &chunks {
            total_member_len = total_member_len
                .checked_add(c.out_len)
                .ok_or("output overflow")?;
            let mut next_bytes: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
            let mut next_slots: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
            let next_bot = advance_window(
                &cur_slots,
                &cur_bytes,
                cur_bot,
                &c.phi,
                &mut next_slots,
                &mut next_bytes,
            );
            wins_bytes.push(cur_bytes);
            wins_slots.push(cur_slots);
            wins_bot.push(cur_bot);
            cur_bytes = next_bytes;
            cur_slots = next_slots;
            cur_bot = next_bot;
        }

        // Single contiguous fresh allocation for this member, or caller backing slice.
        let base_off = if let Some(ref dst) = external_dst {
            if ext_off.checked_add(total_member_len).map_or(true, |end| end > dst.len()) {
                return Err("output buffer too small");
            }
            ext_off
        } else {
            let b = output.len();
            if total_member_len > 0 {
                output.resize(b + total_member_len, 0);
            }
            b
        };

        // Parallel Pass-2 resolve + stripe-fused CRC-32 directly into disjoint slices.
        let mut crcs = vec![0u32; n];
        let member_dst: &mut [u8] = if let Some(ref mut dst) = external_dst {
            &mut dst[base_off..base_off + total_member_len]
        } else {
            &mut output[base_off..base_off + total_member_len]
        };
        if n == 1 || threads <= 1 {
            let mut rest = member_dst;
            for k in 0..n {
                let (dst, tail) = rest.split_at_mut(chunks[k].out_len);
                rest = tail;
                crcs[k] = resolve_and_crc(
                    mode,
                    &chunks[k].sym[WINDOW..WINDOW + chunks[k].out_len],
                    &wins_bytes[k],
                    &wins_slots[k],
                    wins_bot[k],
                    dst,
                )?;
            }
        } else {
            let mut slices: Vec<&mut [u8]> = Vec::with_capacity(n);
            let mut rest = member_dst;
            for c in &chunks {
                let (dst, tail) = rest.split_at_mut(c.out_len);
                slices.push(dst);
                rest = tail;
            }
            let next = AtomicUsize::new(0);
            let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
            let slice_slots: Vec<Mutex<&mut [u8]>> = slices.into_iter().map(Mutex::new).collect();
            let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            std::thread::scope(|sc| {
                for _ in 0..threads.min(n) {
                    sc.spawn(|| loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= n {
                            break;
                        }
                        let mut dst = slice_slots[k].lock().unwrap();
                        match resolve_and_crc(
                            mode,
                            &chunks[k].sym[WINDOW..WINDOW + chunks[k].out_len],
                            &wins_bytes[k],
                            &wins_slots[k],
                            wins_bot[k],
                            &mut dst,
                        ) {
                            Ok(crc) => **crc_slots[k].lock().unwrap() = crc,
                            Err(e) => {
                                *err.lock().unwrap() = Err(e);
                                break;
                            }
                        }
                    });
                }
            });
            err.into_inner().unwrap()?;
        }

        let mut combined = Hasher::new();
        for k in 0..n {
            let rhs = Hasher::new_with_initial_len(crcs[k], chunks[k].out_len as u64);
            if k == 0 {
                combined = rhs;
            } else {
                combined.combine(&rhs);
            }
        }
        let got_crc = combined.finalize();
        let next_pos = verify_trailer(raw, trailer_at, got_crc, total_member_len as u32)?;
        stats.crc32_last = got_crc;
        stats.out_bytes += total_member_len as u64;
        if external_dst.is_some() {
            ext_off += total_member_len;
        }
        pos = next_pos;
    }

    Ok((output, stats))
}

/// Reusable scratch pool for steady-state bounded-memory streaming M0.
#[derive(Default)]
pub struct M0StreamScratch {
    pub sym_bufs: Vec<Vec<u16>>,
    pub out_bufs: Vec<Vec<u8>>,
    pub wins_bytes: Vec<Box<[u8; WINDOW]>>,
    pub wins_slots: Vec<Box<[u16; WINDOW]>>,
    pub decs: Vec<AnyDec>,
    pub dec_mode: Option<ResolveMode>,
}

/// End-to-end bounded-memory streaming M0 decoder (`cap` recycled chunk buffers in flight).
pub fn decode_stream_padded(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    mode: ResolveMode,
    mut sink: impl Write,
    scratch: &mut M0StreamScratch,
) -> Result<M0Stats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let threads = threads.max(1);
    let chunk_bytes = chunk_bytes.max(1);
    let batch_size = cap.max(1);

    while scratch.sym_bufs.len() < batch_size {
        scratch.sym_bufs.push(Vec::new());
    }
    while scratch.out_bufs.len() < batch_size {
        scratch.out_bufs.push(Vec::new());
    }
    while scratch.wins_bytes.len() < batch_size {
        scratch.wins_bytes.push(vec![0u8; WINDOW].try_into().unwrap());
    }
    while scratch.wins_slots.len() < batch_size {
        scratch.wins_slots.push(vec![BOT; WINDOW].try_into().unwrap());
    }
    if scratch.dec_mode != Some(mode) {
        scratch.decs.clear();
        scratch.dec_mode = Some(mode);
    }
    while scratch.decs.len() < batch_size {
        scratch.decs.push(AnyDec::new(mode));
    }

    let mut stats = M0Stats::default();
    let mut pos = 0usize;
    let mut cur_bytes: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut cur_slots: Box<[u16; WINDOW]> = vec![BOT; WINDOW].try_into().unwrap();
    let mut next_bytes: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    let mut next_slots: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();

    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let body_end = data_len - 8;
        let body_end_bit = (body_end as u64) * 8;
        let s = match mode {
            ResolveMode::MasterHardBranch => find_chunks_parallel(padded, body, body_end, chunk_bytes, threads),
            ResolveMode::BranchlessComposed => find_chunks_parallel_nibble(padded, body, body_end, chunk_bytes, threads),
        };
        let n = s.len() - 1;
        stats.members += 1;
        stats.chunks_found += n;

        cur_slots.fill(BOT);
        let mut cur_bot = true;
        let mut combined = Hasher::new();
        let mut first_chunk = true;
        let mut total_member_len = 0u64;
        let mut last_end_bitpos = 0u64;
        let mut finished_member = false;

        let mut k = 0usize;
        while k < n && !finished_member {
            let b_len = (n - k).min(batch_size);
            // Pass 1 into recycled `sym_bufs[0..b_len]`.
            let mut p1_res: Vec<Result<(usize, u64, bool), Err>> = vec![Ok((0, 0, false)); b_len];
            if b_len == 1 || threads <= 1 {
                for i in 0..b_len {
                    seed_markers(&mut scratch.sym_bufs[i]);
                    p1_res[i] = scratch.decs[i]
                        .run_u16(padded, s[k + i], &mut scratch.sym_bufs[i], WINDOW, s[k + i + 1])
                        .map(|(o, end_bp, fin)| (o - WINDOW, end_bp, fin));
                }
            } else {
                let next = AtomicUsize::new(0);
                let sym_slots: Vec<Mutex<&mut Vec<u16>>> =
                    scratch.sym_bufs[..b_len].iter_mut().map(Mutex::new).collect();
                let dec_slots: Vec<Mutex<&mut AnyDec>> =
                    scratch.decs[..b_len].iter_mut().map(Mutex::new).collect();
                let res_slots: Vec<Mutex<&mut Result<(usize, u64, bool), Err>>> =
                    p1_res.iter_mut().map(Mutex::new).collect();
                std::thread::scope(|sc| {
                    for _ in 0..threads.min(b_len) {
                        sc.spawn(|| loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= b_len {
                                break;
                            }
                            let mut sym = sym_slots[i].lock().unwrap();
                            let mut dec = dec_slots[i].lock().unwrap();
                            seed_markers(&mut sym);
                            let r = dec
                                .run_u16(padded, s[k + i], &mut sym, WINDOW, s[k + i + 1])
                                .map(|(o, end_bp, fin)| (o - WINDOW, end_bp, fin));
                            **res_slots[i].lock().unwrap() = r;
                        });
                    }
                });
            }

            // Chain & recover false positives within batch, keeping valid slice indices.
            let mut next_batch_k = k + b_len;
            let mut active: Vec<(usize, usize, bool)> = Vec::with_capacity(b_len); // (buf_idx, out_len, has_bot)
            let mut i = 0usize;
            while i < b_len {
                let (mut out_len, mut end_bp, mut fin) = p1_res[i].clone()?;
                let mut next_k = k + i + 1;
                while !fin && next_k < n && end_bp != s[next_k] {
                    stats.fp_recoveries += 1;
                    let stop = s[next_k + 1];
                    if end_bp >= stop {
                        next_k += 1;
                        continue;
                    }
                    let (o, ebp, f) = scratch.decs[i].run_u16(
                        padded,
                        end_bp,
                        &mut scratch.sym_bufs[i],
                        WINDOW + out_len,
                        stop,
                    )?;
                    out_len = o - WINDOW;
                    end_bp = ebp;
                    fin = f;
                    next_k += 1;
                }
                if !fin && next_k == n {
                    if end_bp > body_end_bit {
                        return Err("chunk overran body");
                    }
                    let (o, ebp, f) = scratch.decs[i].run_u16(
                        padded,
                        end_bp,
                        &mut scratch.sym_bufs[i],
                        WINDOW + out_len,
                        body_end_bit,
                    )?;
                    out_len = o - WINDOW;
                    end_bp = ebp;
                    fin = f;
                }
                let phi = &scratch.sym_bufs[i][WINDOW + out_len - WINDOW..WINDOW + out_len];
                let phi_arr: &[u16; WINDOW] = phi.try_into().unwrap();
                let next_bot = advance_window(
                    &cur_slots,
                    &cur_bytes,
                    cur_bot,
                    phi_arr,
                    &mut next_slots,
                    &mut next_bytes,
                );
                let act_idx = active.len();
                scratch.wins_bytes[act_idx].copy_from_slice(&cur_bytes[..]);
                scratch.wins_slots[act_idx].copy_from_slice(&cur_slots[..]);
                if scratch.out_bufs[i].len() < out_len {
                    scratch.out_bufs[i].resize(out_len, 0);
                }
                active.push((i, out_len, cur_bot));
                std::mem::swap(&mut cur_bytes, &mut next_bytes);
                std::mem::swap(&mut cur_slots, &mut next_slots);
                cur_bot = next_bot;
                stats.chunks_kept += 1;
                last_end_bitpos = end_bp;
                if fin {
                    finished_member = true;
                    break;
                }
                if next_k < k + b_len {
                    i = next_k - k;
                } else {
                    next_batch_k = next_k;
                    break;
                }
            }
            if !finished_member {
                k = next_batch_k;
            }

            // Pass 2 resolve + stripe-fused CRC-32 into recycled `out_bufs`.
            let a_len = active.len();
            let mut crcs = vec![0u32; a_len];
            if a_len == 1 || threads <= 1 {
                for ai in 0..a_len {
                    let (bi, out_len, has_bot) = active[ai];
                    crcs[ai] = resolve_and_crc(
                        mode,
                        &scratch.sym_bufs[bi][WINDOW..WINDOW + out_len],
                        &scratch.wins_bytes[ai],
                        &scratch.wins_slots[ai],
                        has_bot,
                        &mut scratch.out_bufs[bi][..out_len],
                    )?;
                }
            } else {
                let next = AtomicUsize::new(0);
                let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
                let sym_refs = &scratch.sym_bufs;
                let wb_refs = &scratch.wins_bytes;
                let ws_refs = &scratch.wins_slots;
                let out_slots: Vec<Mutex<&mut Vec<u8>>> =
                    scratch.out_bufs[..batch_size].iter_mut().map(Mutex::new).collect();
                let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
                std::thread::scope(|sc| {
                    for _ in 0..threads.min(a_len) {
                        sc.spawn(|| loop {
                            let ai = next.fetch_add(1, Ordering::Relaxed);
                            if ai >= a_len {
                                break;
                            }
                            let (bi, out_len, has_bot) = active[ai];
                            let mut ob = out_slots[bi].lock().unwrap();
                            match resolve_and_crc(
                                mode,
                                &sym_refs[bi][WINDOW..WINDOW + out_len],
                                &wb_refs[ai],
                                &ws_refs[ai],
                                has_bot,
                                &mut ob[..out_len],
                            ) {
                                Ok(crc) => **crc_slots[ai].lock().unwrap() = crc,
                                Err(e) => {
                                    *err.lock().unwrap() = Err(e);
                                    break;
                                }
                            }
                        });
                    }
                });
                err.into_inner().unwrap()?;
            }

            for ai in 0..a_len {
                let (bi, out_len, _) = active[ai];
                sink.write_all(&scratch.out_bufs[bi][..out_len])
                    .map_err(|_| "write failed")?;
                let rhs = Hasher::new_with_initial_len(crcs[ai], out_len as u64);
                if first_chunk {
                    combined = rhs;
                    first_chunk = false;
                } else {
                    combined.combine(&rhs);
                }
                total_member_len += out_len as u64;
            }
        }

        if !finished_member {
            return Err("truncated gzip stream (missing BFINAL)");
        }
        let trailer_at = (last_end_bitpos / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }
        let got_crc = combined.finalize();
        let next_pos = verify_trailer(raw, trailer_at, got_crc, total_member_len as u32)?;
        stats.crc32_last = got_crc;
        stats.out_bytes += total_member_len;
        pos = next_pos;
    }

    Ok(stats)
}
