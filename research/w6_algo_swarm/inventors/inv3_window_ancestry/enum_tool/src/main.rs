#![forbid(unsafe_code)]
//! Exact calibration enumerator and semantic equivalence verifier for Inventor 3:
//!   Mechanism 1: GhostU8 (Homomorphic In-Band u8 Symbolic Alphabet Compression,
//!                         with mid-block rewind-point collapse + block-boundary checks)
//!   Mechanism 2: TailPhi (Zero-Ring Pass 1 + Tail-Seeded RingLinear + Backward-Scanned
//!                         Max-Heap Block-Coalesced Deduplicated Ancestor Trace)
//!
//! Strictly operates on the 5 calibration corpora only. Zero external dependencies.

use std::collections::{BinaryHeap, HashSet};
use std::env;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const MAX_LIT_RUN: u32 = 510;
const LIT_ONLY_TAG: u32 = 511 << 23;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

#[derive(Clone, Copy, Default)]
struct Mask256([u64; 4]);

impl Mask256 {
    #[inline]
    fn set(&mut self, b: u8) {
        self.0[(b >> 6) as usize] |= 1u64 << (b & 63);
    }
    #[inline]
    fn clear(&mut self, b: u8) {
        self.0[(b >> 6) as usize] &= !(1u64 << (b & 63));
    }
    #[inline]
    fn contains(&self, b: u8) -> bool {
        (self.0[(b >> 6) as usize] >> (b & 63)) & 1 != 0
    }
    #[inline]
    fn intersects(&self, other: &Mask256) -> bool {
        ((self.0[0] & other.0[0])
            | (self.0[1] & other.0[1])
            | (self.0[2] & other.0[2])
            | (self.0[3] & other.0[3]))
            != 0
    }
    #[inline]
    fn count(&self) -> usize {
        (self.0[0].count_ones()
            + self.0[1].count_ones()
            + self.0[2].count_ones()
            + self.0[3].count_ones()) as usize
    }
    #[inline]
    fn free_bytes_prefer_hi(&self) -> Vec<u8> {
        // Prefer 0x80..=0xFF first (for bit-7 guarded SIMD), then 0x00..=0x7F
        let mut out = Vec::with_capacity(256 - self.count());
        for b in 128u16..256 {
            if !self.contains(b as u8) {
                out.push(b as u8);
            }
        }
        for b in 0u16..128 {
            if !self.contains(b as u8) {
                out.push(b as u8);
            }
        }
        out
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    bitpos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], bitpos: usize) -> Self {
        Self { data, bitpos }
    }
    #[inline]
    fn bits_left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.bitpos)
    }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        if self.bits_left() < n as usize {
            return Err("eof");
        }
        let mut val = 0u32;
        for i in 0..n {
            let bp = self.bitpos + i as usize;
            let bit = (self.data[bp >> 3] >> (bp & 7)) & 1;
            val |= (bit as u32) << i;
        }
        self.bitpos += n as usize;
        Ok(val)
    }
    #[inline]
    fn align_byte(&mut self) {
        let rem = self.bitpos & 7;
        if rem != 0 {
            self.bitpos += 8 - rem;
        }
    }
    #[inline]
    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let idx = self.bitpos >> 3;
        if idx + 2 > self.data.len() {
            return Err("eof");
        }
        let v = u16::from_le_bytes([self.data[idx], self.data[idx + 1]]);
        self.bitpos += 16;
        Ok(v)
    }
}

struct HuffTable {
    lut: Vec<u32>,
    max_bits: u32,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut bl_count = [0u32; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 {
                return Err("len > 15");
            }
            if l > 0 {
                bl_count[l as usize] += 1;
                max_bits = max_bits.max(l as u32);
            }
        }
        if max_bits == 0 {
            return Ok(Self {
                lut: vec![0; 2],
                max_bits: 1,
            });
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut lut = vec![0u32; size];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let l = len as u32;
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            let rev = c.reverse_bits() >> (32 - l);
            let step = 1usize << l;
            let entry = ((sym as u32) << 5) | l;
            let mut idx = rev as usize;
            while idx < size {
                lut[idx] = entry;
                idx += step;
            }
        }
        Ok(Self { lut, max_bits })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u32, &'static str> {
        let avail = br.bits_left().min(self.max_bits as usize);
        if avail == 0 {
            return Err("eof");
        }
        let mut bits = 0u32;
        let bp0 = br.bitpos;
        for i in 0..avail {
            let bp = bp0 + i;
            let bit = (br.data[bp >> 3] >> (bp & 7)) & 1;
            bits |= (bit as u32) << i;
        }
        let entry = self.lut[bits as usize];
        let len = entry & 31;
        if len == 0 || (len as usize) > avail {
            return Err("invalid huff");
        }
        br.bitpos += len as usize;
        Ok(entry >> 5)
    }
}

fn parse_gzip_header(data: &[u8]) -> Result<usize, &'static str> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err("bad gzip header");
    }
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if flg & 8 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 16 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 2 != 0 {
        pos += 2;
    }
    Ok(pos)
}

#[derive(Clone, Debug)]
enum Op {
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
}

struct Block {
    start_bitpos: usize,
    btype: u8,
    header_lits_mask: Mask256,
    ops: Vec<Op>,
    raw_len: usize,
}

fn decode_all_blocks(data: &[u8], body_start: usize) -> Result<(Vec<Block>, Vec<u8>), &'static str> {
    let mut br = BitReader::new(data, body_start * 8);
    let mut blocks = Vec::new();
    let mut raw = Vec::new();

    let fixed_lit = {
        let mut l = [0u8; 288];
        for i in 0..=143 { l[i] = 8; }
        for i in 144..=255 { l[i] = 9; }
        for i in 256..=279 { l[i] = 7; }
        for i in 280..=287 { l[i] = 8; }
        HuffTable::build(&l)?
    };
    let fixed_dist = HuffTable::build(&[5u8; 32])?;

    loop {
        let start_bitpos = br.bitpos;
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)? as u8;
        let mut ops = Vec::new();
        let mut header_lits_mask = Mask256::default();
        let raw_before = raw.len();

        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()? as usize;
                let nlen = br.read_u16_aligned()?;
                if (len as u16) != !nlen {
                    return Err("bad stored nlen");
                }
                let idx = br.bitpos >> 3;
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                for &b in slice {
                    header_lits_mask.set(b);
                }
                raw.extend_from_slice(slice);
                ops.push(Op::Stored(slice.to_vec()));
            }
            1 | 2 => {
                let (lt_owned, dt_owned);
                let (lt, dt) = if btype == 1 {
                    header_lits_mask = Mask256([u64::MAX; 4]);
                    (&fixed_lit, &fixed_dist)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen {
                        cl[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let clt = HuffTable::build(&cl)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let s = clt.decode(&mut br)?;
                        match s {
                            0..=15 => lens.push(s as u8),
                            16 => {
                                let prev = *lens.last().ok_or("rle16")?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep { lens.push(prev); }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep { lens.push(0); }
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep { lens.push(0); }
                            }
                            _ => return Err("bad cl"),
                        }
                    }
                    for b in 0..256 {
                        if lens[b] > 0 {
                            header_lits_mask.set(b as u8);
                        }
                    }
                    lt_owned = HuffTable::build(&lens[..hlit])?;
                    dt_owned = HuffTable::build(&lens[hlit..hlit + hdist])?;
                    (&lt_owned, &dt_owned)
                };

                loop {
                    let sym = lt.decode(&mut br)?;
                    if sym < 256 {
                        let b = sym as u8;
                        raw.push(b);
                        ops.push(Op::Lit(b));
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = (sym - 257) as usize;
                        let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
                        let ds = dt.decode(&mut br)? as usize;
                        let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32)? as usize;
                        let start = raw.len() - dist;
                        for i in 0..len {
                            let b = raw[start + i];
                            raw.push(b);
                        }
                        ops.push(Op::Match { len: len as u16, dist: dist as u16 });
                    } else {
                        return Err("bad litlen");
                    }
                }
            }
            _ => return Err("btype 3"),
        }

        blocks.push(Block {
            start_bitpos,
            btype,
            header_lits_mask,
            ops,
            raw_len: raw.len() - raw_before,
        });
        if bfinal != 0 {
            break;
        }
    }

    let trailer = &data[data.len() - 8..];
    let expect_crc = u32::from_le_bytes(trailer[0..4].try_into().unwrap());
    let expect_isize = u32::from_le_bytes(trailer[4..8].try_into().unwrap());
    assert_eq!(crc32_ieee(&raw), expect_crc, "CRC mismatch");
    assert_eq!(raw.len() as u32, expect_isize, "ISIZE mismatch");

    Ok((blocks, raw))
}

