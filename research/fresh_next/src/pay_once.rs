#![forbid(unsafe_code)]
//! Unified opt-in `#![forbid(unsafe_code)]` fresh-output pay-once gzip decoder (`A + C + D`).
//!
//! Composes the three non-overlapping constructor-first winners from `PRICING_AND_SWARM.md`:
//! - **Family D (Front-end & Multi-Member Pay-Once):**
//!   - Pure-stored `BTYPE=0` fast path (`1.51 Ir/B`, single `calloc`, parallel `copy_from_slice` + CRC).
//!   - 2-tier member indexer: BGZF `FEXTRA` `BC` `O(M)` jump walk + 2-stage SWAR `1f 8b 08` Probe A.
//!   - **Shape 1** (leading tiny member(s) + huge member, e.g. `mm-lead2b-wd64`): peels verified tiny
//!     prefix via isolated `DirectSliceDecoder`, then hands `prefix` to the single-member engine for
//!     ONE `calloc` (`prefix + huge`), zero eager `memset(0)`, zero cross-member Pass 1.
//!   - **Shape 2** (`M >= 2` medium/small members, e.g. `mm-10x-wd`, `mm-bgzf-64k`): bomb-safe Rule B1
//!     -> Option (a) ONE `calloc` (`sum(ISIZE)`) + 1-pass parallel member-isolated `DirectSliceDecoder`
//!     into disjoint slices (`o = 0`) + strict `(I1)-(I4)` verification + exact sequential fallback on
//!     any fake header / wrapped `>4 GiB` `ISIZE` / error; Option (b) bounded parallel fallback if Rule B1 trips.
//! - **Family A + C (Unified Single-Scope Single-Member Engine):**
//!   - Strict `t` threads inside ONE `std::thread::scope` (calling thread = Worker 0).
//!   - Adaptive L3-resident chunk sizing (`256 KiB` / `384 KiB` / `512 KiB`) + stall-free Direct-Front
//!     (`f_0(t)` bounded by `cap` so Pass-1 workers never stall waiting for Worker 0!).
//!   - Worker 0 runs 1-pass `Direct-Front` directly into `&mut out[prefix.len()..]` concurrently with
//!     cooperative `repaired_finder` + early Pass 1, then publishes `rem_out` via `split_at_mut` and
//!     joins the worker pool.
//!   - Bounded recycled pre-sized `TokenBuf`s (`<= cap` slots, zero `mremap` doublings), worker-local
//!     true `128 KiB + margin` `CyclicHistory` (K1), K2 4-symbol precode, K3 hoisted `lit` load, K4 clean Pass-2
//!     direct-into-output replay with safe monotonic `split_at_mut` carving + `ReplayDest::Spill`
//!     overflow fallback (trailer CRC/ISIZE verified BEFORE any spill stitch!).

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use upigz_integration_candidate::fast_bce::Decoder as FinderDecoder;
use upigz_w5_candidate::lowthread::direct_1t::bomb_safe_prealloc_cap;
use upigz_w5_candidate::repairs::repaired_finder::{
    find_block_repaired, find_chunks_repaired_after, global_lut16_nib, ChunkPlan, FinderConfig,
};
use upigz_w5_candidate::repairs::repaired_gzip::{
    parse_header_bounded, probe_header_bounded, verify_deflate_end_bounded, verify_trailer_bounded,
};

use crate::pay_once_kernels::{
    replay_tokens_k4, resolve_phi_valid, valid_dynamic_header_any_bfinal, DirectSliceDecoder, Err,
    ExactSliceOutcome, Pass1Worker, TargetAction, TokenBuf, OUT_MARGIN, TARGET_NONE, WINDOW,
};

/// Minimum required trailing padding past `data_len` (matches `upigz_w5_candidate::pad_input`).
pub const MIN_IN_PAD: usize = 16;

/// Bomb-safe cap on total speculative `sum(ISIZE)` allocation for multi-member Shape 2 Option (a).
const RULE_B1_MAX_TOTAL: usize = 512 * 1024 * 1024;
/// Shape 1 leading tiny-member peel limits (targets tiny wrappers like `[\n` without serially
/// peeling 64 KiB blocked streams such as BGZF).
const SHAPE1_MAX_MEMBER_GZ: usize = 16 * 1024;
const SHAPE1_MAX_PREFIX_OUT: usize = 16 * 1024;
const SHAPE1_MAX_MEMBERS: usize = 2;
/// Probe A initial SWAR scan distance (2 MiB covers tiny leading members and medium multi-members
/// while costing <= 0.06 ms on single-member files).
const PROBE_A_SPAN: usize = 2 * 1024 * 1024;

#[derive(Default, Clone, Debug)]
pub struct PayOnceStats {
    pub path: &'static str,
    pub members: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub spills: usize,
    pub eff_cb: usize,
    pub cap: usize,
    pub front_direct_bytes: usize,
    pub out_bytes: u64,
    pub crc32_last: u32,
    pub slots: usize,
    pub token_reserved: usize,
    pub token_payload: usize,
    pub largest: usize,
}

#[derive(Clone, Copy, Debug)]
struct MemberSpan {
    hdr_off: usize,
    body_off: usize,
    gz_end: usize,
    isize_hint: usize,
}

#[inline]
fn finder_cfg() -> FinderConfig {
    FinderConfig {
        dyn_budget_bytes: 16 * 1024,
        stored_probe_bytes: 65_544,
        member_aware: true,
    }
}

#[inline]
fn check_input(padded: &[u8], data_len: usize) -> Result<usize, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(MIN_IN_PAD) {
        return Err("input missing padding");
    }
    parse_header_bounded(&padded[..data_len], 0, data_len)
}

#[inline]
fn combine_crcs_ordered(parts: &[(u32, usize)]) -> (u32, u64) {
    let mut acc = crc32fast::Hasher::new();
    let mut total = 0u64;
    for &(crc, len) in parts {
        if len > 0 {
            let rhs = crc32fast::Hasher::new_with_initial_len(crc, len as u64);
            acc.combine(&rhs);
            total += len as u64;
        }
    }
    (acc.finalize(), total)
}

// ============================================================================
// 1. Pure-Stored Fast Path (Family D: BTYPE=0 chain -> 1 calloc + parallel copy + CRC)
// ============================================================================

fn try_decode_pure_stored(
    raw: &[u8],
    body0: usize,
    threads: usize,
) -> Option<Result<(Vec<u8>, PayOnceStats), Err>> {
    let data_len = raw.len();
    if body0 + 8 > data_len {
        return None;
    }
    let body_end = data_len - 8;
    if body0 >= body_end {
        return None;
    }
    // Quick 3-instruction check: Member 0 starts with BTYPE == 0 (bits 1..=2 == 0).
    if (raw[body0] & 0x06) != 0 {
        return None;
    }

    let mut blocks: Vec<(usize, usize)> = Vec::new();
    let mut p = body0;
    let mut total_out = 0usize;
    loop {
        if p + 5 > body_end {
            return None;
        }
        let b = raw[p];
        if (b & 0x06) != 0 {
            return None;
        }
        let bfinal = (b & 1) != 0;
        let len = u16::from_le_bytes([raw[p + 1], raw[p + 2]]);
        let nlen = u16::from_le_bytes([raw[p + 3], raw[p + 4]]);
        if (len ^ nlen) != 0xffff {
            return None;
        }
        let start = p + 5;
        let end = start.checked_add(len as usize)?;
        if end > body_end {
            return None;
        }
        blocks.push((start, len as usize));
        total_out = total_out.checked_add(len as usize)?;
        p = end;
        if bfinal {
            break;
        }
    }
    // Only take the fast path when this pure-stored member spans the entire input cleanly.
    if p != body_end {
        return None;
    }

    let mut out = vec![0u8; total_out];
    let t = threads.max(1).min(blocks.len().max(1));
    let crc = if t == 1 || total_out < 128 * 1024 {
        let mut o = 0usize;
        let mut h = crc32fast::Hasher::new();
        for &(src_off, len) in &blocks {
            let src = &raw[src_off..src_off + len];
            out[o..o + len].copy_from_slice(src);
            h.update(src);
            o += len;
        }
        h.finalize()
    } else {
        // Partition `blocks` evenly by output bytes across `t` disjoint mutable slices.
        let target_per = (total_out + t - 1) / t;
        let mut ranges: Vec<(usize, usize, usize)> = Vec::with_capacity(t); // (blk_lo, blk_hi, bytes)
        let mut blk_lo = 0usize;
        while blk_lo < blocks.len() {
            let mut blk_hi = blk_lo;
            let mut acc = 0usize;
            while blk_hi < blocks.len() && (acc < target_per || ranges.len() + 1 == t) {
                acc += blocks[blk_hi].1;
                blk_hi += 1;
                if ranges.len() + 1 < t && acc >= target_per {
                    break;
                }
            }
            ranges.push((blk_lo, blk_hi, acc));
            blk_lo = blk_hi;
        }
        let mut slices: Vec<&mut [u8]> = Vec::with_capacity(ranges.len());
        let mut rem = out.as_mut_slice();
        for &(_, _, bytes) in &ranges {
            let (head, tail) = rem.split_at_mut(bytes);
            slices.push(head);
            rem = tail;
        }
        let mut part_crcs: Vec<(u32, usize)> = vec![(0, 0); ranges.len()];
        let blocks_ref = &blocks;
        std::thread::scope(|sc| {
            let mut handles = Vec::with_capacity(ranges.len().saturating_sub(1));
            let mut slice_iter = slices.into_iter().zip(ranges.iter().copied());
            let first = slice_iter.next();
            for (dst, (lo, hi, bytes)) in slice_iter {
                handles.push(sc.spawn(move || {
                    let mut o = 0usize;
                    let mut h = crc32fast::Hasher::new();
                    for &(src_off, len) in &blocks_ref[lo..hi] {
                        let src = &raw[src_off..src_off + len];
                        dst[o..o + len].copy_from_slice(src);
                        h.update(src);
                        o += len;
                    }
                    (h.finalize(), bytes)
                }));
            }
            if let Some((dst, (lo, hi, bytes))) = first {
                let mut o = 0usize;
                let mut h = crc32fast::Hasher::new();
                for &(src_off, len) in &blocks_ref[lo..hi] {
                    let src = &raw[src_off..src_off + len];
                    dst[o..o + len].copy_from_slice(src);
                    h.update(src);
                    o += len;
                }
                part_crcs[0] = (h.finalize(), bytes);
            }
            for (idx, h) in handles.into_iter().enumerate() {
                part_crcs[idx + 1] = h.join().unwrap();
            }
        });
        combine_crcs_ordered(&part_crcs).0
    };

    if let Err(e) = verify_trailer_bounded(raw, p, data_len, crc, total_out as u32) {
        return Some(Err(e));
    }

    let stats = PayOnceStats {
        path: "pure_stored",
        members: 1,
        chunks_found: 1,
        chunks_kept: 1,
        out_bytes: total_out as u64,
        crc32_last: crc,
        front_direct_bytes: total_out,
        ..PayOnceStats::default()
    };
    Some(Ok((out, stats)))
}

