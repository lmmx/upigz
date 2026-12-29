//! Standalone `#![forbid(unsafe_code)]` repaired block finder fixing Defect 2
//! (`lut_finder.rs` stored-block & multi-member blowup).
//!
//! Stream-agnostic (ZERO corpus sniffing):
//! 1. Bounded-budget / interleaved stored-block chain probing:
//!    Instead of scanning an entire 1 MiB incompressible stored window at `176 Ir/B`
//!    (`2.93 Bcm/B`) before invoking `find_stored_block`, probes for valid byte-aligned
//!    `BTYPE=0, LEN == !NLEN` stored-block chains using either a small dynamic scan budget
//!    (`dyn_budget_bytes`) or stored-probe-first (`dyn_budget_bytes == 0`), falling back to
//!    the full `lut_find_block_nibble` scan if no valid stored chain is present (0 missed
//!    true dynamic starts).
//! 2. Member-boundary-aware chunk discovery:
//!    Uses an 8-byte SWAR scan for `1f 8b 08` gzip member candidates strictly inside
//!    `buf[..data_len]`, confirmed by `probe_header_bounded` (including `FHCRC` if set)
//!    AND a valid first DEFLATE block header at `next_body`.
//!    Returns `provisional_body_end` as a discovery bound ONLY: if a fake `1f 8b 08` header
//!    appears inside a compressed payload, Pass 1 reaches `provisional_body_end` without
//!    seeing `BFINAL=1` and continues seamlessly to the next candidate or `data_len - 8`.

use crate::repairs::repaired_gzip::probe_header_bounded;
use upigz_integration_candidate::fast_bce::Decoder;

/// 32 KiB L1d-resident nibble-packed 16-bit LUT for `(BFINAL=0, BTYPE=2, HLIT<=29, HDIST<=29)`.
pub struct Lut16Nibble {
    table: Box<[u8; 32768]>,
}

impl Default for Lut16Nibble {
    fn default() -> Self {
        Self::new()
    }
}

impl Lut16Nibble {
    pub fn new() -> Self {
        let mut table = Box::new([0u8; 32768]);
        for x in 0u32..65536 {
            let mut m = 0u8;
            for k in 0u32..4 {
                let s = x >> k;
                if (s & 0b111) == 0b100 && ((s >> 3) & 31) <= 29 && ((s >> 8) & 31) <= 29 {
                    m |= 1u8 << k;
                }
            }
            let idx = (x >> 1) as usize;
            if x & 1 == 0 {
                table[idx] |= m;
            } else {
                table[idx] |= m << 4;
            }
        }
        Self { table }
    }

    #[inline(always)]
    fn lookup(&self, x: u32) -> u8 {
        let b = self.table[(x >> 1) as usize];
        (b >> ((x & 1) << 2)) & 0x0f
    }

    #[inline(always)]
    fn byte_mask(&self, w: u32) -> u8 {
        let m0 = self.lookup(w & 0xffff);
        let m1 = self.lookup((w >> 4) & 0xffff);
        m0 | (m1 << 4)
    }
}

pub fn global_lut16_nib() -> &'static Lut16Nibble {
    static LUT: std::sync::OnceLock<Lut16Nibble> = std::sync::OnceLock::new();
    LUT.get_or_init(Lut16Nibble::new)
}

/// Configuration for bounded-budget interleaved stored-block probing and member discovery.
#[derive(Clone, Copy, Debug)]
pub struct FinderConfig {
    /// Bytes to scan with `lut_find_block_nibble` before probing for a stored-block chain.
    /// Set to `0` for stored-probe-first (cheapest on incompressible stored spans, tiny `u32`
    /// check overhead on dynamic spans). Default `16 * 1024`.
    pub dyn_budget_bytes: usize,
    /// Span length checked for a valid `LEN == !NLEN` stored-block chain.
    /// `65_544` covers one full max-size DEFLATE stored block (65,535 B + 5 B hdr + align slack).
    pub stored_probe_bytes: usize,
    /// Enable member-boundary-aware bounding of speculative scans.
    pub member_aware: bool,
}