fn reference_phi(blocks: &[Block]) -> ([u16; WINDOW], usize) {
    let mut buf: Vec<u16> = Vec::with_capacity(WINDOW + 65536);
    for i in 0..WINDOW {
        buf.push(SYM_BASE | i as u16);
    }
    let mut total_out = 0usize;
    for blk in blocks {
        for op in &blk.ops {
            match op {
                Op::Lit(b) => {
                    buf.push(*b as u16);
                    total_out += 1;
                }
                Op::Stored(s) => {
                    for &b in s {
                        buf.push(b as u16);
                    }
                    total_out += s.len();
                }
                Op::Match { len, dist } => {
                    let len = *len as usize;
                    let dist = *dist as usize;
                    let o = buf.len();
                    let s = o - dist;
                    for i in 0..len {
                        let v = buf[s + i];
                        buf.push(v);
                    }
                    total_out += len;
                }
            }
            if buf.len() >= WINDOW + 131_072 {
                let len = buf.len();
                buf.copy_within(len - WINDOW..len, 0);
                buf.truncate(WINDOW);
            }
        }
    }
    let mut phi = [0u16; WINDOW];
    phi.copy_from_slice(&buf[buf.len() - WINDOW..]);
    (phi, total_out)
}

// ============================================================================
// MECHANISM 1: GhostU8 (with mid-block rewind-point collapse!)
// ============================================================================

#[derive(Clone)]
struct GhostMap {
    sym: [u16; 256],
    active_mask: Mask256,
    k: usize,
    all_hi_bit: bool,
}

impl GhostMap {
    fn concrete() -> Self {
        let mut sym = [0u16; 256];
        for i in 0..256 {
            sym[i] = i as u16;
        }
        Self {
            sym,
            active_mask: Mask256::default(),
            k: 0,
            all_hi_bit: true,
        }
    }
}

#[derive(Default, Debug)]
struct GhostU8Stats {
    raw_bytes: u64,
    lit_syms: u64,
    match_syms: u64,
    match_bytes: u64,
    prefix_tok_bytes: u64,
    ghost_u8_bytes: u64,
    direct_concrete_bytes: u64,
    prefix_tok_cmds: u64,
    prefix_tok_lits: u64,
    prefix_u16_rewinds: u64,
    collapsed_chunks: u64,
    extinct_chunks: u64,
    first_collapse_off_sum: u64,
    k_at_collapse_sum: u64,
    k_at_end_sum: u64,
    k_weighted_bytes_sum: u64,
    total_segments: u64,
    ghost_segments: u64,
    window_scans: u64,
    dead_collisions: u64,
    evac_collisions: u64,
    evac_32k_rewrites: u64,
    recompactions: u64,
    fallbacks_to_tokens: u64,
    ghost_emitted_ghost_bytes: u64,
    ghost_emitted_conc_bytes: u64,
    blk32_total: u64,
    blk32_zero_ghost: u64,
    blk32_all_hi_le4: u64,
    blk32_all_hi_le8: u64,
    blk32_all_hi_le16: u64,
    blk32_all_hi_le32: u64,
    blk32_all_hi_le64: u64,
    blk32_general_lut: u64,
    // Segment-level K distribution (bytes in GhostU8 segments with map.k in each tier!)
    seg_bytes_k_le4: u64,
    seg_bytes_k_le8: u64,
    seg_bytes_k_le16: u64,
    seg_bytes_k_le32: u64,
    seg_bytes_k_le64: u64,
    seg_bytes_k_gt64: u64,
    peak_tok_bytes: u64,
    peak_ghost_buf_bytes: u64,
}