// ============================================================================
// 2. 2-Tier Multi-Member Indexer (BGZF BC O(M) walk + 2-Stage SWAR Probe A)
// ============================================================================

/// Try BGZF (`FEXTRA` subfield `BC`, `SLEN == 2`, `BSIZE`) `O(M)` jump walk starting at `start_off`.
fn try_bgzf_walk(raw: &[u8], start_off: usize) -> Option<Vec<MemberSpan>> {
    let data_len = raw.len();
    let mut pos = start_off;
    let mut spans = Vec::new();
    while pos < data_len {
        if data_len.saturating_sub(pos) < 18 {
            return None;
        }
        if raw[pos] != 0x1f || raw[pos + 1] != 0x8b || raw[pos + 2] != 8 {
            return None;
        }
        let flg = raw[pos + 3];
        if (flg & 4) == 0 || (flg & 0xe0) != 0 {
            return None;
        }
        let body = parse_header_bounded(raw, pos, data_len).ok()?;
        let xlen = u16::from_le_bytes([raw[pos + 10], raw[pos + 11]]) as usize;
        let xend = pos.checked_add(12)?.checked_add(xlen)?;
        if xend > body {
            return None;
        }
        let mut p = pos + 12;
        let mut bsize_opt: Option<usize> = None;
        while p + 4 <= xend {
            let si1 = raw[p];
            let si2 = raw[p + 1];
            let slen = u16::from_le_bytes([raw[p + 2], raw[p + 3]]) as usize;
            let next_p = p.checked_add(4)?.checked_add(slen)?;
            if next_p > xend {
                return None;
            }
            if si1 == b'B' && si2 == b'C' && slen == 2 {
                let bsize = u16::from_le_bytes([raw[p + 4], raw[p + 5]]) as usize;
                bsize_opt = Some(bsize);
                break;
            }
            p = next_p;
        }
        let member_len = bsize_opt?.checked_add(1)?;
        if member_len < 18 {
            return None;
        }
        let gz_end = pos.checked_add(member_len)?;
        if gz_end > data_len || body + 8 > gz_end {
            return None;
        }
        let isize_hint = u32::from_le_bytes(raw[gz_end - 4..gz_end].try_into().unwrap()) as usize;
        spans.push(MemberSpan {
            hdr_off: pos,
            body_off: body,
            gz_end,
            isize_hint,
        });
        pos = gz_end;
    }
    if spans.len() >= 2 {
        Some(spans)
    } else {
        None
    }
}

#[inline(always)]
fn valid_member_body_any_bfinal(padded: &[u8], body: usize, data_len: usize) -> bool {
    let body_end = data_len.saturating_sub(8);
    if body >= body_end || body >= padded.len() {
        return false;
    }
    let btype = (padded[body] >> 1) & 3;
    match btype {
        0 => {
            if body + 5 > body_end {
                return false;
            }
            let len = u16::from_le_bytes([padded[body + 1], padded[body + 2]]);
            let nlen = u16::from_le_bytes([padded[body + 3], padded[body + 4]]);
            (len ^ nlen) == 0xffff
        }
        1 => true,
        2 => valid_dynamic_header_any_bfinal(padded, body, body_end),
        _ => false,
    }
}