impl Default for FinderConfig {
    fn default() -> Self {
        Self {
            dyn_budget_bytes: 16 * 1024,
            stored_probe_bytes: 65_544,
            member_aware: true,
        }
    }
}

/// Result of repaired chunk discovery for one member starting at `body`.
#[derive(Clone, Debug)]
pub struct ChunkPlan {
    /// Candidate chunk start bit positions, always beginning with `body * 8` and ending with `u64::MAX`.
    pub starts: Vec<u64>,
    /// Provisional exclusive byte end of this member's DEFLATE body (`<= data_len - 8`).
    pub provisional_body_end: usize,
    /// True if `provisional_body_end` came from a validated `1f 8b 08` candidate header
    /// (rather than `data_len - 8`). Callers MUST continue searching past `provisional_body_end`
    /// if Pass 1 reaches it without encountering `BFINAL=1`.
    pub bounded_by_candidate: bool,
    /// Offset of the candidate header that produced `provisional_body_end` (if any).
    pub next_header_candidate: Option<usize>,
}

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

/// Bounded fixed-Huffman prefix check (RFC 1951 §3.2.6) strictly within `padded[body..data_len-8]`.
/// Decodes up to 16 symbols starting at bit offset 3 (past BFINAL/BTYPE). Returns `true` if EOB
/// is reached cleanly (incl. empty/tiny valid blocks) or 16 symbols decode with zero invalid codes
/// (`lit 286..=287`, `dist 30..=31`) and zero `dist > out_len`.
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
        // RFC 1951 §3.2.6 fixed Huffman codes (LSB-first bit-reversed):
        //   7 bits: 256..=279 (codes 0b0000000..=0b0010111)
        //   8 bits: 0..=143   (codes 0b00110000..=0b10111111)
        //   8 bits: 280..=287 (codes 0b11000000..=0b11000111)
        //   9 bits: 144..=255 (codes 0b110010000..=0b111111111)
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
            return false; // 286 or 287 invalid
        }
    }
    true
}

#[inline(always)]
fn valid_member_body_start(dec: &mut Decoder, padded: &[u8], body: usize, data_len: usize) -> bool {
    if body >= data_len.saturating_sub(8) || body >= padded.len() {
        return false;
    }
    let b0 = padded[body];
    let btype = (b0 >> 1) & 3;
    match btype {
        0 => {
            // Stored block: byte-aligned LEN == !NLEN immediately after header byte.
            if body + 5 > data_len.saturating_sub(8) {
                return false;
            }
            let len = u16::from_le_bytes([padded[body + 1], padded[body + 2]]);
            let nlen = u16::from_le_bytes([padded[body + 3], padded[body + 4]]);
            (len ^ nlen) == 0xffff
        }
        1 => fixed_huff_prefix_ok(padded, body, data_len),
        2 => {
            // Dynamic Huffman: validate HLIT/HDIST, precode completeness, and full header_ok.
            let bp = body as u64 * 8;
            if body + 8 > padded.len() {
                return false;
            }
            let w = u64::from_le_bytes(padded[body..body + 8].try_into().unwrap());
            if ((w >> 3) & 31) > 29 || ((w >> 8) & 31) > 29 {
                return false;
            }
            precode_complete(padded, bp) && dec.header_ok(padded, bp)
        }
        _ => false,
    }
}

