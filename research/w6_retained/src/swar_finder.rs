//! W6-M4: Exact 5-byte-per-`u64` SWAR stored-block detector & parallel member-header scanner.
//!
//! `#![forbid(unsafe_code)]`, stream-agnostic (ZERO corpus sniffing).

use std::sync::atomic::{AtomicUsize, Ordering};
use upigz_integration_candidate::fast_bce::Decoder;
use upigz_w5_candidate::repairs::repaired_finder::{
    global_lut16_nib, lut_find_block_nibble, ChunkPlan, FinderConfig, Lut16Nibble,
};
use upigz_w5_candidate::repairs::repaired_gzip::probe_header_bounded;

/// Check whether a valid DEFLATE block header begins at `body`.
#[inline(always)]
fn precode_complete(inp: &[u8], bitpos: u64) -> bool {
    let p = (bitpos / 8) as usize;
    let p2 = ((bitpos + 17) / 8) as usize;
    if p + 8 > inp.len() || p2 + 8 > inp.len() {
        return false;
    }
    let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (bitpos % 8);
    let hclen = ((w >> 13) & 15) as usize + 4;
    let w2 = u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> ((bitpos + 17) % 8);
    let mut count = [0u32; 8];
    for i in 0..hclen {
        count[((w2 >> (3 * i)) & 7) as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
}

fn fixed_huff_prefix_ok(padded: &[u8], body: usize, data_len: usize) -> bool {
    let body_end = data_len.saturating_sub(8);
    if body >= body_end || body >= padded.len() {
        return false;
    }
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    let raw = &padded[..body_end.min(padded.len())];
    let mut pos = body;
    let mut bb = 0u64;
    let mut bc = 0u32;
    let refill = |pos: &mut usize, bb: &mut u64, bc: &mut u32| {
        while *bc < 56 && *pos < raw.len() {
            *bb |= (raw[*pos] as u64) << *bc;
            *pos += 1;
            *bc += 8;
        }
    };
    refill(&mut pos, &mut bb, &mut bc);
    if bc < 3 {
        return false;
    }
    bb >>= 3;
    bc -= 3;
    let mut out_len = 0usize;
    for _ in 0..16 {
        refill(&mut pos, &mut bb, &mut bc);
        if bc < 7 {
            return false;
        }
        let r7 = ((bb & 0x7f) as u8).reverse_bits() >> 1;
        let sym = if r7 <= 0b001_0111 {
            bb >>= 7;
            bc -= 7;
            256 + r7 as usize
        } else {
            if bc < 8 {
                return false;
            }
            let r8 = ((bb & 0xff) as u8).reverse_bits();
            if r8 >= 0b0011_0000 && r8 <= 0b1011_1111 {
                bb >>= 8;
                bc -= 8;
                (r8 - 0b0011_0000) as usize
            } else if r8 >= 0b1100_0000 && r8 <= 0b1100_0111 {
                bb >>= 8;
                bc -= 8;
                280 + (r8 - 0b1100_0000) as usize
            } else {
                if bc < 9 {
                    return false;
                }
                let r9 = ((bb & 0x1ff) as u16).reverse_bits() >> 7;
                bb >>= 9;
                bc -= 9;
                144 + (r9 - 0b1_1001_0000) as usize
            }
        };
        if sym < 256 {
            out_len += 1;
        } else if sym == 256 {
            return true;
        } else if sym <= 285 {
            let li = sym - 257;
            let lex = LEN_EXTRA[li] as u32;
            refill(&mut pos, &mut bb, &mut bc);
            if bc < lex + 5 {
                return false;
            }
            let lval = LEN_BASE[li] as usize + (bb & ((1u64 << lex) - 1)) as usize;
            bb >>= lex;
            bc -= lex;
            let dsym = (((bb & 0x1f) as u8).reverse_bits() >> 3) as usize;
            bb >>= 5;
            bc -= 5;
            if dsym >= 30 {
                return false;
            }
            let dex = DIST_EXTRA[dsym] as u32;
            refill(&mut pos, &mut bb, &mut bc);
            if bc < dex {
                return false;
            }
            let dist = DIST_BASE[dsym] as usize + (bb & ((1u64 << dex) - 1)) as usize;
            bb >>= dex;
            bc -= dex;
            if dist == 0 || dist > out_len {
                return false;
            }
            out_len += lval;
        } else {
            return false;
        }
    }
    true
}

#[inline(always)]
/// W3's strict check of the dynamic header at byte `body`, for a block that may be a member's last.
/// `header_ok` refuses one, as its own finder must. A small member is one such block, and a member
/// that isn't seen costs a search of the rest of the file for every member before it.
fn dynamic_header_ok(dec: &mut Decoder, padded: &[u8], body: usize) -> bool {
    if padded[body] & 1 == 0 {
        return dec.header_ok(padded, body as u64 * 8);
    }
    // The longest header is 17 + 19 * 3 + 316 * 14 bits, and the decoder reads 8 bytes at a time
    let mut head = [0u8; 640];
    let n = head.len().min(padded.len() - body);
    head[..n].copy_from_slice(&padded[body..body + n]);
    head[0] &= !1;
    dec.header_ok(&head, 0)
}

fn valid_member_body_start(dec: &mut Decoder, padded: &[u8], body: usize, data_len: usize) -> bool {
    if body >= data_len.saturating_sub(8) || body >= padded.len() {
        return false;
    }
    let b0 = padded[body];
    let btype = (b0 >> 1) & 3;
    match btype {
        0 => {
            if body + 5 > data_len.saturating_sub(8) {
                return false;
            }
            let len = u16::from_le_bytes([padded[body + 1], padded[body + 2]]);
            let nlen = u16::from_le_bytes([padded[body + 3], padded[body + 4]]);
            (len ^ nlen) == 0xffff
        }
        1 => fixed_huff_prefix_ok(padded, body, data_len),
        2 => {
            let bp = body as u64 * 8;
            if body + 8 > padded.len() {
                return false;
            }
            let w = u64::from_le_bytes(padded[body..body + 8].try_into().unwrap());
            if ((w >> 3) & 31) > 29 || ((w >> 8) & 31) > 29 {
                return false;
            }
            precode_complete(padded, bp) && dynamic_header_ok(dec, padded, body)
        }
        _ => false,
    }
}

/// Safe 8-byte SWAR scan for `0x1f 0x8b 0x08` gzip member candidate headers inside `[start, end)`.
/// Supports early cutoff via `found_min` when parallelizing across windows.
pub fn scan_member_header_range(
    dec: &mut Decoder,
    padded: &[u8],
    data_len: usize,
    start: usize,
    end: usize,
    found_min: Option<&AtomicUsize>,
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
        if let Some(m) = found_min {
            if i >= m.load(Ordering::Relaxed) {
                return None;
            }
        }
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
                    if cand < hi && raw[cand] == 0x1f && raw[cand + 1] == 0x8b && raw[cand + 2] == 0x08 {
                        if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                            if valid_member_body_start(dec, padded, next_body, data_len) {
                                if let Some(m) = found_min {
                                    m.fetch_min(cand, Ordering::Relaxed);
                                }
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
        if let Some(m) = found_min {
            if i >= m.load(Ordering::Relaxed) {
                return None;
            }
        }
        let w = u64::from_le_bytes(raw[i..i + 8].try_into().unwrap());
        let x = w ^ MAGIC_LO;
        let mut hit = x.wrapping_sub(LO_BITS) & !x & HI_BITS;
        while hit != 0 {
            let off = (hit.trailing_zeros() / 8) as usize;
            let cand = i + off;
            if cand < hi && raw[cand] == 0x1f && raw[cand + 1] == 0x8b && raw[cand + 2] == 0x08 {
                if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                    if valid_member_body_start(dec, padded, next_body, data_len) {
                        if let Some(m) = found_min {
                            m.fetch_min(cand, Ordering::Relaxed);
                        }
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
                if valid_member_body_start(dec, padded, next_body, data_len) {
                    if let Some(m) = found_min {
                        m.fetch_min(i, Ordering::Relaxed);
                    }
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Parallel window-scoped `1f 8b 08` scan with `AtomicUsize::fetch_min` early exit.
pub fn scan_next_member_header_parallel(
    padded: &[u8],
    data_len: usize,
    start: usize,
    end: usize,
    threads: usize,
) -> Option<usize> {
    let hi = end.min(data_len.saturating_sub(18));
    if start >= hi {
        return None;
    }
    let span = hi - start;
    // Only parallelize when span is large enough to amortize scope overhead.
    let eff_t = threads.max(1).min((span + 262_144 - 1) / 262_144);
    if eff_t <= 1 {
        let mut dec = Decoder::default();
        return scan_member_header_range(&mut dec, padded, data_len, start, hi, None);
    }
    let found_min = AtomicUsize::new(usize::MAX);
    let stripe = 262_144usize;
    let n_stripes = (span + stripe - 1) / stripe;
    let next_s = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..eff_t.saturating_sub(1) {
            sc.spawn(|| {
                let mut dec = Decoder::default();
                loop {
                    let s_idx = next_s.fetch_add(1, Ordering::Relaxed);
                    if s_idx >= n_stripes {
                        break;
                    }
                    let lo = start + s_idx * stripe;
                    if lo >= found_min.load(Ordering::Relaxed) {
                        break;
                    }
                    let s_hi = (lo + stripe).min(hi);
                    let _ = scan_member_header_range(
                        &mut dec,
                        padded,
                        data_len,
                        lo,
                        s_hi,
                        Some(&found_min),
                    );
                }
            });
        }
        let mut dec = Decoder::default();
        loop {
            let s_idx = next_s.fetch_add(1, Ordering::Relaxed);
            if s_idx >= n_stripes {
                break;
            }
            let lo = start + s_idx * stripe;
            if lo >= found_min.load(Ordering::Relaxed) {
                break;
            }
            let s_hi = (lo + stripe).min(hi);
            let _ = scan_member_header_range(
                &mut dec,
                padded,
                data_len,
                lo,
                s_hi,
                Some(&found_min),
            );
        }
    });
    let res = found_min.into_inner();
    if res == usize::MAX {
        None
    } else {
        Some(res)
    }
}

/// Validate a stored-block chain starting at `start_bp` strictly inside `body_end`.
#[inline]
fn valid_stored_chain(inp: &[u8], start_bp: u64, body_end: usize, min_chain: usize) -> bool {
    let mut bp = start_bp;
    let mut chained = 0usize;
    while chained < min_chain {
        let p = (bp / 8) as usize;
        let shift = (bp % 8) as u32;
        if p >= body_end {
            return false;
        }
        let b0 = inp[p];
        let b1 = if p + 1 < body_end { inp[p + 1] } else { 0 };
        let hdr = (((b1 as u16) << 8) | b0 as u16) >> shift;
        let bfinal = hdr & 1;
        let btype = (hdr >> 1) & 3;
        if btype != 0 {
            return chained >= 2 && btype <= 2;
        }
        let align_p = ((bp + 3 + 7) / 8) as usize;
        if align_p + 4 > body_end {
            return false;
        }
        let len = u16::from_le_bytes([inp[align_p], inp[align_p + 1]]);
        let nlen = u16::from_le_bytes([inp[align_p + 2], inp[align_p + 3]]);
        if (len ^ nlen) != 0xffff {
            return false;
        }
        let next_p = align_p + 4 + len as usize;
        if next_p > body_end {
            return false;
        }
        chained += 1;
        if bfinal == 1 {
            return next_p == body_end;
        }
        bp = next_p as u64 * 8;
    }
    true
}

#[inline(always)]
fn check_stored_candidate(
    inp: &[u8],
    q: usize,
    from: u64,
    to: u64,
    body_end: usize,
) -> Option<u64> {
    let lo = u16::from_le_bytes([inp[q], inp[q + 1]]);
    let hi = u16::from_le_bytes([inp[q + 2], inp[q + 3]]);
    if (lo ^ hi) != 0xffff {
        return None;
    }
    let aligned_bp = (q as u64 - 1) * 8;
    if aligned_bp >= from
        && aligned_bp < to
        && (inp[q - 1] == 0 || inp[q - 1] == 1)
        && valid_stored_chain(inp, aligned_bp, body_end, 2)
    {
        return Some(aligned_bp);
    }
    let bp_lo = ((q as u64).saturating_sub(1) * 8).saturating_sub(2);
    let bp_hi = (q as u64 - 1) * 8 + 5;
    for bp in bp_lo.max(from)..=bp_hi.min(to - 1) {
        if bp == aligned_bp {
            continue;
        }
        let p = (bp / 8) as usize;
        if p + 1 >= body_end || p + 1 >= inp.len() {
            continue;
        }
        let shift = (bp % 8) as u32;
        let b0 = inp[p];
        let b1 = inp[p + 1];
        let hdr = (((b1 as u16) << 8) | b0 as u16) >> shift;
        let pad_bits = (q as u64 * 8) - bp;
        let pad_mask = (1u16 << pad_bits) - 1;
        if (hdr & pad_mask) == 0 && valid_stored_chain(inp, bp, body_end, 2) {
            return Some(bp);
        }
    }
    None
}

/// W6-M4: Exact 5-byte-per-`u64` SWAR stored-block detector (`LEN == !NLEN`),
/// bit-exact with `repaired_finder::find_stored_block_bounded`.
pub fn find_stored_block_swar(inp: &[u8], from: u64, to: u64, body_end: usize) -> Option<u64> {
    if from >= to {
        return None;
    }
    let min_align = ((from + 3 + 7) / 8) as usize;
    let max_align = ((to - 1 + 3 + 7) / 8) as usize;
    let mut q = min_align.max(1);
    let end_q = max_align.min(body_end.saturating_sub(4));
    let limit = body_end.min(inp.len());

    const LO_BITS: u64 = 0x0101_0101_0101_0101;
    const HI_BITS: u64 = 0x8080_8080_8080_8080;
    const PAIR_MASK: u64 = 0x0000_0080_8080_8080;

    while q + 8 <= limit && q + 4 <= end_q {
        let v = u64::from_le_bytes(inp[q..q + 8].try_into().unwrap());
        let y = !(v ^ (v >> 16));
        let z = y.wrapping_sub(LO_BITS) & !y & HI_BITS;
        let mut pair = (z & (z >> 8)) & PAIR_MASK;
        while pair != 0 {
            let lane = (pair.trailing_zeros() / 8) as usize;
            let cand_q = q + lane;
            if cand_q <= end_q {
                if let Some(bp) = check_stored_candidate(inp, cand_q, from, to, body_end) {
                    return Some(bp);
                }
            }
            pair &= pair - 1;
        }
        q += 5;
    }
    while q <= end_q {
        if q + 4 > limit {
            break;
        }
        if let Some(bp) = check_stored_candidate(inp, q, from, to, body_end) {
            return Some(bp);
        }
        q += 1;
    }
    None
}

/// W6-M4: Bounded-budget dynamic + 5-byte/u64 SWAR stored-block finder.
pub fn find_block_swar(
    lut: &Lut16Nibble,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
    cfg: FinderConfig,
) -> Option<u64> {
    if from >= to {
        return None;
    }
    let budget_bits = (cfg.dyn_budget_bytes as u64).saturating_mul(8);
    let probe_bits = (cfg.stored_probe_bytes as u64).saturating_mul(8);

    let mid = from.saturating_add(budget_bits).min(to);
    if budget_bits > 0 {
        if let Some(bp) = lut_find_block_nibble(lut, dec, inp, from, mid) {
            return Some(bp);
        }
    }

    let probe_end = from.saturating_add(probe_bits).min(to);
    if let Some(bp) = find_stored_block_swar(inp, from, probe_end, body_end) {
        return Some(bp);
    }

    if mid < to {
        if let Some(bp) = lut_find_block_nibble(lut, dec, inp, mid, to) {
            return Some(bp);
        }
        if probe_end < to {
            return find_stored_block_swar(inp, probe_end, to, body_end);
        }
    }
    None
}

/// Parallel W6-M4 chunk discovery (standalone, used by non-fused and `ExtendPlan` paths).
pub fn find_chunks_swar(
    padded: &[u8],
    body: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    cfg: FinderConfig,
) -> ChunkPlan {
    find_chunks_swar_after(
        padded,
        body,
        body.saturating_add(8),
        data_len,
        chunk_bytes,
        threads,
        cfg,
    )
}

pub fn find_chunks_swar_after(
    padded: &[u8],
    body: usize,
    skip_cand_upto: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    cfg: FinderConfig,
) -> ChunkPlan {
    let body_end = data_len.saturating_sub(8);
    if body_end <= body || chunk_bytes == 0 || data_len > padded.len() {
        return ChunkPlan {
            starts: vec![body as u64 * 8, u64::MAX],
            provisional_body_end: body_end,
            bounded_by_candidate: false,
            next_header_candidate: None,
        };
    }

    let mut dec0 = Decoder::default();
    let mut provisional_body_end = body_end;
    let mut bounded_by_candidate = false;
    let mut next_header_candidate = None;

    if cfg.member_aware {
        let first_scan_from = body.saturating_add(8).max(skip_cand_upto);
        let first_scan_end = body.saturating_add(8).saturating_add(chunk_bytes).min(data_len);
        if first_scan_from < first_scan_end {
            if let Some(cand) = scan_member_header_range(
                &mut dec0,
                padded,
                data_len,
                first_scan_from,
                first_scan_end,
                None,
            ) {
                provisional_body_end = cand.saturating_sub(8);
                bounded_by_candidate = true;
                next_header_candidate = Some(cand);
            }
        }
    }

    let effective_end = provisional_body_end;
    if effective_end <= body || effective_end - body <= chunk_bytes {
        return ChunkPlan {
            starts: vec![body as u64 * 8, u64::MAX],
            provisional_body_end: effective_end,
            bounded_by_candidate,
            next_header_candidate,
        };
    }

    let mut final_end = effective_end;
    if cfg.member_aware && !bounded_by_candidate {
        let scan_from = body.saturating_add(chunk_bytes).max(skip_cand_upto);
        if scan_from < data_len {
            let cand_opt = if threads > 1 {
                scan_next_member_header_parallel(padded, data_len, scan_from, data_len, threads)
            } else {
                scan_member_header_range(&mut dec0, padded, data_len, scan_from, data_len, None)
            };
            if let Some(cand) = cand_opt {
                provisional_body_end = cand.saturating_sub(8);
                final_end = provisional_body_end;
                bounded_by_candidate = true;
                next_header_candidate = Some(cand);
            }
        }
    }

    let n_eff = ((final_end.saturating_sub(body)) + chunk_bytes - 1) / chunk_bytes;
    if n_eff <= 1 {
        return ChunkPlan {
            starts: vec![body as u64 * 8, u64::MAX],
            provisional_body_end: final_end,
            bounded_by_candidate,
            next_header_candidate,
        };
    }

    let lut = global_lut16_nib();
    let raw = &padded[..data_len];
    if threads <= 1 {
        let mut s = vec![body as u64 * 8];
        for k in 1..n_eff {
            let from = (body + k * chunk_bytes) as u64 * 8;
            let to = ((body + (k + 1) * chunk_bytes).min(final_end)) as u64 * 8;
            if let Some(bp) = find_block_swar(lut, &mut dec0, raw, from, to, final_end, cfg) {
                s.push(bp);
            }
        }
        s.push(u64::MAX);
        return ChunkPlan {
            starts: s,
            provisional_body_end: final_end,
            bounded_by_candidate,
            next_header_candidate,
        };
    }

    let mut found: Vec<Option<u64>> = vec![None; n_eff];
    found[0] = Some(body as u64 * 8);
    let slots: Vec<std::sync::Mutex<&mut Option<u64>>> =
        found.iter_mut().map(std::sync::Mutex::new).collect();
    let next = AtomicUsize::new(1);
    std::thread::scope(|sc| {
        for _ in 0..threads.min(n_eff - 1) {
            sc.spawn(|| {
                let mut dec = Decoder::default();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n_eff {
                        break;
                    }
                    let from = (body + k * chunk_bytes) as u64 * 8;
                    let to = ((body + (k + 1) * chunk_bytes).min(final_end)) as u64 * 8;
                    **slots[k].lock().unwrap() =
                        find_block_swar(lut, &mut dec, raw, from, to, final_end, cfg);
                }
            });
        }
    });
    drop(slots);
    let mut s: Vec<u64> = found.into_iter().flatten().collect();
    s.push(u64::MAX);
    ChunkPlan {
        starts: s,
        provisional_body_end: final_end,
        bounded_by_candidate,
        next_header_candidate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use upigz_w5_candidate::repairs::repaired_finder::find_stored_block_bounded;

    #[test]
    fn swar_stored_matches_scalar_exact() {
        // Build mixed synthetic buffers with stored chains, borrow edge cases (0x01, 0x00),
        // bit-shifted stored blocks, and false LEN == !NLEN pairs.
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next_u8 = || -> u8 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed & 0xff) as u8
        };

        for trial in 0..16 {
            let mut buf = vec![0u8; 4096];
            for b in &mut buf {
                *b = next_u8();
            }
            // Inject borrow edge cases `0x00, 0x01, 0xff, 0xfe`.
            buf[10] = 0x00;
            buf[11] = 0x01;
            buf[12] = 0xff;
            buf[13] = 0xfe;

            if trial % 2 == 0 {
                // Inject a valid 3-block stored chain at various offsets mod 5.
                let base = 200 + trial * 17;
                let mut p = base;
                for bi in 0..3 {
                    let bfinal = if bi == 2 { 1u8 } else { 0u8 };
                    let len = 30u16;
                    let nlen = !len;
                    buf[p] = bfinal;
                    buf[p + 1..p + 3].copy_from_slice(&len.to_le_bytes());
                    buf[p + 3..p + 5].copy_from_slice(&nlen.to_le_bytes());
                    p += 5 + len as usize;
                }
                let body_end = if trial % 4 == 0 { p } else { buf.len() };
                for from_off in [0usize, 1, 2, 3, 4, base.saturating_sub(1), base, base + 1] {
                    let from = (from_off as u64) * 8 + (trial as u64 % 8);
                    let to = (body_end as u64) * 8;
                    if from < to {
                        let a = find_stored_block_bounded(&buf, from, to, body_end);
                        let b = find_stored_block_swar(&buf, from, to, body_end);
                        assert_eq!(a, b, "mismatch trial={trial} from_off={from_off}");
                    }
                }
            } else {
                // Pure random / borrow edge cases.
                let a = find_stored_block_bounded(&buf, 0, (buf.len() as u64) * 8, buf.len());
                let b = find_stored_block_swar(&buf, 0, (buf.len() as u64) * 8, buf.len());
                assert_eq!(a, b, "mismatch random trial={trial}");
            }
        }
    }

    /// A member of one dynamic block, its last, is found. If it weren't, each member of a file of
    /// small ones would search the rest of the file.
    #[test]
    fn a_member_of_one_block_is_found() {
        let text: Vec<u8> = (0..20_000u32).flat_map(|i| format!("{} ", i * i % 977).into_bytes()).collect();
        let body = miniz_oxide::deflate::compress_to_vec(&text, 6);
        assert_eq!(body[0] & 7, 0b101, "not one dynamic block");
        for before in [0usize, 5, 1000] {
            let mut gz = vec![0x55u8; before];
            gz.extend([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
            gz.extend(&body);
            gz.extend([0; 8]);
            let n = gz.len();
            gz.extend([0; 64]);
            assert_eq!(scan_member_header_range(&mut Decoder::default(), &gz, n, 0, n, None), Some(before));
            gz[before + 10 + 3] ^= 0xff; // (its code lengths no longer fit together)
            assert_eq!(scan_member_header_range(&mut Decoder::default(), &gz, n, 0, n, None), None);
        }
    }
}