/// Safe 32-byte SWAR scan for `0x1f 0x8b 0x08` gzip member candidate headers strictly within
/// `padded[start..end]` accepting BOTH `BFINAL=0` and single-block `BFINAL=1` members.
fn scan_next_member_header_any_bfinal(
    padded: &[u8],
    data_len: usize,
    start: usize,
    end: usize,
) -> Option<usize> {
    if data_len > padded.len() {
        return None;
    }
    let raw = &padded[..data_len];
    let hi = end.min(data_len.saturating_sub(18));
    if start >= hi {
        return None;
    }
    const MAGIC_LO: u64 = 0x1f1f_1f1f_1f1f_1f1f;
    const LO_BITS: u64 = 0x0101_0101_0101_0101;
    const HI_BITS: u64 = 0x8080_8080_8080_8080;

    let mut i = start;
    while i + 32 <= hi {
        let w0 = u64::from_le_bytes(raw[i..i + 8].try_into().unwrap());
        let w1 = u64::from_le_bytes(raw[i + 8..i + 16].try_into().unwrap());
        let w2 = u64::from_le_bytes(raw[i + 16..i + 24].try_into().unwrap());
        let w3 = u64::from_le_bytes(raw[i + 24..i + 32].try_into().unwrap());
        let x0 = w0 ^ MAGIC_LO;
        let x1 = w1 ^ MAGIC_LO;
        let x2 = w2 ^ MAGIC_LO;
        let x3 = w3 ^ MAGIC_LO;
        let h0 = x0.wrapping_sub(LO_BITS) & !x0 & HI_BITS;
        let h1 = x1.wrapping_sub(LO_BITS) & !x1 & HI_BITS;
        let h2 = x2.wrapping_sub(LO_BITS) & !x2 & HI_BITS;
        let h3 = x3.wrapping_sub(LO_BITS) & !x3 & HI_BITS;
        if (h0 | h1 | h2 | h3) != 0 {
            for (lane, mut hit) in [(0usize, h0), (8, h1), (16, h2), (24, h3)] {
                while hit != 0 {
                    let off = (hit.trailing_zeros() / 8) as usize;
                    let cand = i + lane + off;
                    if cand < hi
                        && raw[cand] == 0x1f
                        && raw[cand + 1] == 0x8b
                        && raw[cand + 2] == 0x08
                    {
                        if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                            if valid_member_body_any_bfinal(padded, next_body, data_len) {
                                return Some(cand);
                            }
                        }
                    }
                    hit &= hit - 1;
                }
            }
        }
        i += 32;
    }
    while i + 8 <= hi {
        let w = u64::from_le_bytes(raw[i..i + 8].try_into().unwrap());
        let x = w ^ MAGIC_LO;
        let mut hit = x.wrapping_sub(LO_BITS) & !x & HI_BITS;
        while hit != 0 {
            let off = (hit.trailing_zeros() / 8) as usize;
            let cand = i + off;
            if cand < hi && raw[cand] == 0x1f && raw[cand + 1] == 0x8b && raw[cand + 2] == 0x08 {
                if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                    if valid_member_body_any_bfinal(padded, next_body, data_len) {
                        return Some(cand);
                    }
                }
            }
            hit &= hit - 1;
        }
        i += 8;
    }
    while i < hi {
        if raw[i] == 0x1f && raw[i + 1] == 0x8b && raw[i + 2] == 0x08 {
            if let Some(next_body) = probe_header_bounded(raw, i, data_len) {
                if valid_member_body_any_bfinal(padded, next_body, data_len) {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Collect speculative member spans from `start_off..data_len` using BFINAL-agnostic SWAR scanner.
fn scan_member_spans_swar(
    padded: &[u8],
    data_len: usize,
    start_off: usize,
    first_cand: usize,
) -> Option<Vec<MemberSpan>> {
    let raw = &padded[..data_len];
    let body0 = parse_header_bounded(raw, start_off, data_len).ok()?;
    let mut offsets: Vec<(usize, usize)> = vec![(start_off, body0)];
    let mut cand = first_cand;
    loop {
        if let Some(body) = probe_header_bounded(raw, cand, data_len) {
            offsets.push((cand, body));
            let next_from = body.saturating_add(8);
            if next_from >= data_len {
                break;
            }
            match scan_next_member_header_any_bfinal(padded, data_len, next_from, data_len) {
                Some(nc) => cand = nc,
                None => break,
            }
        } else {
            break;
        }
    }
    if offsets.len() < 2 {
        return None;
    }
    let mut spans = Vec::with_capacity(offsets.len());
    for i in 0..offsets.len() {
        let (hdr_off, body_off) = offsets[i];
        let gz_end = if i + 1 < offsets.len() {
            offsets[i + 1].0
        } else {
            data_len
        };
        if body_off + 8 > gz_end {
            return None;
        }
        let isize_hint = u32::from_le_bytes(raw[gz_end - 4..gz_end].try_into().unwrap()) as usize;
        spans.push(MemberSpan {
            hdr_off,
            body_off,
            gz_end,
            isize_hint,
        });
    }
    Some(spans)
}

/// Bomb-safe Rule B1 check for speculative multi-member single-`calloc` allocation.
fn check_rule_b1(spans: &[MemberSpan], rem_gz: usize) -> Option<usize> {
    let mut sum = 0usize;
    let total_cap = rem_gz
        .saturating_mul(64)
        .max(1024 * 1024)
        .min(RULE_B1_MAX_TOTAL);
    for s in spans {
        let gz_i = s.gz_end.saturating_sub(s.hdr_off);
        if gz_i < 18 {
            return None;
        }
        if gz_i > 64 && s.isize_hint == 0 {
            return None;
        }
        let max_i = gz_i.saturating_mul(64).max(256 * 1024);
        if s.isize_hint > max_i {
            return None;
        }
        sum = sum.checked_add(s.isize_hint)?;
        if sum > total_cap {
            return None;
        }
    }
    Some(sum)
}

/// Shape 2 Option (a): single `vec![0u8; prefix + sum_isize]` (`calloc`) + 1-pass parallel
/// member-isolated `DirectSliceDecoder` + strict `(I1)-(I4)` verification + exact sequential
/// fallback from any `i_fail` preserving the verified prefix.
fn decode_shape2_option_a(
    padded: &[u8],
    data_len: usize,
    prefix: &[u8],
    prefix_members: usize,
    spans: &[MemberSpan],
    sum_isize: usize,
    threads: usize,
    caller_cb: usize,
) -> Result<(Vec<u8>, PayOnceStats), Err> {
    let raw = &padded[..data_len];
    let m = spans.len();
    let mut out = vec![0u8; prefix.len().saturating_add(sum_isize)];
    if !prefix.is_empty() {
        out[..prefix.len()].copy_from_slice(prefix);
    }

    enum ParOutcome {
        Ok {
            out_len: usize,
            end_byte: usize,
            crc: u32,
        },
        NeedsFallback,
    }

    let mut outcomes: Vec<ParOutcome> = (0..m).map(|_| ParOutcome::NeedsFallback).collect();

    {
        let (_, body_out) = out.split_at_mut(prefix.len());
        let mut slots: Vec<Mutex<(Option<&mut [u8]>, &mut ParOutcome)>> = Vec::with_capacity(m);
        let mut rem = body_out;
        let mut out_iter = outcomes.iter_mut();
        for s in spans {
            let (sl, rest) = rem.split_at_mut(s.isize_hint);
            rem = rest;
            slots.push(Mutex::new((Some(sl), out_iter.next().unwrap())));
        }
        let next_idx = AtomicUsize::new(0);
        let t = threads.max(1).min(m);
        std::thread::scope(|sc| {
            let worker = || {
                let mut dec = DirectSliceDecoder::new();
                loop {
                    let i = next_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= m {
                        break;
                    }
                    let sp = spans[i];
                    let mut guard = slots[i].lock().unwrap();
                    let sl = guard.0.take().unwrap();
                    let res = dec.decode_member_exact_slice(
                        padded,
                        sp.body_off,
                        sp.gz_end.saturating_sub(8),
                        sl,
                    );
                    *guard.1 = match res {
                        Ok(ExactSliceOutcome::Done {
                            out_len,
                            end_byte,
                            crc32,
                        }) => ParOutcome::Ok {
                            out_len,
                            end_byte,
                            crc: crc32,
                        },
                        Ok(ExactSliceOutcome::Overflow) | Err(_) => ParOutcome::NeedsFallback,
                    };
                }
            };
            for _ in 0..t.saturating_sub(1) {
                sc.spawn(worker);
            }
            worker();
        });
    }

    // Strict (I1)-(I4) serial verification in exact member order.
    let mut verified_bytes = 0usize;
    let mut verified_members = prefix_members;
    let mut last_crc = 0u32;
    let mut fail_idx: Option<usize> = None;
    for i in 0..m {
        let sp = spans[i];
        match outcomes[i] {
            ParOutcome::Ok {
                out_len,
                end_byte,
                crc,
            } => {
                let ok_end =
                    verify_deflate_end_bounded((end_byte as u64) * 8, sp.body_off, sp.gz_end)
                        .map(|eb| eb + 8 == sp.gz_end)
                        .unwrap_or(false);
                let ok_tr = ok_end
                    && verify_trailer_bounded(raw, end_byte, sp.gz_end, crc, out_len as u32)
                        .is_ok();
                if ok_tr && out_len == sp.isize_hint {
                    verified_bytes += out_len;
                    verified_members += 1;
                    last_crc = crc;
                } else {
                    fail_idx = Some(i);
                    break;
                }
            }
            ParOutcome::NeedsFallback => {
                fail_idx = Some(i);
                break;
            }
        }
    }

    if let Some(i_fail) = fail_idx {
        // Keep verified prefix and resume exact sequential member decoding from `spans[i_fail].hdr_off`.
        out.truncate(prefix.len() + verified_bytes);
        let (extra_members, crc_tail, extra_chunks) = decode_remaining_sequential(
            padded,
            data_len,
            spans[i_fail].hdr_off,
            &mut out,
            threads,
            caller_cb,
        )?;
        let n = out.len() as u64;
        return Ok((
            out,
            PayOnceStats {
                path: "shape2_a_recovered",
                members: verified_members + extra_members,
                chunks_kept: verified_members + extra_chunks,
                out_bytes: n,
                crc32_last: crc_tail,
                ..PayOnceStats::default()
            },
        ));
    }

    let n = out.len() as u64;
    Ok((
        out,
        PayOnceStats {
            path: "shape2_parallel_calloc",
            members: verified_members,
            chunks_found: m,
            chunks_kept: m,
            out_bytes: n,
            crc32_last: last_crc,
            front_direct_bytes: sum_isize,
            ..PayOnceStats::default()
        },
    ))
}

/// Shape 2 Option (b) fallback (when Rule B1 trips): decode each candidate member into its own
/// bounded `Vec<u8>` under BOTH per-member and global bomb-safe byte caps, strictly verify
/// `(I1)-(I3)`, then assemble into ONE `calloc` output buffer (dropping each temp buffer as it
/// copies) and fall back sequentially from any `i_fail` or budget trip.
fn decode_shape2_option_b(
    padded: &[u8],
    data_len: usize,
    prefix: &[u8],
    prefix_members: usize,
    spans: &[MemberSpan],
    threads: usize,
    caller_cb: usize,
) -> Result<(Vec<u8>, PayOnceStats), Err> {
    let raw = &padded[..data_len];
    let m = spans.len();
    let rem_gz = data_len.saturating_sub(spans[0].hdr_off);
    let global_cap = rem_gz
        .saturating_mul(64)
        .max(4 * 1024 * 1024)
        .min(RULE_B1_MAX_TOTAL);
    let global_used = AtomicUsize::new(0);
    let budget_exceeded = AtomicBool::new(false);

    let mut results: Vec<Option<(Vec<u8>, usize, u32)>> = (0..m).map(|_| None).collect();
    let slots: Vec<Mutex<&mut Option<(Vec<u8>, usize, u32)>>> =
        results.iter_mut().map(Mutex::new).collect();
    let next_idx = AtomicUsize::new(0);
    let t = threads.max(1).min(m);

    std::thread::scope(|sc| {
        let worker = || {
            let mut dec = DirectSliceDecoder::new();
            loop {
                if budget_exceeded.load(Ordering::Acquire) {
                    break;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= m {
                    break;
                }
                let used_now = global_used.load(Ordering::Acquire);
                if used_now >= global_cap {
                    budget_exceeded.store(true, Ordering::Release);
                    break;
                }
                let rem_budget = (global_cap - used_now).min(64 * 1024 * 1024);
                let sp = spans[i];
                let mut buf = Vec::new();
                let res = dec.decode_member_grow(
                    padded,
                    sp.body_off,
                    sp.gz_end.saturating_sub(8),
                    &mut buf,
                    Some(rem_budget),
                );
                if let Ok((end_byte, out_len, crc)) = res {
                    let prev = global_used.fetch_add(out_len, Ordering::AcqRel);
                    if prev.saturating_add(out_len) > global_cap {
                        budget_exceeded.store(true, Ordering::Release);
                        drop(buf);
                        break;
                    }
                    buf.truncate(out_len);
                    buf.shrink_to_fit();
                    **slots[i].lock().unwrap() = Some((buf, end_byte, crc));
                }
            }
        };
        for _ in 0..t.saturating_sub(1) {
            sc.spawn(worker);
        }
        worker();
    });
    drop(slots);

    let mut verified: Vec<Vec<u8>> = Vec::with_capacity(m);
    let mut total_bytes = prefix.len();
    let mut verified_members = prefix_members;
    let mut last_crc = 0u32;
    let mut fail_idx: Option<usize> = None;

    for (i, item) in results.into_iter().enumerate() {
        let sp = spans[i];
        match item {
            Some((buf, end_byte, crc)) => {
                let ok_end =
                    verify_deflate_end_bounded((end_byte as u64) * 8, sp.body_off, sp.gz_end)
                        .map(|eb| eb + 8 == sp.gz_end)
                        .unwrap_or(false);
                let ok_tr = ok_end
                    && verify_trailer_bounded(raw, end_byte, sp.gz_end, crc, buf.len() as u32)
                        .is_ok();
                if ok_tr {
                    total_bytes += buf.len();
                    verified_members += 1;
                    last_crc = crc;
                    verified.push(buf);
                } else {
                    fail_idx = Some(i);
                    break;
                }
            }
            None => {
                fail_idx = Some(i);
                break;
            }
        }
    }

    let mut out = vec![0u8; total_bytes];
    if !prefix.is_empty() {
        out[..prefix.len()].copy_from_slice(prefix);
    }
    let mut off = prefix.len();
    for buf in verified {
        out[off..off + buf.len()].copy_from_slice(&buf);
        off += buf.len();
        drop(buf);
    }

    if let Some(i_fail) = fail_idx {
        let (extra_members, crc_tail, extra_chunks) = decode_remaining_sequential(
            padded,
            data_len,
            spans[i_fail].hdr_off,
            &mut out,
            threads,
            caller_cb,
        )?;
        let n = out.len() as u64;
        return Ok((
            out,
            PayOnceStats {
                path: "shape2_b_recovered",
                members: verified_members + extra_members,
                chunks_kept: verified_members + extra_chunks,
                out_bytes: n,
                crc32_last: crc_tail,
                ..PayOnceStats::default()
            },
        ));
    }

    let n = out.len() as u64;
    Ok((
        out,
        PayOnceStats {
            path: "shape2_option_b",
            members: verified_members,
            chunks_found: m,
            chunks_kept: m,
            out_bytes: n,
            crc32_last: last_crc,
            ..PayOnceStats::default()
        },
    ))
}

/// Exact member-by-member decoder appending into `out` from byte offset `start_pos` to `data_len`.
/// Uses isolated per-member buffers (`o = 0`, zero cross-member distance leak) and delegates any
/// large individual member to the parallel single-member engine.
fn decode_remaining_sequential(
    padded: &[u8],
    data_len: usize,
    start_pos: usize,
    out: &mut Vec<u8>,
    threads: usize,
    caller_cb: usize,
) -> Result<(usize, u32, usize), Err> {
    let raw = &padded[..data_len];
    let mut pos = start_pos;
    let mut members = 0usize;
    let mut chunks_kept = 0usize;
    let mut last_crc = 0u32;
    let mut dec = DirectSliceDecoder::new();

    while pos < data_len {
        let body = parse_header_bounded(raw, pos, data_len)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let rem_gz = data_len - body;
        // If a large member remains and we have >= 2 threads, use the parallel single-member engine.
        if threads >= 2 && rem_gz >= 2 * 256 * 1024 {
            let (mbuf, next_pos, crc, mst) =
                decode_one_member_pay_once(padded, data_len, body, &[], threads, caller_cb, None)?;
            if out.is_empty() {
                *out = mbuf;
            } else {
                out.extend_from_slice(&mbuf);
            }
            pos = next_pos;
            members += 1;
            chunks_kept += mst.chunks_kept;
            last_crc = crc;
            continue;
        }
        let mut mbuf = Vec::new();
        let (end_byte, mlen, crc) =
            dec.decode_member_grow(padded, body, data_len.saturating_sub(8), &mut mbuf, None)?;
        let _ = verify_deflate_end_bounded((end_byte as u64) * 8, body, data_len)?;
        pos = verify_trailer_bounded(raw, end_byte, data_len, crc, mlen as u32)?;
        out.extend_from_slice(&mbuf[..mlen]);
        members += 1;
        chunks_kept += 1;
        last_crc = crc;
    }
    Ok((members, last_crc, chunks_kept))
}

// ============================================================================
// 3. Unified Single-Scope Single-Member Engine (Family A + Family C)
// ============================================================================

/// Pure structural geometry selector (zero corpus sniffing).
/// Returns `(eff_cb, cap, front_target_bytes)` guaranteeing stall-free Direct-Front overlap
/// with the `cap` bounded `TokenBuf` slots.
#[inline]
fn choose_geometry(threads: usize, gz_span: usize, caller_cb: usize) -> (usize, usize, usize) {
    let t = threads.max(1);
    if t == 1 {
        return (caller_cb.max(16 * 1024), 1, gz_span);
    }
    let min_cb = caller_cb.clamp(16 * 1024, 64 * 1024);
    if t == 2 {
        // Asymmetric Split-Direct 2T: Worker 0 decodes 54% in 1 pass; Worker 1 splits the
        // 46% suffix into 4 equal chunks with cap = 6 so Worker 1 NEVER stalls even if an extra
        // tail window appears, and BOTH cores share Pass 2 50/50.
        let ideal_front = ((gz_span as f64) * 0.54) as usize;
        let suffix = gz_span.saturating_sub(ideal_front);
        let eff_cb = ((suffix + 3) / 4).clamp(min_cb, 2 * 1024 * 1024);
        let cap = 6usize;
        let stall_free_front = (eff_cb.saturating_mul(cap).saturating_mul(11)) / 10;
        let front = ideal_front.min(stall_free_front).max(eff_cb);
        return (eff_cb, cap, front);
    }

    if t <= 4 && gz_span < t.saturating_mul(caller_cb) {
        // Small-to-medium member at low thread count (`t <= 4`): exact 1-chunk-per-worker split
        // (`1` Direct-Front + `t - 1` suffix chunks, `cap = t - 1`) — minimizes finder windows,
        // avoids FP multiplication, eliminates pipeline stalls (`n_win == cap`), and bounds live
        // TokenBufs to `t - 1`. At `t >= 8` (`wd-64`, `binary`), fall through to `256 KiB`
        // L3-resident chunking so SMT / high-thread runs retain `>= 2x` chunks/core.
        let ideal_f0 = if t == 3 {
            0.34
        } else if t == 4 {
            0.30
        } else {
            (1.20 / (t as f64 + 0.5)).clamp(0.08, 0.30)
        };
        let front = ((gz_span as f64) * ideal_f0) as usize;
        let suffix = gz_span.saturating_sub(front);
        let workers = t - 1;
        let small_floor = (512 * 1024).min(caller_cb).max(min_cb);
        let eff_cb = ((suffix + workers - 1) / workers).clamp(small_floor, caller_cb);
        let front = front.max(eff_cb / 2);
        return (eff_cb, workers.max(2), front);
    }

    let base_cb = if t >= 12 || (t >= 8 && gz_span < 20 * 1024 * 1024) {
        256 * 1024
    } else {
        512 * 1024
    };
    let eff_cb = base_cb.min(caller_cb.max(16 * 1024));
    let cap = t;
    let ideal_f0 = if t == 3 {
        0.33
    } else if t == 4 {
        0.25
    } else {
        (1.10 / (t as f64 + 0.5)).clamp(0.05, 0.25)
    };
    let ideal_front = ((gz_span as f64) * ideal_f0) as usize;
    let stall_free_front = ((eff_cb as u64) * (cap as u64) * 11 / (10 * (t - 1) as u64)) as usize;
    let front = ideal_front.min(stall_free_front).max(eff_cb);
    (eff_cb, cap, front)
}

enum ReplayDest<'scope> {
    Direct(&'scope mut [u8]),
    Spill(Vec<u8>),
}

struct PendingCommit {
    start_bp: u64,
    #[allow(dead_code)]
    stop_bp: u64,
    done: Option<Result<(TokenBuf, Box<[u16; WINDOW]>), Err>>,
}

struct ReplayJob<'scope> {
    seq: u64,
    tok: TokenBuf,
    window: Box<[u8; WINDOW]>,
    hist_len: usize,
    dest: ReplayDest<'scope>,
}

struct FreshState<'scope> {
    finder_done: bool,
    starts: Vec<u64>,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
    next_header_candidate: Option<usize>,
    extending_plan: bool,
    next_p1_idx: usize,
    member_done_dispatch: bool,
    commit_queue: VecDeque<PendingCommit>,
    continuing_front: bool,
    front_done: bool,
    rem_out: Option<&'scope mut [u8]>,
    direct_written: usize,
    extra_segs_front: Vec<Vec<u8>>,
    next_seq: u64,
    prev_win: Box<[u8; WINDOW]>,
    cur_hist: usize,
    replay_queue: VecDeque<ReplayJob<'scope>>,
    free_tok_pool: Vec<TokenBuf>,
    tok_slots_created: usize,
    token_payload: usize,
    largest: usize,
    free_phi_pool: Vec<Box<[u16; WINDOW]>>,
    free_win_pool: Vec<Box<[u8; WINDOW]>>,
    chunk_crcs: BTreeMap<u64, (u32, usize)>,
    spills: BTreeMap<u64, Vec<u8>>,
    in_flight_p1: usize,
    in_flight_replay: usize,
    member_end_bitpos: Option<u64>,
    member_finished: bool,
    fatal: Option<Err>,
    chunks_found: usize,
    chunks_kept: usize,
    fp_recoveries: usize,
}

enum DrainAction {
    None,
    ContinueFront(TokenBuf, Box<[u16; WINDOW]>, u64),
    ExtendPlan(usize, usize),
}

enum PipeItem<'scope> {
    ContinueFront(TokenBuf, Box<[u16; WINDOW]>, u64),
    ExtendPlan(usize, usize),
    Replay(ReplayJob<'scope>),
    StartP1(u64, u64, TokenBuf, Box<[u16; WINDOW]>),
    Done,
}

#[inline(always)]
fn chunk_stop_bp(
    starts: &[u64],
    idx: usize,
    provisional_body_end: usize,
    bounded_by_candidate: bool,
) -> u64 {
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
fn carve_dest<'scope>(
    rem_out: &mut Option<&'scope mut [u8]>,
    direct_written: &mut usize,
    need: usize,
) -> ReplayDest<'scope> {
    if need == 0 {
        return ReplayDest::Spill(Vec::new());
    }
    if let Some(rem) = rem_out.take() {
        if need <= rem.len() {
            let (slice, rest) = rem.split_at_mut(need);
            *rem_out = Some(rest);
            *direct_written += need;
            return ReplayDest::Direct(slice);
        }
        // Capacity exhausted: leave `*rem_out = None` so all remaining chunks spill in strict seq order.
    }
    ReplayDest::Spill(vec![0u8; need])
}

#[inline(always)]
fn all_done(st: &FreshState<'_>) -> bool {
    st.finder_done
        && st.front_done
        && st.member_finished
        && !st.extending_plan
        && !st.continuing_front
        && st.commit_queue.is_empty()
        && st.replay_queue.is_empty()
        && st.in_flight_p1 == 0
        && st.in_flight_replay == 0
}

fn drain_commits<'scope>(st: &mut FreshState<'scope>) -> DrainAction {
    if !st.front_done {
        return DrainAction::None;
    }
    while let Some(front) = st.commit_queue.front() {
        if st.continuing_front || st.extending_plan || front.done.is_none() {
            break;
        }
        let mut entry = st.commit_queue.pop_front().unwrap();
        let (mut tok, phi) = match entry.done.take().unwrap() {
            Ok(v) => v,
            Err(e) => {
                st.fatal = Some(e);
                return DrainAction::None;
            }
        };
        let end_bp = tok.end_bitpos;
        if tok.finished {
            st.member_done_dispatch = true;
            st.member_end_bitpos = Some(end_bp);
            while let Some(mut later) = st.commit_queue.pop_front() {
                if let Some(Ok((ltok, lphi))) = later.done.take() {
                    st.free_tok_pool.push(ltok);
                    st.free_phi_pool.push(lphi);
                }
            }
            st.free_phi_pool.push(phi);
            tok.finalize_cmds();
            st.token_payload += tok.lits.len() + 4 * tok.cmds.len();
            st.largest = st.largest.max(tok.out_len);
            let mut win = st
                .free_win_pool
                .pop()
                .unwrap_or_else(|| vec![0u8; WINDOW].try_into().unwrap());
            std::mem::swap(&mut st.prev_win, &mut win);
            let hist = st.cur_hist;
            let dest = carve_dest(&mut st.rem_out, &mut st.direct_written, tok.out_len);
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            st.replay_queue.push_back(ReplayJob {
                seq,
                tok,
                window: win,
                hist_len: hist,
                dest,
            });
            st.member_finished = true;
            break;
        }

        // Cancel speculative entries strictly before `end_bp`.
        while let Some(next_q) = st.commit_queue.front() {
            if next_q.start_bp < end_bp {
                let mut skipped = st.commit_queue.pop_front().unwrap();
                if let Some(Ok((stok, sphi))) = skipped.done.take() {
                    st.free_tok_pool.push(stok);
                    st.free_phi_pool.push(sphi);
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
            entry.done = Some(Ok((tok, phi)));
            st.commit_queue.push_front(entry);
            st.extending_plan = true;
            return DrainAction::ExtendPlan(resume_byte, skip_cand_upto);
        }
        if end_bp == next_bp {
            let mut win = st
                .free_win_pool
                .pop()
                .unwrap_or_else(|| vec![0u8; WINDOW].try_into().unwrap());
            // Resolve into a recycled buffer. Transfer the old history directly to replay.
            let hist = st.cur_hist;
            let new_hist = resolve_phi_valid(&phi, &st.prev_win, hist, tok.out_len, &mut win);
            std::mem::swap(&mut st.prev_win, &mut win);
            st.cur_hist = new_hist;
            st.free_phi_pool.push(phi);
            tok.finalize_cmds();
            st.token_payload += tok.lits.len() + 4 * tok.cmds.len();
            st.largest = st.largest.max(tok.out_len);
            let dest = carve_dest(&mut st.rem_out, &mut st.direct_written, tok.out_len);
            let seq = st.next_seq;
            st.next_seq += 1;
            st.chunks_kept += 1;
            st.replay_queue.push_back(ReplayJob {
                seq,
                tok,
                window: win,
                hist_len: hist,
                dest,
            });
        } else {
            entry.stop_bp = next_bp;
            entry.done = None;
            st.commit_queue.push_front(entry);
            st.continuing_front = true;
            return DrainAction::ContinueFront(tok, phi, next_bp);
        }
    }
    DrainAction::None
}

/// Decode ONE gzip member starting at `body` (prepending verified `prefix` into the SAME single
/// `calloc` allocation!) using the unified single-scope `A + C` engine.
/// Returns `(out_vec, next_byte_pos, crc32, stats)`.
fn decode_one_member_pay_once(
    padded: &[u8],
    data_len: usize,
    body: usize,
    prefix: &[u8],
    threads: usize,
    caller_cb: usize,
    provisional_cand: Option<usize>,
) -> Result<(Vec<u8>, usize, u32, PayOnceStats), Err> {
    let raw = &padded[..data_len];
    if body + 8 > data_len {
        return Err("truncated gzip trailer");
    }
    let body_end = data_len - 8;
    let (prov_end, bounded_init, cand_init) = match provisional_cand {
        Some(c) if c >= body + 8 && c <= data_len => (c - 8, true, Some(c)),
        _ => (body_end, false, None),
    };
    let gz_span = prov_end.saturating_sub(body);
    let cap_hint = bomb_safe_prealloc_cap(raw, prov_end);

    // Allocate ONE `calloc` output buffer for `prefix + member` (zero eager `memset(0)`!).
    let alloc_len = prefix
        .len()
        .saturating_add(cap_hint)
        .saturating_add(OUT_MARGIN);
    let mut out = vec![0u8; alloc_len];
    if !prefix.is_empty() {
        out[..prefix.len()].copy_from_slice(prefix);
    }

    let t = threads.max(1);
    // A large expansion hint implies more replay work per compressed
    // byte. Limit live commands in that regime. A false hint changes
    // partitioning only. Never treat ISIZE as a decoded length or bound.
    let request = if t >= 8 && cap_hint >= gz_span.saturating_mul(4) {
        caller_cb.min(if t >= 12 { 160 * 1024 } else { 192 * 1024 })
    } else {
        caller_cb
    };
    let (eff_cb, cap, front_target_bytes) = choose_geometry(t, gz_span, request);

    // 1T or genuinely small member: isolated 1-pass direct into `&mut out[prefix.len()..]` (zero thread spawn).
    let total_rem_gz = body_end.saturating_sub(body);
    if t == 1
        || total_rem_gz < eff_cb.saturating_mul(2)
        || (!bounded_init && front_target_bytes >= gz_span)
    {
        let mut dec = DirectSliceDecoder::new();
        let dummy_target = AtomicU64::new(TARGET_NONE);
        let fres = {
            let (_, out_body) = out.split_at_mut(prefix.len());
            dec.decode_front_direct(padded, body, body_end, out_body, &dummy_target, |_| {
                TargetAction::Continue(TARGET_NONE)
            })?
        };
        let end_byte = verify_deflate_end_bounded(fres.end_bp, body, data_len)?;
        let next_pos =
            verify_trailer_bounded(raw, end_byte, data_len, fres.crc32, fres.total_len as u32)?;
        out.truncate(prefix.len() + fres.direct_len);
        if !fres.extra_segs.is_empty() {
            let extra_total: usize = fres.extra_segs.iter().map(|s| s.len()).sum();
            out.reserve_exact(extra_total);
            for seg in fres.extra_segs {
                out.extend_from_slice(&seg);
            }
        }
        let stats = PayOnceStats {
            path: "direct_1t_calloc",
            members: 1,
            chunks_found: 1,
            chunks_kept: 1,
            eff_cb,
            cap: 1,
            front_direct_bytes: fres.total_len,
            out_bytes: out.len() as u64,
            crc32_last: fres.crc32,
            ..PayOnceStats::default()
        };
        return Ok((out, next_pos, fres.crc32, stats));
    }

    // Multi-thread single-scope A + C engine.
    let suffix_start_byte = body.saturating_add(front_target_bytes).min(prov_end);
    let suffix_span = prov_end.saturating_sub(suffix_start_byte);
    let n_win = (suffix_span + eff_cb - 1) / eff_cb;
    let spawned_workers = t - 1;

    let f_next_win = AtomicUsize::new(0);
    let f_remaining = AtomicUsize::new(spawned_workers);
    let f_abort = AtomicBool::new(false);
    let f_found: Mutex<Vec<Option<u64>>> = Mutex::new(vec![None; n_win]);
    // First possible hit. The front may run freely before this bit.
    let next_target_bp = AtomicU64::new((suffix_start_byte as u64) * 8);
    let fcfg = finder_cfg();
    let lut = global_lut16_nib();

    let (
        end_bp,
        member_total_len,
        member_crc,
        direct_written,
        extra_segs_front,
        spills,
        chunks_found,
        chunks_kept,
        fp_recoveries,
        front_direct_bytes,
        slots,
        token_reserved,
        token_payload,
        largest,
    ) = {
        let (_, out_body) = out.split_at_mut(prefix.len());
        let shared = Mutex::new(FreshState {
            finder_done: n_win == 0,
            starts: vec![body as u64 * 8, u64::MAX],
            provisional_body_end: prov_end,
            bounded_by_candidate: bounded_init,
            next_header_candidate: cand_init,
            extending_plan: false,
            next_p1_idx: 1,
            member_done_dispatch: n_win == 0,
            commit_queue: VecDeque::with_capacity(cap + 2),
            continuing_front: false,
            front_done: false,
            rem_out: None,
            direct_written: 0,
            extra_segs_front: Vec::new(),
            next_seq: 0,
            prev_win: vec![0u8; WINDOW].try_into().unwrap(),
            cur_hist: 0,
            replay_queue: VecDeque::with_capacity(cap + 2),
            free_tok_pool: Vec::with_capacity(cap),
            tok_slots_created: 0,
            token_payload: 0,
            largest: 0,
            free_phi_pool: Vec::with_capacity(cap),
            free_win_pool: Vec::with_capacity(cap),
            chunk_crcs: BTreeMap::new(),
            spills: BTreeMap::new(),
            in_flight_p1: 0,
            in_flight_replay: 0,
            member_end_bitpos: None,
            member_finished: false,
            fatal: None,
            chunks_found: 1,
            chunks_kept: 0,
            fp_recoveries: 0,
        });
        let cv = Condvar::new();

        if n_win == 0 {
            let init_t = if bounded_init {
                (prov_end as u64) * 8
            } else {
                TARGET_NONE
            };
            next_target_bp.store(init_t, Ordering::Release);
        }

        let worker_loop =
            |shared: &Mutex<FreshState<'_>>, cv: &Condvar, p1_opt: &mut Option<Pass1Worker>| {
                loop {
                    let item = {
                        let mut st = shared.lock().unwrap();
                        loop {
                            if st.fatal.is_some() {
                                cv.notify_all();
                                break PipeItem::Done;
                            }
                            if st.front_done {
                                let q_before =
                                    (st.next_seq, st.member_finished, st.fatal.is_some());
                                let r_before = st.replay_queue.len();
                                let f_before = st.free_tok_pool.len();
                                match drain_commits(&mut st) {
                                    DrainAction::ContinueFront(tok, phi, stop_bp) => {
                                        if st.replay_queue.len() > r_before
                                            || st.free_tok_pool.len() > f_before
                                        {
                                            cv.notify_all();
                                        } else {
                                            cv.notify_one();
                                        }
                                        break PipeItem::ContinueFront(tok, phi, stop_bp);
                                    }
                                    DrainAction::ExtendPlan(resume_byte, skip_cand_upto) => {
                                        if st.replay_queue.len() > r_before
                                            || st.free_tok_pool.len() > f_before
                                        {
                                            cv.notify_all();
                                        }
                                        break PipeItem::ExtendPlan(resume_byte, skip_cand_upto);
                                    }
                                    DrainAction::None => {}
                                }
                                if st.fatal.is_some() {
                                    cv.notify_all();
                                    break PipeItem::Done;
                                }
                                let pushed_or_freed = st.replay_queue.len() > r_before
                                    || st.free_tok_pool.len() > f_before;
                                if q_before != (st.next_seq, st.member_finished, st.fatal.is_some())
                                    || pushed_or_freed
                                {
                                    if st.member_finished
                                        || st.replay_queue.len() + st.free_tok_pool.len() > 1
                                    {
                                        cv.notify_all();
                                    } else {
                                        cv.notify_one();
                                    }
                                }
                            }
                            if let Some(rjob) = st.replay_queue.pop_front() {
                                st.in_flight_replay += 1;
                                if !st.replay_queue.is_empty() {
                                    cv.notify_one();
                                }
                                break PipeItem::Replay(rjob);
                            }
                            if st.finder_done && !st.member_done_dispatch {
                                let n_cur = st.starts.len() - 1;
                                if st.next_p1_idx < n_cur {
                                    let tok_opt = st.free_tok_pool.pop().or_else(|| {
                                        if st.tok_slots_created < cap {
                                            st.tok_slots_created += 1;
                                            Some(TokenBuf::with_chunk_cap(eff_cb))
                                        } else {
                                            None
                                        }
                                    });
                                    if let Some(tok) = tok_opt {
                                        let phi = st.free_phi_pool.pop().unwrap_or_else(|| {
                                            vec![0u16; WINDOW].try_into().unwrap()
                                        });
                                        let idx = st.next_p1_idx;
                                        st.next_p1_idx += 1;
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
                                        st.in_flight_p1 += 1;
                                        st.commit_queue.push_back(PendingCommit {
                                            start_bp,
                                            stop_bp,
                                            done: None,
                                        });
                                        if !st.member_done_dispatch
                                            && (!st.free_tok_pool.is_empty()
                                                || st.tok_slots_created < cap)
                                        {
                                            cv.notify_one();
                                        }
                                        break PipeItem::StartP1(start_bp, stop_bp, tok, phi);
                                    }
                                }
                            }
                            if all_done(&st) {
                                cv.notify_all();
                                break PipeItem::Done;
                            }
                            st = cv.wait(st).unwrap();
                        }
                    };

                    match item {
                        PipeItem::Done => break,
                        PipeItem::ExtendPlan(resume_byte, skip_cand_upto) => {
                            let next_plan = find_chunks_repaired_after(
                                raw,
                                resume_byte,
                                skip_cand_upto,
                                data_len,
                                eff_cb,
                                1,
                                fcfg,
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
                        PipeItem::ContinueFront(mut tok, mut phi, stop_bp) => {
                            let p1 = p1_opt.get_or_insert_with(Pass1Worker::new);
                            let prev_bp = tok.end_bitpos;
                            let r = p1.run_continue(padded, body_end, stop_bp, &mut tok, &mut phi);
                            let mut st = shared.lock().unwrap();
                            st.continuing_front = false;
                            match r {
                                Ok(()) => {
                                    if !tok.finished && tok.end_bitpos <= prev_bp {
                                        st.fatal = Some("chunk chaining made no progress");
                                        st.free_tok_pool.push(tok);
                                        st.free_phi_pool.push(phi);
                                    } else if let Some(front) = st.commit_queue.front_mut() {
                                        front.done = Some(Ok((tok, phi)));
                                    } else {
                                        st.free_tok_pool.push(tok);
                                        st.free_phi_pool.push(phi);
                                    }
                                }
                                Err(e) => {
                                    st.fatal = Some(e);
                                    st.free_tok_pool.push(tok);
                                    st.free_phi_pool.push(phi);
                                }
                            }
                            cv.notify_all();
                        }
                        PipeItem::Replay(mut rjob) => {
                            let out_len = rjob.tok.out_len;
                            let res = match &mut rjob.dest {
                                ReplayDest::Direct(slice) => {
                                    replay_tokens_k4(&rjob.tok, &rjob.window, rjob.hist_len, slice)
                                }
                                ReplayDest::Spill(vec) => {
                                    replay_tokens_k4(&rjob.tok, &rjob.window, rjob.hist_len, vec)
                                }
                            };
                            let mut st = shared.lock().unwrap();
                            st.in_flight_replay -= 1;
                            st.free_tok_pool.push(rjob.tok);
                            st.free_win_pool.push(rjob.window);
                            match res {
                                Ok(crc) => {
                                    st.chunk_crcs.insert(rjob.seq, (crc, out_len));
                                    if let ReplayDest::Spill(vec) = rjob.dest {
                                        if !vec.is_empty() {
                                            st.spills.insert(rjob.seq, vec);
                                        }
                                    }
                                }
                                Err(e) => {
                                    st.fatal = Some(e);
                                }
                            }
                            if all_done(&st) || st.fatal.is_some() {
                                cv.notify_all();
                            } else {
                                cv.notify_one();
                            }
                        }
                        PipeItem::StartP1(start_bp, stop_bp, mut tok, mut phi) => {
                            let p1 = p1_opt.get_or_insert_with(Pass1Worker::new);
                            let r = p1
                                .run_start(padded, body_end, start_bp, stop_bp, &mut tok, &mut phi);
                            let mut st = shared.lock().unwrap();
                            st.in_flight_p1 -= 1;
                            if let Some(entry) = st
                                .commit_queue
                                .iter_mut()
                                .find(|e| e.start_bp == start_bp && e.done.is_none())
                            {
                                match r {
                                    Ok(()) => entry.done = Some(Ok((tok, phi))),
                                    Err(e) => {
                                        entry.done = Some(Err(e));
                                        st.free_tok_pool.push(tok);
                                        st.free_phi_pool.push(phi);
                                    }
                                }
                            } else {
                                // Speculative chunk was already cancelled by Direct-Front or BFINAL.
                                st.free_tok_pool.push(tok);
                                st.free_phi_pool.push(phi);
                            }
                            if st.front_done || all_done(&st) {
                                cv.notify_all();
                            } else {
                                cv.notify_one();
                            }
                        }
                    }
                }
            };

        let mut front_direct_bytes_out = 0usize;
        std::thread::scope(|sc| {
            // Spawn Workers `1..t-1` inside the SINGLE `std::thread::scope`.
            for _ in 0..spawned_workers {
                let shared_ref = &shared;
                let cv_ref = &cv;
                let f_next_ref = &f_next_win;
                let f_rem_ref = &f_remaining;
                let f_abort_ref = &f_abort;
                let f_found_ref = &f_found;
                let target_ref = &next_target_bp;
                sc.spawn(move || {
                    // Phase A: Cooperative `repaired_finder` over `[suffix_start_byte..prov_end]`.
                    if n_win > 0 {
                        let mut fdec = FinderDecoder::default();
                        loop {
                            if f_abort_ref.load(Ordering::Relaxed) {
                                break;
                            }
                            let w = f_next_ref.fetch_add(1, Ordering::Relaxed);
                            if w >= n_win {
                                break;
                            }
                            let win_lo = suffix_start_byte + w * eff_cb;
                            let win_hi = (win_lo + eff_cb.min(96 * 1024))
                                .min(suffix_start_byte + (w + 1) * eff_cb)
                                .min(prov_end);
                            let from = win_lo as u64 * 8;
                            let to = win_hi as u64 * 8;
                            let bp =
                                find_block_repaired(lut, &mut fdec, raw, from, to, prov_end, fcfg);
                            f_found_ref.lock().unwrap()[w] = bp;
                        }
                        if f_rem_ref.fetch_sub(1, Ordering::AcqRel) == 1 {
                            let mut st = shared_ref.lock().unwrap();
                            if !st.front_done && st.fatal.is_none() {
                                let found_vec = f_found_ref.lock().unwrap();
                                let mut s = Vec::with_capacity(found_vec.len() + 2);
                                s.push(body as u64 * 8);
                                for bp in found_vec.iter().flatten() {
                                    if *bp > *s.last().unwrap() {
                                        s.push(*bp);
                                    }
                                }
                                let first_t = if s.len() > 1 {
                                    s[1]
                                } else if st.bounded_by_candidate {
                                    (st.provisional_body_end as u64) * 8
                                } else {
                                    TARGET_NONE
                                };
                                s.push(u64::MAX);
                                st.chunks_found = s.len() - 1;
                                st.starts = s;
                                st.finder_done = true;
                                if st.starts.len() <= 2 {
                                    st.member_done_dispatch = true;
                                }
                                target_ref.store(first_t, Ordering::Release);
                            } else {
                                st.finder_done = true;
                            }
                            cv_ref.notify_all();
                        }
                    }
                    // Phase C: Unified Pass 1 / ContinueFront / ExtendPlan / Replay loop.
                    let mut p1_opt: Option<Pass1Worker> = None;
                    worker_loop(shared_ref, cv_ref, &mut p1_opt);
                });
            }

            // Worker 0 (calling thread): Phase B Direct-Front directly into `out_body`!
            let mut front_dec = DirectSliceDecoder::new();
            let front_res = front_dec.decode_front_direct(
                padded,
                body,
                body_end,
                out_body,
                &next_target_bp,
                |bp| {
                    let need_extend: Option<(usize, usize)>;
                    {
                        let mut st = shared.lock().unwrap();
                        // Finder workers publish before entering the work pool. They
                        // never need a token slot or the front to reach publication.
                        while !st.finder_done && st.fatal.is_none() {
                            st = cv.wait(st).unwrap();
                        }
                        if st.fatal.is_some() {
                            return TargetAction::Continue(TARGET_NONE);
                        }
                        // Cancel any speculative chunks strictly before `bp`.
                        while let Some(front_q) = st.commit_queue.front() {
                            if front_q.start_bp < bp {
                                let mut skipped = st.commit_queue.pop_front().unwrap();
                                if let Some(Ok((stok, sphi))) = skipped.done.take() {
                                    st.free_tok_pool.push(stok);
                                    st.free_phi_pool.push(sphi);
                                }
                                st.fp_recoveries += 1;
                            } else {
                                break;
                            }
                        }
                        let n = st.starts.len() - 1;
                        while st.next_p1_idx < n && st.starts[st.next_p1_idx] < bp {
                            st.next_p1_idx += 1;
                            st.fp_recoveries += 1;
                        }
                        let next_bp = if let Some(front_q) = st.commit_queue.front() {
                            front_q.start_bp
                        } else if st.next_p1_idx < n {
                            st.starts[st.next_p1_idx]
                        } else {
                            u64::MAX
                        };
                        if next_bp != u64::MAX {
                            if bp == next_bp {
                                return TargetAction::Hit(st.next_p1_idx);
                            }
                            next_target_bp.store(next_bp, Ordering::Release);
                            cv.notify_all();
                            return TargetAction::Continue(next_bp);
                        }
                        if st.bounded_by_candidate {
                            let resume_byte = st.provisional_body_end.max((bp / 8) as usize);
                            let skip_cand_upto = st
                                .next_header_candidate
                                .map(|c| c.saturating_add(1))
                                .unwrap_or(0)
                                .max(resume_byte.saturating_add(8));
                            need_extend = Some((resume_byte, skip_cand_upto));
                        } else {
                            next_target_bp.store(TARGET_NONE, Ordering::Release);
                            return TargetAction::Continue(TARGET_NONE);
                        }
                    }
                    // Disproved fake header candidate encountered during Direct-Front: extend plan outside lock.
                    if let Some((resume_byte, skip_cand_upto)) = need_extend {
                        let next_plan = find_chunks_repaired_after(
                            raw,
                            resume_byte,
                            skip_cand_upto,
                            data_len,
                            eff_cb,
                            1,
                            fcfg,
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
                        while st.next_p1_idx < n && st.starts[st.next_p1_idx] < bp {
                            st.next_p1_idx += 1;
                        }
                        if st.next_p1_idx < n {
                            st.member_done_dispatch = false;
                            let next_bp = st.starts[st.next_p1_idx];
                            if bp == next_bp {
                                cv.notify_all();
                                return TargetAction::Hit(st.next_p1_idx);
                            }
                            next_target_bp.store(next_bp, Ordering::Release);
                            cv.notify_all();
                            return TargetAction::Continue(next_bp);
                        }
                        let next_t = if st.bounded_by_candidate {
                            (st.provisional_body_end as u64) * 8
                        } else {
                            TARGET_NONE
                        };
                        next_target_bp.store(next_t, Ordering::Release);
                        cv.notify_all();
                        return TargetAction::Continue(next_t);
                    }
                    TargetAction::Continue(TARGET_NONE)
                },
            );

            match front_res {
                Err(e) => {
                    f_abort.store(true, Ordering::Release);
                    let mut st = shared.lock().unwrap();
                    st.fatal = Some(e);
                    st.front_done = true;
                    cv.notify_all();
                }
                Ok(fres) => {
                    front_direct_bytes_out = fres.total_len;
                    if fres.hit_idx.is_none() {
                        // Direct-Front decoded the entire member straight to BFINAL=1!
                        f_abort.store(true, Ordering::Release);
                        let mut st = shared.lock().unwrap();
                        st.front_done = true;
                        st.member_finished = true;
                        st.member_done_dispatch = true;
                        st.member_end_bitpos = Some(fres.end_bp);
                        st.direct_written = fres.direct_len;
                        st.extra_segs_front = fres.extra_segs;
                        st.chunk_crcs.insert(0, (fres.crc32, fres.total_len));
                        st.next_seq = 1;
                        st.chunks_kept = 1;
                        while let Some(mut later) = st.commit_queue.pop_front() {
                            if let Some(Ok((ltok, lphi))) = later.done.take() {
                                st.free_tok_pool.push(ltok);
                                st.free_phi_pool.push(lphi);
                            }
                        }
                        cv.notify_all();
                    } else {
                        // Exact hit on `starts[k]`: hand off `rest` + `prev_win` and join worker pool!
                        let rem_opt = if fres.extra_segs.is_empty() {
                            let (_front_written, rest) = out_body.split_at_mut(fres.direct_len);
                            Some(rest)
                        } else {
                            None
                        };
                        {
                            let mut st = shared.lock().unwrap();
                            st.rem_out = rem_opt;
                            st.direct_written = fres.direct_len;
                            st.extra_segs_front = fres.extra_segs;
                            st.prev_win = fres.last_win;
                            st.cur_hist = fres.hist_len;
                            st.chunk_crcs.insert(0, (fres.crc32, fres.total_len));
                            st.next_seq = 1;
                            st.chunks_kept = 1;
                            // Cancel any speculative chunks strictly before `fres.end_bp`.
                            while let Some(front_q) = st.commit_queue.front() {
                                if front_q.start_bp < fres.end_bp {
                                    let mut skipped = st.commit_queue.pop_front().unwrap();
                                    if let Some(Ok((stok, sphi))) = skipped.done.take() {
                                        st.free_tok_pool.push(stok);
                                        st.free_phi_pool.push(sphi);
                                    }
                                    st.fp_recoveries += 1;
                                } else {
                                    break;
                                }
                            }
                            let n = st.starts.len() - 1;
                            while st.next_p1_idx < n && st.starts[st.next_p1_idx] < fres.end_bp {
                                st.next_p1_idx += 1;
                                st.fp_recoveries += 1;
                            }
                            st.front_done = true;
                            cv.notify_all();
                        }
                        let mut p1_opt: Option<Pass1Worker> = None;
                        worker_loop(&shared, &cv, &mut p1_opt);
                    }
                }
            }
        });

        let st = shared.into_inner().unwrap();
        if let Some(e) = st.fatal {
            return Err(e);
        }
        let end_bp = st
            .member_end_bitpos
            .ok_or("truncated gzip stream (missing BFINAL)")?;
        let parts: Vec<(u32, usize)> = st.chunk_crcs.values().copied().collect();
        let (crc, total_len) = combine_crcs_ordered(&parts);
        (
            end_bp,
            total_len,
            crc,
            st.direct_written,
            st.extra_segs_front,
            st.spills,
            st.chunks_found,
            st.chunks_kept,
            st.fp_recoveries,
            front_direct_bytes_out,
            st.tok_slots_created,
            st.free_tok_pool
                .iter()
                .map(|t| t.lits.capacity() + 4 * t.cmds.capacity())
                .sum(),
            st.token_payload,
            st.largest,
        )
    };

    // Verify DEFLATE EOF and RFC 1952 trailer BEFORE doing any spill assembly!
    let end_byte = verify_deflate_end_bounded(end_bp, body, data_len)?;
    let next_pos =
        verify_trailer_bounded(raw, end_byte, data_len, member_crc, member_total_len as u32)?;

    let spill_count = extra_segs_front.len() + spills.len();
    out.truncate(prefix.len() + direct_written);
    if spill_count > 0 {
        let extra_bytes: usize = extra_segs_front.iter().map(|s| s.len()).sum::<usize>()
            + spills.values().map(|s| s.len()).sum::<usize>();
        out.reserve_exact(extra_bytes);
        for seg in extra_segs_front {
            out.extend_from_slice(&seg);
        }
        for (_, seg) in spills {
            out.extend_from_slice(&seg);
        }
    }

    let stats = PayOnceStats {
        path: "single_scope_pay_once",
        members: 1,
        chunks_found,
        chunks_kept,
        fp_recoveries,
        spills: spill_count,
        eff_cb,
        cap,
        front_direct_bytes,
        slots,
        token_reserved,
        token_payload,
        largest,
        out_bytes: out.len() as u64,
        crc32_last: member_crc,
    };
    Ok((out, next_pos, member_crc, stats))
}

// ============================================================================
// 4. Public Opt-In Entry Point (`decode_fresh_pay_once`)
// ============================================================================

/// Opt-in safe-Rust fresh-output pay-once gzip decoder (`A + C + D`).
///
/// Preserves exact RFC 1952/1951 byte, CRC-32, ISIZE, multi-member, and error semantics while
/// eliminating redundant intermediate traffic, eager zeroing, `mremap` doublings, and L3 cliffs.
pub fn decode_fresh_pay_once_stats(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, PayOnceStats), Err> {
    let body0 = check_input(padded, data_len)?;
    let raw = &padded[..data_len];
    let t = threads.max(1);
    let caller_cb = chunk_bytes.max(16 * 1024);

    // Fast path 1: Pure-stored single-member stream (`BTYPE=0` chain -> 1 calloc + parallel copy + CRC).
    if let Some(res) = try_decode_pure_stored(raw, body0, t) {
        return res;
    }

    // Fast path 2 (Tier 1): BGZF `FEXTRA` `BC` `O(M)` jump walk.
    if t >= 2 && data_len >= 36 {
        if let Some(spans) = try_bgzf_walk(raw, 0) {
            if let Some(sum_isize) = check_rule_b1(&spans, data_len) {
                return decode_shape2_option_a(
                    padded,
                    data_len,
                    &[],
                    0,
                    &spans,
                    sum_isize,
                    t,
                    caller_cb,
                );
            }
            return decode_shape2_option_b(padded, data_len, &[], 0, &spans, t, caller_cb);
        }
    }

    // Fast path 3 (Tier 2): 2-Stage SWAR `1f 8b 08` Probe A (`<= 2 MiB` scan).
    let mut prefix: Vec<u8> = Vec::new();
    let mut prefix_members = 0usize;
    let mut cur_pos = 0usize;
    let mut cur_body = body0;
    let mut cand_opt: Option<usize> = None;

    if data_len >= 36 {
        let last_isize =
            u32::from_le_bytes(raw[data_len - 4..data_len].try_into().unwrap()) as usize;
        loop {
            let probe_from = cur_body.saturating_add(8);
            let rem_gz = data_len.saturating_sub(cur_pos);
            // Stage A1: always scan the leading 16 KiB (~0.5 us, 256 cache lines) to catch
            // Shape 1 tiny leading members (`[\n`) and 64 KiB blocked multi-member streams.
            // Stage A2: extend scan to 2 MiB only when trailing `ISIZE < 2 * rem_gz` (structural
            // multi-member indicator; skips 2 MiB cold-read traffic on single-member compressed streams).
            let span = if last_isize < rem_gz.saturating_mul(2) {
                PROBE_A_SPAN
            } else {
                SHAPE1_MAX_MEMBER_GZ
            };
            let probe_end = probe_from.saturating_add(span).min(data_len);
            cand_opt = if probe_from < probe_end {
                scan_next_member_header_any_bfinal(padded, data_len, probe_from, probe_end)
            } else {
                None
            };

            // Shape 1 peel: if a candidate appears within `<= 16 KiB`, verify & peel tiny leading
            // member(s) using isolated `DirectSliceDecoder` (`o = 0`, bounded to `16 KiB` total prefix).
            if let Some(cand) = cand_opt {
                if prefix_members < SHAPE1_MAX_MEMBERS
                    && cand.saturating_sub(cur_pos) <= SHAPE1_MAX_MEMBER_GZ
                    && prefix.len() < SHAPE1_MAX_PREFIX_OUT
                {
                    let mut pdec = DirectSliceDecoder::new();
                    let mut tmp = Vec::new();
                    let rem_cap = SHAPE1_MAX_PREFIX_OUT - prefix.len();
                    if let Ok((end_byte, mlen, crc)) = pdec.decode_member_grow(
                        padded,
                        cur_body,
                        data_len.saturating_sub(8),
                        &mut tmp,
                        Some(rem_cap),
                    ) {
                        if verify_deflate_end_bounded((end_byte as u64) * 8, cur_body, data_len)
                            .is_ok()
                        {
                            if let Ok(next_pos) =
                                verify_trailer_bounded(raw, end_byte, data_len, crc, mlen as u32)
                            {
                                if next_pos < data_len
                                    && next_pos.saturating_sub(cur_pos) <= SHAPE1_MAX_MEMBER_GZ
                                {
                                    prefix.extend_from_slice(&tmp[..mlen]);
                                    prefix_members += 1;
                                    cur_pos = next_pos;
                                    cur_body = parse_header_bounded(raw, cur_pos, data_len)?;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
            break;
        }

        // Shape 2 check: if `t >= 2` and a real multi-member boundary was found by Probe A,
        // collect all remaining member spans and decide whether parallel-by-member beats intra-member.
        if t >= 2 {
            if let Some(first_cand) = cand_opt {
                if let Some(spans) = scan_member_spans_swar(padded, data_len, cur_pos, first_cand) {
                    let rem_gz = data_len - cur_pos;
                    let max_m_gz = spans
                        .iter()
                        .map(|s| s.gz_end.saturating_sub(s.hdr_off))
                        .max()
                        .unwrap_or(rem_gz);
                    // Dispatch Shape 2 parallel-by-member when member-level parallelism keeps
                    // cores balanced (either `M >= t` or no single member dominates > 65% of gz).
                    if spans.len() >= 2 && (spans.len() >= t || max_m_gz * 100 <= rem_gz * 65) {
                        if let Some(sum_isize) = check_rule_b1(&spans, rem_gz) {
                            return decode_shape2_option_a(
                                padded,
                                data_len,
                                &prefix,
                                prefix_members,
                                &spans,
                                sum_isize,
                                t,
                                caller_cb,
                            );
                        }
                        return decode_shape2_option_b(
                            padded,
                            data_len,
                            &prefix,
                            prefix_members,
                            &spans,
                            t,
                            caller_cb,
                        );
                    }
                }
            }
        }
    }

    // Single-member (or Shape 1 tiny-prefix + huge-member) unified A + C engine.
    let (mut out, mut next_pos, mut last_crc, mut stats) =
        decode_one_member_pay_once(padded, data_len, cur_body, &prefix, t, caller_cb, cand_opt)?;
    stats.members += prefix_members;
    if prefix_members > 0 {
        stats.path = "shape1_peel_pay_once";
    }

    // If trailing member(s) follow the main member (e.g., trailing `]\n`), finish them cleanly.
    if next_pos < data_len {
        let (extra_members, tail_crc, extra_chunks) =
            decode_remaining_sequential(padded, data_len, next_pos, &mut out, t, caller_cb)?;
        stats.members += extra_members;
        stats.chunks_kept += extra_chunks;
        last_crc = tail_crc;
        next_pos = data_len;
    }
    debug_assert_eq!(next_pos, data_len);
    stats.out_bytes = out.len() as u64;
    stats.crc32_last = last_crc;
    Ok((out, stats))
}

/// Public opt-in fresh-output pay-once decoder returning `(out, out_bytes)`.
pub fn decode_fresh_pay_once(
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64), Err> {
    let (out, st) = decode_fresh_pay_once_stats(padded, data_len, threads, chunk_bytes)?;
    Ok((out, st.out_bytes))
}