fn simulate_ghost_u8(
    blocks: &[Block],
    prev_win: &[u8; WINDOW],
    ref_phi: &[u16; WINDOW],
    expected_raw: &[u8],
    enable_recompact: bool,
    midblock_stride: usize, // e.g., 65536 (L2-resident 192 KiB u16 ring = 98,304 u16 -> stride 65,536!)
) -> GhostU8Stats {
    let mut st = GhostU8Stats::default();
    let ring_rewind_at: usize = WINDOW + midblock_stride;
    let mut ring: Vec<u16> = Vec::with_capacity(ring_rewind_at + 512);
    for i in 0..WINDOW {
        ring.push(SYM_BASE | i as u16);
    }

    enum Seg {
        Tokens {
            lits: Vec<u8>,
            cmds: Vec<u32>,
            out_len: usize,
        },
        Ghost {
            buf: Vec<u8>,
            map: GhostMap,
        },
        Direct {
            buf: Vec<u8>,
        },
    }

    #[derive(PartialEq, Eq)]
    enum Mode {
        Tokens,
        Ghost,
        Direct,
    }

    let mut segs: Vec<Seg> = Vec::new();
    let mut mode = Mode::Tokens;
    let mut cur_map = GhostMap::concrete();
    let mut cur_u8_buf: Vec<u8> = Vec::new();
    let mut cur_lits: Vec<u8> = Vec::new();
    let mut cur_cmds: Vec<u32> = Vec::new();
    let mut cur_lit_run: u32 = 0;
    let mut cur_tok_out: usize = 0;
    let mut total_out: usize = 0;
    let mut ever_collapsed = false;
    let mut ever_extinct = false;
    let mut bytes_since_recompact = 0usize;

    let flush_tok = |cur_lits: &mut Vec<u8>,
                     cur_cmds: &mut Vec<u32>,
                     cur_lit_run: &mut u32,
                     cur_tok_out: &mut usize,
                     segs: &mut Vec<Seg>,
                     st: &mut GhostU8Stats| {
        if *cur_tok_out > 0 {
            let mut r = *cur_lit_run;
            while r > 0 {
                let c = r.min(MAX_LIT_ONLY);
                cur_cmds.push(LIT_ONLY_TAG | c);
                r -= c;
            }
            *cur_lit_run = 0;
            st.prefix_tok_cmds += cur_cmds.len() as u64;
            st.prefix_tok_lits += cur_lits.len() as u64;
            let tb = (cur_lits.len() + cur_cmds.len() * 4) as u64;
            st.peak_tok_bytes = st.peak_tok_bytes.max(tb);
            segs.push(Seg::Tokens {
                lits: std::mem::take(cur_lits),
                cmds: std::mem::take(cur_cmds),
                out_len: *cur_tok_out,
            });
            *cur_tok_out = 0;
        }
    };

    let try_collapse_u16 = |win: &[u16], blk_lits: &Mask256, st: &mut GhostU8Stats| -> Option<(GhostMap, Vec<u8>)> {
        st.window_scans += 1;
        let free_upper = 256 - blk_lits.count();
        let mut win_conc = *blk_lits;
        let mut seen = [0u32; WINDOW];
        let mut uniq: Vec<u16> = Vec::new();
        for &v in win {
            if v & SYM_BASE == 0 {
                win_conc.set(v as u8);
            } else {
                let w = (v & 0x7FFF) as usize;
                if seen[w] == 0 {
                    uniq.push(w as u16);
                    if uniq.len() > free_upper {
                        return None;
                    }
                }
                seen[w] += 1;
            }
        }
        if uniq.is_empty() {
            let mut w8 = Vec::with_capacity(WINDOW);
            for &v in win {
                w8.push(v as u8);
            }
            return Some((GhostMap::concrete(), w8));
        }
        let free_bytes = win_conc.free_bytes_prefer_hi();
        if uniq.len() > free_bytes.len() {
            return None;
        }
        uniq.sort_unstable_by(|&a, &b| seen[b as usize].cmp(&seen[a as usize]));
        let mut map = GhostMap::concrete();
        let mut m2g = [0u8; WINDOW];
        let mut all_hi = true;
        for (idx, &w) in uniq.iter().enumerate() {
            let g = free_bytes[idx];
            if g < 0x80 {
                all_hi = false;
            }
            map.sym[g as usize] = SYM_BASE | w;
            map.active_mask.set(g);
            m2g[w as usize] = g;
        }
        map.k = uniq.len();
        map.all_hi_bit = all_hi;
        let mut w8 = Vec::with_capacity(WINDOW);
        for &v in win {
            if v & SYM_BASE == 0 {
                w8.push(v as u8);
            } else {
                w8.push(m2g[(v & 0x7FFF) as usize]);
            }
        }
        Some((map, w8))
    };

    enum GhostCheck {
        KeepGoing,
        DropDeadOnly(GhostMap),
        RemapWindow(GhostMap, Vec<u8>),
        Extinct(Vec<u8>),
        FallbackToTokens,
    }

    let check_ghost_boundary = |win_u8: &[u8],
                                cur_map: &GhostMap,
                                blk_lits: &Mask256,
                                want_recompact: bool,
                                st: &mut GhostU8Stats|
     -> GhostCheck {
        let collides = cur_map.active_mask.intersects(blk_lits);
        if !collides && !want_recompact {
            return GhostCheck::KeepGoing;
        }
        st.window_scans += 1;
        let mut freq = [0u32; 256];
        for &b in win_u8 {
            freq[b as usize] += 1;
        }
        let mut live_ghosts: Vec<(u8, u16, u32)> = Vec::new();
        let mut win_used_conc = *blk_lits;
        let mut live_collided = false;
        for b in 0..256 {
            if cur_map.active_mask.contains(b as u8) {
                if freq[b] > 0 {
                    live_ghosts.push((b as u8, cur_map.sym[b] & 0x7FFF, freq[b]));
                    if blk_lits.contains(b as u8) {
                        live_collided = true;
                    }
                }
            } else if freq[b] > 0 {
                win_used_conc.set(b as u8);
            }
        }
        if live_ghosts.is_empty() {
            return GhostCheck::Extinct(win_u8.to_vec());
        }
        if collides && !live_collided && !want_recompact {
            st.dead_collisions += 1;
            let mut nm = cur_map.clone();
            for b in 0..256 {
                if nm.active_mask.contains(b as u8) && freq[b] == 0 {
                    nm.active_mask.clear(b as u8);
                    nm.sym[b] = b as u16;
                }
            }
            nm.k = nm.active_mask.count();
            nm.all_hi_bit = (0..128).all(|b| !nm.active_mask.contains(b as u8));
            return GhostCheck::DropDeadOnly(nm);
        }
        if !collides && want_recompact {
            let tier = |k: usize| {
                if k == 0 { 0 } else if k <= 4 { 1 } else if k <= 8 { 2 } else if k <= 16 { 3 } else if k <= 32 { 4 } else if k <= 64 { 5 } else { 6 }
            };
            if tier(live_ghosts.len()) >= tier(cur_map.k) {
                return GhostCheck::KeepGoing;
            }
            st.recompactions += 1;
        }
        if live_collided {
            st.evac_collisions += 1;
        }
        let free_bytes = win_used_conc.free_bytes_prefer_hi();
        if live_ghosts.len() > free_bytes.len() {
            return GhostCheck::FallbackToTokens;
        }
        live_ghosts.sort_unstable_by(|a, b| b.2.cmp(&a.2));
        let mut nm = GhostMap::concrete();
        let mut remap = [0u8; 256];
        for i in 0..256 {
            remap[i] = i as u8;
        }
        let mut all_hi = true;
        for (idx, &(old_g, w, _)) in live_ghosts.iter().enumerate() {
            let new_g = free_bytes[idx];
            if new_g < 0x80 {
                all_hi = false;
            }
            nm.sym[new_g as usize] = SYM_BASE | w;
            nm.active_mask.set(new_g);
            remap[old_g as usize] = new_g;
        }
        nm.k = live_ghosts.len();
        nm.all_hi_bit = all_hi;
        let mut new_w8 = Vec::with_capacity(WINDOW);
        for &b in win_u8 {
            new_w8.push(remap[b as usize]);
        }
        st.evac_32k_rewrites += 1;
        GhostCheck::RemapWindow(nm, new_w8)
    };

    for blk in blocks {
        // 1. Block-boundary check
        match mode {
            Mode::Tokens => {
                if blk.btype == 0 && blk.raw_len >= WINDOW {
                    flush_tok(&mut cur_lits, &mut cur_cmds, &mut cur_lit_run, &mut cur_tok_out, &mut segs, &mut st);
                    cur_u8_buf = vec![0u8; WINDOW];
                    mode = Mode::Direct;
                    cur_map = GhostMap::concrete();
                    ever_extinct = true;
                } else if total_out >= WINDOW {
                    let win = &ring[ring.len() - WINDOW..];
                    if let Some((nm, win_u8)) = try_collapse_u16(win, &blk.header_lits_mask, &mut st) {
                        flush_tok(&mut cur_lits, &mut cur_cmds, &mut cur_lit_run, &mut cur_tok_out, &mut segs, &mut st);
                        cur_u8_buf = win_u8;
                        if nm.k == 0 {
                            mode = Mode::Direct;
                            ever_extinct = true;
                        } else {
                            mode = Mode::Ghost;
                            if !ever_collapsed {
                                ever_collapsed = true;
                                st.first_collapse_off_sum += total_out as u64;
                                st.k_at_collapse_sum += nm.k as u64;
                            }
                        }
                        cur_map = nm;
                        bytes_since_recompact = 0;
                    }
                }
            }
            Mode::Ghost => {
                if blk.btype == 0 && blk.raw_len >= WINDOW {
                    if cur_u8_buf.len() > WINDOW {
                        segs.push(Seg::Ghost {
                            buf: std::mem::take(&mut cur_u8_buf),
                            map: cur_map.clone(),
                        });
                    }
                    cur_u8_buf = vec![0u8; WINDOW];
                    mode = Mode::Direct;
                    cur_map = GhostMap::concrete();
                    ever_extinct = true;
                } else {
                    let want_recompact = enable_recompact && cur_map.k > 8 && bytes_since_recompact >= 131_072;
                    if want_recompact {
                        bytes_since_recompact = 0;
                    }
                    let win_u8 = &cur_u8_buf[cur_u8_buf.len() - WINDOW..];
                    match check_ghost_boundary(win_u8, &cur_map, &blk.header_lits_mask, want_recompact, &mut st) {
                        GhostCheck::KeepGoing => {}
                        GhostCheck::DropDeadOnly(nm) => {
                            let next_win = cur_u8_buf[cur_u8_buf.len() - WINDOW..].to_vec();
                            if cur_u8_buf.len() > WINDOW {
                                segs.push(Seg::Ghost {
                                    buf: std::mem::take(&mut cur_u8_buf),
                                    map: cur_map.clone(),
                                });
                            }
                            cur_u8_buf = next_win;
                            cur_map = nm;
                        }
                        GhostCheck::RemapWindow(nm, new_win) => {
                            if cur_u8_buf.len() > WINDOW {
                                segs.push(Seg::Ghost {
                                    buf: std::mem::take(&mut cur_u8_buf),
                                    map: cur_map.clone(),
                                });
                            }
                            cur_u8_buf = new_win;
                            cur_map = nm;
                        }
                        GhostCheck::Extinct(next_win) => {
                            if cur_u8_buf.len() > WINDOW {
                                segs.push(Seg::Ghost {
                                    buf: std::mem::take(&mut cur_u8_buf),
                                    map: cur_map.clone(),
                                });
                            }
                            cur_u8_buf = next_win;
                            cur_map = GhostMap::concrete();
                            mode = Mode::Direct;
                            ever_extinct = true;
                        }
                        GhostCheck::FallbackToTokens => {
                            let win_copy = cur_u8_buf[cur_u8_buf.len() - WINDOW..].to_vec();
                            if cur_u8_buf.len() > WINDOW {
                                segs.push(Seg::Ghost {
                                    buf: std::mem::take(&mut cur_u8_buf),
                                    map: cur_map.clone(),
                                });
                            }
                            ring.clear();
                            for &b in &win_copy {
                                ring.push(cur_map.sym[b as usize]);
                            }
                            cur_map = GhostMap::concrete();
                            mode = Mode::Tokens;
                            st.fallbacks_to_tokens += 1;
                        }
                    }
                }
            }
            Mode::Direct => {}
        }

        // 2. Execute block ops (with mid-block rewind-point collapse in Mode::Tokens,
        //    and optional mid-block 256K recompact check in Mode::Ghost at buffer-stripe boundaries!)
        for op in &blk.ops {
            if mode == Mode::Tokens && ring.len() >= ring_rewind_at {
                // Mid-block rewind-point check (zero extra inner-loop branch!)
                let win = &ring[ring.len() - WINDOW..];
                if let Some((nm, win_u8)) = try_collapse_u16(win, &blk.header_lits_mask, &mut st) {
                    flush_tok(&mut cur_lits, &mut cur_cmds, &mut cur_lit_run, &mut cur_tok_out, &mut segs, &mut st);
                    cur_u8_buf = win_u8;
                    if nm.k == 0 {
                        mode = Mode::Direct;
                        ever_extinct = true;
                    } else {
                        mode = Mode::Ghost;
                        if !ever_collapsed {
                            ever_collapsed = true;
                            st.first_collapse_off_sum += total_out as u64;
                            st.k_at_collapse_sum += nm.k as u64;
                        }
                    }
                    cur_map = nm;
                    bytes_since_recompact = 0;
                } else {
                    let rl = ring.len();
                    ring.copy_within(rl - WINDOW..rl, 0);
                    ring.truncate(WINDOW);
                    st.prefix_u16_rewinds += 1;
                }
            } else if mode == Mode::Ghost && enable_recompact && cur_map.k > 8 && bytes_since_recompact >= 262_144 {
                // Mid-block stripe-boundary re-compaction check (handles huge 365 KiB blocks like cg_source-8!)
                bytes_since_recompact = 0;
                let win_u8 = &cur_u8_buf[cur_u8_buf.len() - WINDOW..];
                match check_ghost_boundary(win_u8, &cur_map, &blk.header_lits_mask, true, &mut st) {
                    GhostCheck::RemapWindow(nm, new_win) => {
                        if cur_u8_buf.len() > WINDOW {
                            segs.push(Seg::Ghost {
                                buf: std::mem::take(&mut cur_u8_buf),
                                map: cur_map.clone(),
                            });
                        }
                        cur_u8_buf = new_win;
                        cur_map = nm;
                    }
                    GhostCheck::Extinct(next_win) => {
                        if cur_u8_buf.len() > WINDOW {
                            segs.push(Seg::Ghost {
                                buf: std::mem::take(&mut cur_u8_buf),
                                map: cur_map.clone(),
                            });
                        }
                        cur_u8_buf = next_win;
                        cur_map = GhostMap::concrete();
                        mode = Mode::Direct;
                        ever_extinct = true;
                    }
                    _ => {}
                }
            }

            match op {
                Op::Lit(b) => {
                    st.lit_syms += 1;
                    total_out += 1;
                    match mode {
                        Mode::Tokens => {
                            ring.push(*b as u16);
                            cur_lits.push(*b);
                            cur_lit_run += 1;
                            cur_tok_out += 1;
                            st.prefix_tok_bytes += 1;
                        }
                        Mode::Ghost => {
                            debug_assert!(!cur_map.active_mask.contains(*b), "ghost literal collision!");
                            cur_u8_buf.push(*b);
                            st.ghost_u8_bytes += 1;
                            bytes_since_recompact += 1;
                        }
                        Mode::Direct => {
                            cur_u8_buf.push(*b);
                            st.direct_concrete_bytes += 1;
                        }
                    }
                }
                Op::Stored(slice) => {
                    total_out += slice.len();
                    match mode {
                        Mode::Tokens => {
                            for &b in slice {
                                if ring.len() >= ring_rewind_at {
                                    let rl = ring.len();
                                    ring.copy_within(rl - WINDOW..rl, 0);
                                    ring.truncate(WINDOW);
                                    st.prefix_u16_rewinds += 1;
                                }
                                ring.push(b as u16);
                            }
                            cur_lits.extend_from_slice(slice);
                            cur_lit_run += slice.len() as u32;
                            while cur_lit_run > MAX_LIT_ONLY {
                                cur_cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                                cur_lit_run -= MAX_LIT_ONLY;
                            }
                            cur_tok_out += slice.len();
                            st.prefix_tok_bytes += slice.len() as u64;
                        }
                        Mode::Ghost => {
                            cur_u8_buf.extend_from_slice(slice);
                            st.ghost_u8_bytes += slice.len() as u64;
                            bytes_since_recompact += slice.len();
                        }
                        Mode::Direct => {
                            cur_u8_buf.extend_from_slice(slice);
                            st.direct_concrete_bytes += slice.len() as u64;
                        }
                    }
                }
                Op::Match { len, dist } => {
                    let len = *len as usize;
                    let dist = *dist as usize;
                    st.match_syms += 1;
                    st.match_bytes += len as u64;
                    total_out += len;
                    match mode {
                        Mode::Tokens => {
                            let o = ring.len();
                            let s = o - dist;
                            for i in 0..len {
                                let v = ring[s + i];
                                ring.push(v);
                            }
                            while cur_lit_run > MAX_LIT_RUN {
                                let c = cur_lit_run.min(MAX_LIT_ONLY);
                                cur_cmds.push(LIT_ONLY_TAG | c);
                                cur_lit_run -= c;
                            }
                            cur_cmds.push((cur_lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
                            cur_lit_run = 0;
                            cur_tok_out += len;
                            st.prefix_tok_bytes += len as u64;
                        }
                        Mode::Ghost => {
                            let o = cur_u8_buf.len();
                            let s = o - dist;
                            for i in 0..len {
                                let b = cur_u8_buf[s + i];
                                cur_u8_buf.push(b);
                            }
                            st.ghost_u8_bytes += len as u64;
                            bytes_since_recompact += len;
                        }
                        Mode::Direct => {
                            let o = cur_u8_buf.len();
                            let s = o - dist;
                            for i in 0..len {
                                let b = cur_u8_buf[s + i];
                                cur_u8_buf.push(b);
                            }
                            st.direct_concrete_bytes += len as u64;
                        }
                    }
                }
            }
        }
    }

    let mut got_phi = [0u16; WINDOW];
    match mode {
        Mode::Tokens => {
            got_phi.copy_from_slice(&ring[ring.len() - WINDOW..]);
            flush_tok(&mut cur_lits, &mut cur_cmds, &mut cur_lit_run, &mut cur_tok_out, &mut segs, &mut st);
        }
        Mode::Ghost => {
            let win_u8 = &cur_u8_buf[cur_u8_buf.len() - WINDOW..];
            for i in 0..WINDOW {
                got_phi[i] = cur_map.sym[win_u8[i] as usize];
            }
            let mut end_set = HashSet::new();
            for &v in &got_phi {
                if v & SYM_BASE != 0 {
                    end_set.insert(v);
                }
            }
            st.k_at_end_sum += end_set.len() as u64;
            if cur_u8_buf.len() > WINDOW {
                segs.push(Seg::Ghost {
                    buf: std::mem::take(&mut cur_u8_buf),
                    map: cur_map.clone(),
                });
            }
        }
        Mode::Direct => {
            let win_u8 = &cur_u8_buf[cur_u8_buf.len() - WINDOW..];
            for i in 0..WINDOW {
                got_phi[i] = win_u8[i] as u16;
            }
            if cur_u8_buf.len() > WINDOW {
                segs.push(Seg::Direct {
                    buf: std::mem::take(&mut cur_u8_buf),
                });
            }
        }
    }

    assert_eq!(got_phi, *ref_phi, "GhostU8 Phi_k mismatch!");

    let mut resolved_out = Vec::with_capacity(total_out);
    let mut cur_win = *prev_win;
    let mut ghost_buf_total = 0u64;
    st.total_segments = segs.len() as u64;

    for seg in &segs {
        match seg {
            Seg::Tokens { lits, cmds, out_len } => {
                let base = resolved_out.len();
                let mut lp = 0usize;
                for &cmd in cmds {
                    if cmd >= LIT_ONLY_TAG {
                        let n = (cmd & MAX_LIT_ONLY) as usize;
                        resolved_out.extend_from_slice(&lits[lp..lp + n]);
                        lp += n;
                    } else {
                        let lr = (cmd >> 23) as usize;
                        let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                        let dist = ((cmd & 0x7FFF) + 1) as usize;
                        resolved_out.extend_from_slice(&lits[lp..lp + lr]);
                        lp += lr;
                        for _ in 0..len {
                            let rel = resolved_out.len() - base;
                            let b = if dist <= rel {
                                resolved_out[resolved_out.len() - dist]
                            } else {
                                cur_win[WINDOW - (dist - rel)]
                            };
                            resolved_out.push(b);
                        }
                    }
                }
                assert_eq!(resolved_out.len() - base, *out_len);
                let take = (*out_len).min(WINDOW);
                if take < WINDOW {
                    cur_win.copy_within(take..WINDOW, 0);
                }
                cur_win[WINDOW - take..].copy_from_slice(&resolved_out[resolved_out.len() - take..]);
            }
            Seg::Ghost { buf, map } => {
                st.ghost_segments += 1;
                let data = &buf[WINDOW..];
                let dlen = data.len() as u64;
                ghost_buf_total += buf.len() as u64;
                st.k_weighted_bytes_sum += (map.k as u64) * dlen;
                if map.k <= 4 {
                    st.seg_bytes_k_le4 += dlen;
                } else if map.k <= 8 {
                    st.seg_bytes_k_le8 += dlen;
                } else if map.k <= 16 {
                    st.seg_bytes_k_le16 += dlen;
                } else if map.k <= 32 {
                    st.seg_bytes_k_le32 += dlen;
                } else if map.k <= 64 {
                    st.seg_bytes_k_le64 += dlen;
                } else {
                    st.seg_bytes_k_gt64 += dlen;
                }
                let mut lut = [0u8; 256];
                for i in 0..256 {
                    let s = map.sym[i];
                    lut[i] = if s & SYM_BASE == 0 {
                        s as u8
                    } else {
                        prev_win[(s & 0x7FFF) as usize]
                    };
                }
                for ch in data.chunks(32) {
                    st.blk32_total += 1;
                    let mut max_b = 0u8;
                    let mut any_ghost = false;
                    for &b in ch {
                        if map.active_mask.contains(b) {
                            st.ghost_emitted_ghost_bytes += 1;
                            any_ghost = true;
                        } else {
                            st.ghost_emitted_conc_bytes += 1;
                        }
                        if b > max_b {
                            max_b = b;
                        }
                    }
                    if !any_ghost {
                        st.blk32_zero_ghost += 1;
                    } else if map.all_hi_bit {
                        if max_b <= 0x83 {
                            st.blk32_all_hi_le4 += 1;
                        } else if max_b <= 0x87 {
                            st.blk32_all_hi_le8 += 1;
                        } else if max_b <= 0x8F {
                            st.blk32_all_hi_le16 += 1;
                        } else if max_b <= 0x9F {
                            st.blk32_all_hi_le32 += 1;
                        } else if max_b <= 0xBF {
                            st.blk32_all_hi_le64 += 1;
                        } else {
                            st.blk32_general_lut += 1;
                        }
                    } else {
                        st.blk32_general_lut += 1;
                    }
                }
                for &b in data {
                    resolved_out.push(lut[b as usize]);
                }
                let take = data.len().min(WINDOW);
                if take < WINDOW {
                    cur_win.copy_within(take..WINDOW, 0);
                }
                cur_win[WINDOW - take..].copy_from_slice(&resolved_out[resolved_out.len() - take..]);
            }
            Seg::Direct { buf } => {
                let data = &buf[WINDOW..];
                ghost_buf_total += buf.len() as u64;
                resolved_out.extend_from_slice(data);
                let take = data.len().min(WINDOW);
                if take < WINDOW {
                    cur_win.copy_within(take..WINDOW, 0);
                }
                cur_win[WINDOW - take..].copy_from_slice(&resolved_out[resolved_out.len() - take..]);
            }
        }
    }

    assert_eq!(resolved_out, expected_raw, "GhostU8 resolved output mismatch!");
    st.raw_bytes = total_out as u64;
    st.peak_ghost_buf_bytes = ghost_buf_total;
    if ever_collapsed {
        st.collapsed_chunks = 1;
    }
    if ever_extinct {
        st.extinct_chunks = 1;
    }
    st
}

// ============================================================================
// MECHANISM 2: TailPhi (FIXED: Single-Visit BACKWARD Scan Per Anchor Block!)
// ============================================================================

#[derive(Clone, Copy)]
struct Anchor {
    cmd_idx: u32,
    lit_pos: u32,
    out_pos: u32,
}

#[derive(Default, Debug, Clone)]
struct TailPhiStats {
    raw_bytes: u64,
    total_cmds: u64,
    total_lits: u64,
    anchors_count: u64,
    anchor_bytes: u64,
    tail_ring_bytes: u64,
    tail_ring_cmds: u64,
    tail_ring_rewinds: u64,
    k_tail: u64,
    stage3_skipped_extinct: u64,
    stage3_peak_heap: u64,
    stage3_merges: u64,
    stage3_hops: u64,
    stage3_intrablock_hops: u64,
    stage3_lits_resolved: u64,
    stage3_win_resolved: u64,
    stage3_anchor_blocks_visited: u64,
    stage3_cmds_scanned: u64,
    stage3_cmd_pages_4k_total: u64,
    stage3_cmd_pages_4k_touched: u64,
}

fn build_m3b_tokens(blocks: &[Block], anchor_stride: usize) -> (Vec<u8>, Vec<u32>, Vec<Anchor>, usize) {
    let mut lits = Vec::new();
    let mut cmds = Vec::new();
    let mut anchors = Vec::new();
    let mut lit_run: u32 = 0;
    let mut out_pos: usize = 0;
    let mut next_anchor_cmd: usize = 0;

    let maybe_anchor = |cmds: &Vec<u32>,
                        lits: &Vec<u8>,
                        lit_run: u32,
                        out_pos: usize,
                        next_anchor_cmd: &mut usize,
                        anchors: &mut Vec<Anchor>| {
        if cmds.len() >= *next_anchor_cmd {
            anchors.push(Anchor {
                cmd_idx: cmds.len() as u32,
                lit_pos: (lits.len() - lit_run as usize) as u32,
                out_pos: (out_pos - lit_run as usize) as u32,
            });
            *next_anchor_cmd = cmds.len() + anchor_stride;
        }
    };

    for blk in blocks {
        for op in &blk.ops {
            match op {
                Op::Lit(b) => {
                    lits.push(*b);
                    lit_run += 1;
                    out_pos += 1;
                }
                Op::Stored(slice) => {
                    lits.extend_from_slice(slice);
                    lit_run += slice.len() as u32;
                    out_pos += slice.len();
                    while lit_run > MAX_LIT_ONLY {
                        maybe_anchor(&cmds, &lits, lit_run, out_pos, &mut next_anchor_cmd, &mut anchors);
                        cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                }
                Op::Match { len, dist } => {
                    while lit_run > MAX_LIT_RUN {
                        maybe_anchor(&cmds, &lits, lit_run, out_pos, &mut next_anchor_cmd, &mut anchors);
                        let c = lit_run.min(MAX_LIT_ONLY);
                        cmds.push(LIT_ONLY_TAG | c);
                        lit_run -= c;
                    }
                    maybe_anchor(&cmds, &lits, lit_run, out_pos, &mut next_anchor_cmd, &mut anchors);
                    let len = *len as usize;
                    let dist = *dist as usize;
                    cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
                    lit_run = 0;
                    out_pos += len;
                }
            }
        }
    }
    while lit_run > 0 {
        maybe_anchor(&cmds, &lits, lit_run, out_pos, &mut next_anchor_cmd, &mut anchors);
        let c = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | c);
        lit_run -= c;
    }
    anchors.push(Anchor {
        cmd_idx: cmds.len() as u32,
        lit_pos: lits.len() as u32,
        out_pos: out_pos as u32,
    });
    (lits, cmds, anchors, out_pos)
}

fn simulate_tail_phi(
    lits: &[u8],
    cmds: &[u32],
    anchors: &[Anchor],
    total_out: usize,
    tail_bytes_target: usize,
    ref_phi: &[u16; WINDOW],
) -> TailPhiStats {
    let mut st = TailPhiStats::default();
    st.raw_bytes = total_out as u64;
    st.total_cmds = cmds.len() as u64;
    st.total_lits = lits.len() as u64;
    st.anchors_count = anchors.len().saturating_sub(1) as u64;
    st.anchor_bytes = (anchors.len() * 12) as u64;
    st.stage3_cmd_pages_4k_total = ((cmds.len() * 4 + 4095) / 4096).max(1) as u64;

    let a_star = if total_out <= tail_bytes_target + WINDOW {
        0usize
    } else {
        let target = (total_out - tail_bytes_target) as u32;
        let n = anchors.len() - 1;
        let idx = anchors[..n].partition_point(|a| a.out_pos <= target).saturating_sub(1);
        if (anchors[idx].out_pos as usize) < WINDOW {
            0
        } else {
            idx
        }
    };

    let b_pos = anchors[a_star].out_pos as usize;
    let start_cmd = anchors[a_star].cmd_idx as usize;
    let mut lp = anchors[a_star].lit_pos as usize;

    const TAIL_RING_REWIND: usize = WINDOW + 32_768;
    let mut ring: Vec<u16> = Vec::with_capacity(TAIL_RING_REWIND + 512);
    for i in 0..WINDOW {
        ring.push(SYM_BASE | i as u16);
    }
    let mut tail_emitted = 0usize;
    for &cmd in &cmds[start_cmd..] {
        if ring.len() >= TAIL_RING_REWIND {
            let rl = ring.len();
            ring.copy_within(rl - WINDOW..rl, 0);
            ring.truncate(WINDOW);
            st.tail_ring_rewinds += 1;
        }
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            let mut rem = n;
            while rem > 0 {
                if ring.len() >= TAIL_RING_REWIND {
                    let rl = ring.len();
                    ring.copy_within(rl - WINDOW..rl, 0);
                    ring.truncate(WINDOW);
                    st.tail_ring_rewinds += 1;
                }
                let space = (TAIL_RING_REWIND - ring.len()).max(1);
                let take = rem.min(space);
                for &b in &lits[lp..lp + take] {
                    ring.push(b as u16);
                }
                lp += take;
                rem -= take;
            }
            tail_emitted += n;
        } else {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lr > 0 {
                for &b in &lits[lp..lp + lr] {
                    ring.push(b as u16);
                }
                lp += lr;
                if ring.len() >= TAIL_RING_REWIND {
                    let rl = ring.len();
                    ring.copy_within(rl - WINDOW..rl, 0);
                    ring.truncate(WINDOW);
                    st.tail_ring_rewinds += 1;
                }
            }
            let o = ring.len();
            let s = o - dist;
            for i in 0..len {
                let v = ring[s + i];
                ring.push(v);
            }
            tail_emitted += lr + len;
        }
    }
    assert_eq!(b_pos + tail_emitted, total_out);
    st.tail_ring_bytes = tail_emitted as u64;
    st.tail_ring_cmds = (cmds.len() - start_cmd) as u64;

    let mut phi = [0u16; WINDOW];
    phi.copy_from_slice(&ring[ring.len() - WINDOW..]);

    if b_pos == 0 {
        assert_eq!(phi, *ref_phi, "TailPhi short-chunk mismatch!");
        st.stage3_skipped_extinct = 1;
        return st;
    }

    let mut seen = [false; WINDOW];
    let mut uniq_u: Vec<u16> = Vec::new();
    for &v in &phi {
        if v & SYM_BASE != 0 {
            let u = v & 0x7FFF;
            if !seen[u as usize] {
                seen[u as usize] = true;
                uniq_u.push(u);
            }
        }
    }
    st.k_tail = uniq_u.len() as u64;

    if uniq_u.is_empty() {
        assert_eq!(phi, *ref_phi, "TailPhi extinct-tail mismatch!");
        st.stage3_skipped_extinct = 1;
        return st;
    }

    // Stage 3: Single-Visit BACKWARD-Scanned Max-Heap Block-Coalesced Deduplicated Trace!
    // Every anchor block is visited AT MOST ONCE because scanning commands BACKWARD
    // from `cmd_hi - 1` down to `cmd_lo` lets intra-block remaps push into the SAME max-heap
    // and get popped IMMEDIATELY before moving to `ci - 1`!
    let k_tail = uniq_u.len();
    let mut val = vec![0u16; k_tail];
    let mut merge_order: Vec<(u16, u16)> = Vec::new();

    let mut heap: BinaryHeap<(u32, u16)> = BinaryHeap::with_capacity(k_tail);
    for (id, &u) in uniq_u.iter().enumerate() {
        let vpos = (b_pos + u as usize) as u32;
        heap.push((vpos, id as u16));
    }

    let n_blocks = a_star;
    let mut touched_pages: HashSet<usize> = HashSet::new();

    while let Some(&(top_vpos, _)) = heap.peek() {
        st.stage3_peak_heap = st.stage3_peak_heap.max(heap.len() as u64);
        if (top_vpos as usize) < WINDOW {
            while let Some((vp, id)) = heap.pop() {
                val[id as usize] = SYM_BASE | (vp as u16);
                st.stage3_win_resolved += 1;
            }
            break;
        }

        let top_cpos = top_vpos - WINDOW as u32;
        let blk_idx = anchors[..n_blocks]
            .partition_point(|a| a.out_pos <= top_cpos)
            .saturating_sub(1);
        let blk_start_cpos = anchors[blk_idx].out_pos;
        let blk_end_cpos = anchors[blk_idx + 1].out_pos;
        let cmd_lo = anchors[blk_idx].cmd_idx as usize;
        let cmd_hi = anchors[blk_idx + 1].cmd_idx as usize;

        st.stage3_anchor_blocks_visited += 1;

        // Scan the anchor block BACKWARD from (blk_end_cpos, blk_end_lp) down to (blk_start_cpos, blk_start_lp)!
        // Because `anchors[blk_idx + 1]` holds the exact end `out_pos` and `lit_pos` of this block,
        // we know the exact cursor at `cmd_hi` in O(1) — ZERO forward pre-scan needed!!
        let mut cur_cpos = blk_end_cpos;
        let mut cur_lp = anchors[blk_idx + 1].lit_pos as usize;

        for ci in (cmd_lo..cmd_hi).rev() {
            // Early exit this block if no remaining heap item falls in [blk_start_cpos .. cur_cpos)!
            match heap.peek() {
                None => break,
                Some(&(vp, _)) => {
                    if (vp as usize) < WINDOW || (vp - WINDOW as u32) < blk_start_cpos {
                        break;
                    }
                }
            }
            st.stage3_cmds_scanned += 1;
            touched_pages.insert((ci * 4) >> 12);
            let cmd = cmds[ci];
            if cmd >= LIT_ONLY_TAG {
                let n = cmd & MAX_LIT_ONLY;
                let start_cpos = cur_cpos - n;
                cur_lp -= n as usize;
                while let Some(&(vp, id)) = heap.peek() {
                    if (vp as usize) < WINDOW || (vp - WINDOW as u32) < start_cpos {
                        break;
                    }
                    heap.pop();
                    let cp = vp - WINDOW as u32;
                    val[id as usize] = lits[cur_lp + (cp - start_cpos) as usize] as u16;
                    st.stage3_lits_resolved += 1;
                }
                cur_cpos = start_cpos;
            } else {
                let lr = cmd >> 23;
                let len = ((cmd >> 15) & 0xFF) + 3;
                let dist = (cmd & 0x7FFF) + 1;
                let match_start = cur_cpos - len;
                let lit_start = match_start - lr;
                cur_lp -= lr as usize;

                // 1. Resolve all heap queries falling in the MATCH [match_start .. cur_cpos)
                while let Some(&(vp, id)) = heap.peek() {
                    if (vp as usize) < WINDOW || (vp - WINDOW as u32) < match_start {
                        break;
                    }
                    heap.pop();
                    // Collapse identical positions immediately!
                    let rep_id = id;
                    while let Some(&(vp2, id2)) = heap.peek() {
                        if vp2 == vp {
                            heap.pop();
                            merge_order.push((id2, rep_id));
                            st.stage3_merges += 1;
                        } else {
                            break;
                        }
                    }
                    let cp = vp - WINDOW as u32;
                    let v_match_start = match_start + WINDOW as u32;
                    let src_vpos = v_match_start - dist + ((cp - match_start) % dist);
                    st.stage3_hops += 1;
                    if (src_vpos as usize) < WINDOW {
                        val[rep_id as usize] = SYM_BASE | (src_vpos as u16);
                        st.stage3_win_resolved += 1;
                    } else {
                        if (src_vpos - WINDOW as u32) >= blk_start_cpos {
                            st.stage3_intrablock_hops += 1;
                        }
                        heap.push((src_vpos, rep_id));
                    }
                }

                // 2. Resolve all heap queries falling in the LITERAL RUN [lit_start .. match_start)
                if lr > 0 {
                    while let Some(&(vp, id)) = heap.peek() {
                        if (vp as usize) < WINDOW || (vp - WINDOW as u32) < lit_start {
                            break;
                        }
                        heap.pop();
                        let cp = vp - WINDOW as u32;
                        val[id as usize] = lits[cur_lp + (cp - lit_start) as usize] as u16;
                        st.stage3_lits_resolved += 1;
                    }
                }
                cur_cpos = lit_start;
            }
        }
    }

    for &(child, rep) in merge_order.iter().rev() {
        val[child as usize] = val[rep as usize];
    }
    let mut u_to_val = [0u16; WINDOW];
    for (id, &u) in uniq_u.iter().enumerate() {
        u_to_val[u as usize] = val[id];
    }
    for slot in phi.iter_mut() {
        if *slot & SYM_BASE != 0 {
            *slot = u_to_val[(*slot & 0x7FFF) as usize];
        }
    }

    assert_eq!(phi, *ref_phi, "TailPhi Stage-3 Phi_k mismatch!");
    st.stage3_cmd_pages_4k_touched = touched_pages.len() as u64;
    st
}

fn add_ghost(dst: &mut GhostU8Stats, src: &GhostU8Stats) {
    dst.raw_bytes += src.raw_bytes;
    dst.lit_syms += src.lit_syms;
    dst.match_syms += src.match_syms;
    dst.match_bytes += src.match_bytes;
    dst.prefix_tok_bytes += src.prefix_tok_bytes;
    dst.ghost_u8_bytes += src.ghost_u8_bytes;
    dst.direct_concrete_bytes += src.direct_concrete_bytes;
    dst.prefix_tok_cmds += src.prefix_tok_cmds;
    dst.prefix_tok_lits += src.prefix_tok_lits;
    dst.prefix_u16_rewinds += src.prefix_u16_rewinds;
    dst.collapsed_chunks += src.collapsed_chunks;
    dst.extinct_chunks += src.extinct_chunks;
    dst.first_collapse_off_sum += src.first_collapse_off_sum;
    dst.k_at_collapse_sum += src.k_at_collapse_sum;
    dst.k_at_end_sum += src.k_at_end_sum;
    dst.k_weighted_bytes_sum += src.k_weighted_bytes_sum;
    dst.total_segments += src.total_segments;
    dst.ghost_segments += src.ghost_segments;
    dst.window_scans += src.window_scans;
    dst.dead_collisions += src.dead_collisions;
    dst.evac_collisions += src.evac_collisions;
    dst.evac_32k_rewrites += src.evac_32k_rewrites;
    dst.recompactions += src.recompactions;
    dst.fallbacks_to_tokens += src.fallbacks_to_tokens;
    dst.ghost_emitted_ghost_bytes += src.ghost_emitted_ghost_bytes;
    dst.ghost_emitted_conc_bytes += src.ghost_emitted_conc_bytes;
    dst.blk32_total += src.blk32_total;
    dst.blk32_zero_ghost += src.blk32_zero_ghost;
    dst.blk32_all_hi_le4 += src.blk32_all_hi_le4;
    dst.blk32_all_hi_le8 += src.blk32_all_hi_le8;
    dst.blk32_all_hi_le16 += src.blk32_all_hi_le16;
    dst.blk32_all_hi_le32 += src.blk32_all_hi_le32;
    dst.blk32_all_hi_le64 += src.blk32_all_hi_le64;
    dst.blk32_general_lut += src.blk32_general_lut;
    dst.seg_bytes_k_le4 += src.seg_bytes_k_le4;
    dst.seg_bytes_k_le8 += src.seg_bytes_k_le8;
    dst.seg_bytes_k_le16 += src.seg_bytes_k_le16;
    dst.seg_bytes_k_le32 += src.seg_bytes_k_le32;
    dst.seg_bytes_k_le64 += src.seg_bytes_k_le64;
    dst.seg_bytes_k_gt64 += src.seg_bytes_k_gt64;
    dst.peak_tok_bytes = dst.peak_tok_bytes.max(src.peak_tok_bytes);
    dst.peak_ghost_buf_bytes = dst.peak_ghost_buf_bytes.max(src.peak_ghost_buf_bytes);
}

fn add_tail(dst: &mut TailPhiStats, src: &TailPhiStats) {
    dst.raw_bytes += src.raw_bytes;
    dst.total_cmds += src.total_cmds;
    dst.total_lits += src.total_lits;
    dst.anchors_count += src.anchors_count;
    dst.anchor_bytes += src.anchor_bytes;
    dst.tail_ring_bytes += src.tail_ring_bytes;
    dst.tail_ring_cmds += src.tail_ring_cmds;
    dst.tail_ring_rewinds += src.tail_ring_rewinds;
    dst.k_tail += src.k_tail;
    dst.stage3_skipped_extinct += src.stage3_skipped_extinct;
    dst.stage3_peak_heap = dst.stage3_peak_heap.max(src.stage3_peak_heap);
    dst.stage3_merges += src.stage3_merges;
    dst.stage3_hops += src.stage3_hops;
    dst.stage3_intrablock_hops += src.stage3_intrablock_hops;
    dst.stage3_lits_resolved += src.stage3_lits_resolved;
    dst.stage3_win_resolved += src.stage3_win_resolved;
    dst.stage3_anchor_blocks_visited += src.stage3_anchor_blocks_visited;
    dst.stage3_cmds_scanned += src.stage3_cmds_scanned;
    dst.stage3_cmd_pages_4k_total += src.stage3_cmd_pages_4k_total;
    dst.stage3_cmd_pages_4k_touched += src.stage3_cmd_pages_4k_touched;
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: inv3_enum_tool <gz_path> <chunk_kib> [chunk_kib ...]");
        std::process::exit(1);
    }
    let gz_path = Path::new(&args[1]);
    let data = fs::read(gz_path).expect("read gz");
    let body_start = parse_gzip_header(&data).expect("gzip header");
    let (blocks, raw) = decode_all_blocks(&data, body_start).expect("decode blocks");

    let mut blk_raw_off = Vec::with_capacity(blocks.len() + 1);
    blk_raw_off.push(0usize);
    for b in &blocks {
        blk_raw_off.push(blk_raw_off.last().unwrap() + b.raw_len);
    }

    println!(
        "=== CORPUS: {} (gz={} B, raw={} B, blocks={}) ===",
        gz_path.file_name().unwrap().to_string_lossy(),
        data.len(),
        raw.len(),
        blocks.len()
    );

    for cs_arg in &args[2..] {
        let chunk_kib: usize = cs_arg.parse().expect("chunk_kib");
        let chunk_bits = chunk_kib * 1024 * 8;
        let mut chunk_blk_starts = vec![0usize];
        let mut target = body_start * 8 + chunk_bits;
        for (bi, blk) in blocks.iter().enumerate().skip(1) {
            if blk.start_bitpos >= target {
                chunk_blk_starts.push(bi);
                target = blk.start_bitpos + chunk_bits;
            }
        }
        chunk_blk_starts.push(blocks.len());
        let n_chunks = chunk_blk_starts.len() - 1;
        if n_chunks <= 1 {
            println!("  [chunk={} KiB] n_chunks=1 (no speculative chunks)", chunk_kib);
            continue;
        }
        let spec_chunks = n_chunks - 1;
        let c0_raw = blk_raw_off[chunk_blk_starts[1]];
        let spec_raw = raw.len() - c0_raw;

        println!(
            "  [chunk={} KiB | n_chunks={} | spec_chunks={} | C0_raw={} B ({:.1}%) | spec_raw={} B ({:.1}%)]",
            chunk_kib,
            n_chunks,
            spec_chunks,
            c0_raw,
            100.0 * c0_raw as f64 / raw.len() as f64,
            spec_raw,
            100.0 * spec_raw as f64 / raw.len() as f64
        );

        let mut g_mid64 = GhostU8Stats::default();
        let mut g_mid64_rc = GhostU8Stats::default();

        let tail_configs: [(usize, usize); 8] = [
            (64, 16),
            (64, 32),
            (128, 16),
            (128, 32),
            (128, 64),
            (256, 16),
            (256, 32),
            (256, 64),
        ];
        let mut t_aggs: Vec<TailPhiStats> = vec![TailPhiStats::default(); tail_configs.len()];

        for c in 1..n_chunks {
            let b0 = chunk_blk_starts[c];
            let b1 = chunk_blk_starts[c + 1];
            let r0 = blk_raw_off[b0];
            let r1 = blk_raw_off[b1];
            let chunk_blocks = &blocks[b0..b1];
            let mut prev_win = [0u8; WINDOW];
            let copy_len = r0.min(WINDOW);
            prev_win[WINDOW - copy_len..].copy_from_slice(&raw[r0 - copy_len..r0]);

            let (ref_phi, ref_len) = reference_phi(chunk_blocks);
            assert_eq!(ref_len, r1 - r0);

            let s1 = simulate_ghost_u8(chunk_blocks, &prev_win, &ref_phi, &raw[r0..r1], false, 65_536);
            add_ghost(&mut g_mid64, &s1);
            let s1r = simulate_ghost_u8(chunk_blocks, &prev_win, &ref_phi, &raw[r0..r1], true, 65_536);
            add_ghost(&mut g_mid64_rc, &s1r);

            for (ci, &(tk, stride)) in tail_configs.iter().enumerate() {
                let (lits, cmds, anchors, out_len) = build_m3b_tokens(chunk_blocks, stride);
                assert_eq!(out_len, ref_len);
                let st2 = simulate_tail_phi(&lits, &cmds, &anchors, out_len, tk * 1024, &ref_phi);
                add_tail(&mut t_aggs[ci], &st2);
            }
        }

        let print_ghost = |label: &str, g: &GhostU8Stats| {
            let rb = g.raw_bytes.max(1) as f64;
            let gb = g.ghost_u8_bytes.max(1) as f64;
            let b32 = g.blk32_total.max(1) as f64;
            let avg_collapse_off = if g.collapsed_chunks > 0 {
                g.first_collapse_off_sum as f64 / g.collapsed_chunks as f64
            } else {
                0.0
            };
            let avg_k_col = if g.collapsed_chunks > 0 {
                g.k_at_collapse_sum as f64 / g.collapsed_chunks as f64
            } else {
                0.0
            };
            let avg_k_w = if g.ghost_u8_bytes > 0 {
                g.k_weighted_bytes_sum as f64 / g.ghost_u8_bytes as f64
            } else {
                0.0
            };
            println!(
                "    [M1 {}] VERIFIED=OK | prefix_tok={:.1}% ghost_u8={:.1}% direct_conc={:.1}% | collapsed={}/{} (avg_off={:.0}B, avg_K0={:.1}, K_wt={:.1}, K_end={:.1}) extinct={}/{}",
                label,
                100.0 * g.prefix_tok_bytes as f64 / rb,
                100.0 * g.ghost_u8_bytes as f64 / rb,
                100.0 * g.direct_concrete_bytes as f64 / rb,
                g.collapsed_chunks, spec_chunks, avg_collapse_off, avg_k_col, avg_k_w,
                g.k_at_end_sum as f64 / spec_chunks as f64,
                g.extinct_chunks, spec_chunks,
            );
            println!(
                "      prefix: cmds={} lits={} u16_rewinds={} | segs={} (ghost_segs={}) scans={} dead_col={} evac_col={} evac_32k={} recomp={} fallback={}",
                g.prefix_tok_cmds, g.prefix_tok_lits, g.prefix_u16_rewinds,
                g.total_segments, g.ghost_segments, g.window_scans,
                g.dead_collisions, g.evac_collisions, g.evac_32k_rewrites,
                g.recompactions, g.fallbacks_to_tokens,
            );
            if g.ghost_u8_bytes > 0 {
                let gtot = (g.ghost_emitted_ghost_bytes + g.ghost_emitted_conc_bytes).max(1) as f64;
                println!(
                    "      seg_K_tiers: <=4:{:.1}% <=8:{:.1}% <=16:{:.1}% <=32:{:.1}% <=64:{:.1}% >64:{:.1}% | ghost_density={:.1}%",
                    100.0 * g.seg_bytes_k_le4 as f64 / gb,
                    100.0 * g.seg_bytes_k_le8 as f64 / gb,
                    100.0 * g.seg_bytes_k_le16 as f64 / gb,
                    100.0 * g.seg_bytes_k_le32 as f64 / gb,
                    100.0 * g.seg_bytes_k_le64 as f64 / gb,
                    100.0 * g.seg_bytes_k_gt64 as f64 / gb,
                    100.0 * g.ghost_emitted_ghost_bytes as f64 / gtot,
                );
                println!(
                    "      32B-blocks: zero={:.1}% <=4:{:.1}% <=8:{:.1}% <=16:{:.1}% <=32:{:.1}% <=64:{:.1}% gen256:{:.1}% | peak_tok={}B peak_gbuf={}B",
                    100.0 * g.blk32_zero_ghost as f64 / b32,
                    100.0 * g.blk32_all_hi_le4 as f64 / b32,
                    100.0 * g.blk32_all_hi_le8 as f64 / b32,
                    100.0 * g.blk32_all_hi_le16 as f64 / b32,
                    100.0 * g.blk32_all_hi_le32 as f64 / b32,
                    100.0 * g.blk32_all_hi_le64 as f64 / b32,
                    100.0 * g.blk32_general_lut as f64 / b32,
                    g.peak_tok_bytes, g.peak_ghost_buf_bytes,
                );
            }
        };

        print_ghost("GhostU8-mid64", &g_mid64);
        print_ghost("GhostU8-mid64-rc", &g_mid64_rc);

        for (ci, &(tk, stride)) in tail_configs.iter().enumerate() {
            let t = &t_aggs[ci];
            let rb = t.raw_bytes.max(1) as f64;
            let tc = t.total_cmds.max(1) as f64;
            println!(
                "    [M2 TailPhi-bwd T={:>3}K S={:>2}] VERIFIED=OK | tail_ring={:.2}% ({}B, {}cmds) | K_tail={:.1}/ch heap_pk={} | S3: hops={} (intra={}) merges={} blk_vis={}/{} ({:.1}%) cmds_scan={:.2}% ({}) pages4k={:.1}% ({}/{}) | anchor_mem={}B",
                tk, stride,
                100.0 * t.tail_ring_bytes as f64 / rb,
                t.tail_ring_bytes, t.tail_ring_cmds,
                t.k_tail as f64 / spec_chunks as f64,
                t.stage3_peak_heap,
                t.stage3_hops, t.stage3_intrablock_hops, t.stage3_merges,
                t.stage3_anchor_blocks_visited, t.anchors_count,
                100.0 * t.stage3_anchor_blocks_visited as f64 / t.anchors_count.max(1) as f64,
                100.0 * t.stage3_cmds_scanned as f64 / tc,
                t.stage3_cmds_scanned,
                100.0 * t.stage3_cmd_pages_4k_touched as f64 / t.stage3_cmd_pages_4k_total.max(1) as f64,
                t.stage3_cmd_pages_4k_touched, t.stage3_cmd_pages_4k_total,
                t.anchor_bytes / spec_chunks as u64,
            );
        }
    }
}