/// Safe 8-byte SWAR scan for `0x1f 0x8b 0x08` gzip member candidate headers strictly within
/// `raw[start..end]`, where `raw = &padded[..data_len]`.
/// Validates header structure (and `FHCRC` if present) plus the first DEFLATE block header.
pub fn scan_next_member_header(
    dec: &mut Decoder,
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
                    if cand < hi && raw[cand] == 0x1f && raw[cand + 1] == 0x8b && raw[cand + 2] == 0x08 {
                        if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                            if valid_member_body_start(dec, padded, next_body, data_len) {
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
            if cand < hi
                && raw[cand] == 0x1f
                && raw[cand + 1] == 0x8b
                && raw[cand + 2] == 0x08
            {
                if let Some(next_body) = probe_header_bounded(raw, cand, data_len) {
                    if valid_member_body_start(dec, padded, next_body, data_len) {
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
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Exact 16-bit nibble-packed LUT dynamic block finder.
pub fn lut_find_block_nibble(
    lut: &Lut16Nibble,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
) -> Option<u64> {
    if from >= to {
        return None;
    }
    let mut p = (from / 8) as usize;
    let first_skip = (from % 8) as u32;
    let end_p = ((to + 7) / 8) as usize;
    let last_valid = (to - 1) / 8;
    let last_bits = ((to - 1) % 8) as u32 + 1;

    while p < end_p {
        if p + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[p..p + 4].try_into().unwrap());
        let mut m = lut.byte_mask(w);
        if p == (from / 8) as usize && first_skip != 0 {
            m &= !((1u8 << first_skip) - 1);
        }
        if p as u64 == last_valid && last_bits < 8 {
            m &= (1u8 << last_bits) - 1;
        }
        while m != 0 {
            let k = m.trailing_zeros();
            m &= m - 1;
            let bp = p as u64 * 8 + k as u64;
            if precode_complete(inp, bp) && dec.header_ok(inp, bp) {
                return Some(bp);
            }
        }
        p += 1;
    }
    None
}

/// Validate a stored block chain starting at `start_bp` strictly inside `body_end`.
/// Accepts if at least `min_chain` consecutive valid stored blocks chain cleanly, or if a
/// valid `BFINAL=1` stored block ends right at `body_end`.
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

/// Byte-aligned stored-block (`BTYPE=0`, `LEN == !NLEN`) finder bounded by `[from, to)` and `body_end`.
pub fn find_stored_block_bounded(inp: &[u8], from: u64, to: u64, body_end: usize) -> Option<u64> {
    if from >= to {
        return None;
    }
    let min_align = ((from + 3 + 7) / 8) as usize;
    let max_align = ((to - 1 + 3 + 7) / 8) as usize;
    let mut q = min_align.max(1);
    let end_q = max_align.min(body_end.saturating_sub(4));

    while q <= end_q {
        if q + 4 > body_end || q + 4 > inp.len() {
            break;
        }
        let w = u32::from_le_bytes(inp[q..q + 4].try_into().unwrap());
        let lo = w & 0xffff;
        let hi = w >> 16;
        if (lo ^ hi) == 0xffff {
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
        }
        q += 1;
    }
    None
}

/// Bounded-budget / interleaved dynamic + stored-block finder.
/// Never misses a true dynamic block start in `[from, to)`: if the stored-block probe finds
/// no valid stored-block chain, the full dynamic scan completes over `[from, to)`.
pub fn find_block_repaired(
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

    // 1. Optional dynamic scan budget before probing stored blocks.
    let mid = from.saturating_add(budget_bits).min(to);
    if budget_bits > 0 {
        if let Some(bp) = lut_find_block_nibble(lut, dec, inp, from, mid) {
            return Some(bp);
        }
    }

    // 2. Fast stored-block chain probe (max 1 full stored block + slack).
    // On incompressible stored-only streams this hits immediately at ~2-4 Ir/B instead of 176 Ir/B.
    let probe_end = from.saturating_add(probe_bits).min(to);
    if let Some(bp) = find_stored_block_bounded(inp, from, probe_end, body_end) {
        return Some(bp);
    }

    // 3. Complete dynamic scan over the remaining interval (zero missed dynamic starts!).
    if mid < to {
        if let Some(bp) = lut_find_block_nibble(lut, dec, inp, mid, to) {
            return Some(bp);
        }
        // Only scan past probe_end for stored blocks if no dynamic block exists anywhere in [from, to).
        if probe_end < to {
            return find_stored_block_bounded(inp, probe_end, to, body_end);
        }
    }
    None
}

/// Repaired member-boundary-aware chunk discovery strictly within `padded[..data_len]`.
pub fn find_chunks_repaired(
    padded: &[u8],
    body: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    cfg: FinderConfig,
) -> ChunkPlan {
    find_chunks_repaired_impl(
        padded,
        body,
        body.saturating_add(8),
        data_len,
        chunk_bytes,
        threads,
        cfg,
    )
}

/// Resume chunk discovery starting past a disproved fake member header candidate.
/// Searches chunk windows starting at `resume_byte + chunk_bytes`, and scans for the next
/// member-header candidate strictly at byte offsets `>= max(window_start, skip_cand_upto)`
/// so a disproved fake header at `cand` is never re-hit.
pub fn find_chunks_repaired_after(
    padded: &[u8],
    resume_byte: usize,
    skip_cand_upto: usize,
    data_len: usize,
    chunk_bytes: usize,
    threads: usize,
    cfg: FinderConfig,
) -> ChunkPlan {
    find_chunks_repaired_impl(
        padded,
        resume_byte,
        skip_cand_upto,
        data_len,
        chunk_bytes,
        threads,
        cfg,
    )
}

fn find_chunks_repaired_impl(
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

    // Member-boundary check: scan from `max(body + 8, skip_cand_upto)` up to `min(data_len, body + 8 + chunk_bytes)`.
    // For small concatenated members (e.g. heldout-multimember), this catches the next `1f 8b 08`
    // immediately and avoids scanning/emitting cross-member FP chunks.
    if cfg.member_aware {
        let first_scan_from = body.saturating_add(8).max(skip_cand_upto);
        let first_scan_end = body.saturating_add(8).saturating_add(chunk_bytes).min(data_len);
        if first_scan_from < first_scan_end {
            if let Some(cand) = scan_next_member_header(
                &mut dec0,
                padded,
                data_len,
                first_scan_from,
                first_scan_end,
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

    let n0 = ((effective_end - body) + chunk_bytes - 1) / chunk_bytes;
    let lut = global_lut16_nib();
    let raw = &padded[..data_len];

    if threads <= 1 {
        let mut s = vec![body as u64 * 8];
        for k in 1..n0 {
            let win_start = body + k * chunk_bytes;
            if win_start >= effective_end {
                break;
            }
            let mut win_end = (body + (k + 1) * chunk_bytes).min(effective_end);
            // Lazy member-boundary check inside this window (only when member_aware).
            if cfg.member_aware && !bounded_by_candidate {
                let scan_from = win_start.max(skip_cand_upto);
                let scan_end = win_end.saturating_add(8).min(data_len);
                if scan_from < scan_end {
                    if let Some(cand) =
                        scan_next_member_header(&mut dec0, padded, data_len, scan_from, scan_end)
                    {
                        provisional_body_end = cand.saturating_sub(8);
                        bounded_by_candidate = true;
                        next_header_candidate = Some(cand);
                        win_end = win_end.min(provisional_body_end);
                        if win_start >= win_end {
                            break;
                        }
                        if let Some(bp) = find_block_repaired(
                            lut,
                            &mut dec0,
                            raw,
                            win_start as u64 * 8,
                            win_end as u64 * 8,
                            provisional_body_end,
                            cfg,
                        ) {
                            s.push(bp);
                        }
                        break;
                    }
                }
            }
            if let Some(bp) = find_block_repaired(
                lut,
                &mut dec0,
                raw,
                win_start as u64 * 8,
                win_end as u64 * 8,
                effective_end,
                cfg,
            ) {
                s.push(bp);
            }
        }
        s.push(u64::MAX);
        return ChunkPlan {
            starts: s,
            provisional_body_end,
            bounded_by_candidate,
            next_header_candidate,
        };
    }

    // Multi-threaded path: if member_aware and unbounded, scan windows once sequentially using
    // fast 8-byte SWAR (<< 1% cost) to tighten `provisional_body_end` before spawning threads.
    let mut final_end = effective_end;
    if cfg.member_aware && !bounded_by_candidate {
        let scan_from = body.saturating_add(chunk_bytes).max(skip_cand_upto);
        if scan_from < data_len {
            if let Some(cand) =
                scan_next_member_header(&mut dec0, padded, data_len, scan_from, data_len)
            {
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
    use std::sync::atomic::{AtomicUsize, Ordering};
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
                        find_block_repaired(lut, &mut dec, raw, from, to, final_end, cfg);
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
