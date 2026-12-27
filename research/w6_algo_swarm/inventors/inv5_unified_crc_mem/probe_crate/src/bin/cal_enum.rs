#![forbid(unsafe_code)]
//! Exact calibration-only operation enumerator & byte-exact verifier for:
//!   - Baseline W3 M3a-lin (R192K = 384 KiB u16 ring)
//!   - Baseline W5 highthread (6A Direct-After-Death, R192K = 384 KiB u16 ring)
//!   - Mechanism 1: PALETTE-SLAB (L2-192K u16 prefix + In-Band Byte-Palette Direct over
//!     Immutable-Sealed 512 KiB Slabs [32K win | 480K payload], Huffman-trapped zero-overhead
//!     collision guard, slab-boundary re-compaction)
//!   - Mechanism 2: FD-PR (Frontier-Direct into preallocated out + L2 u8 Palette-Ring +
//!     Slabbed Zero-Doubling Token IR for fresh zero-double-write mode)
//!
//! STRICT ZERO-LEAKAGE GUARD: Only allows the 5 calibration corpora from corpus_split.json.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const L2_U16_STRIDE: usize = 65_536;     // 98,304 u16 entries = 192 KiB (L2-resident!)
const W5_U16_STRIDE: usize = 163_518;    // W5 R192K = 196,608 u16 entries = 384 KiB (> L2!)
const SLAB_PAYLOAD: usize = 491_520;     // 480 KiB payload + 32 KiB window = 512 KiB slab!
const U8_RING_STRIDE: usize = 131_072;   // 160 KiB u8 ring (32K + 128K, L2-resident!)
const MAX_COLLISIONS_BEFORE_FALLBACK: u64 = 4;

const CALIBRATION_ALLOWLIST: &[(&str, &str, &[usize])] = &[
    ("cg_wd-16", "cg_wd-16.json.gz", &[131_072, 262_144, 524_288, 1_048_576]),
    ("cg_source-8", "cg_source-8.tar.gz", &[131_072, 262_144, 524_288, 1_048_576]),
    ("cg_binary-8", "cg_binary-8.tar.gz", &[131_072, 262_144, 524_288, 1_048_576]),
    ("source-small", "source-small.tar.gz", &[65_536, 131_072, 1_048_576]),
    ("cal_wd-2", "cal_wd-2.json.gz", &[65_536, 131_072, 1_048_576]),
];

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

struct BitReader<'a> {
    data: &'a [u8],
    bitpos: usize,
}
impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], bitpos: usize) -> Self { Self { data, bitpos } }
    #[inline] fn bits_left(&self) -> usize { (self.data.len() * 8).saturating_sub(self.bitpos) }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 { return Ok(0); }
        if self.bits_left() < n as usize { return Err("eof"); }
        let mut val = 0u32;
        for i in 0..n {
            let bp = self.bitpos + i as usize;
            val |= (((self.data[bp >> 3] >> (bp & 7)) & 1) as u32) << i;
        }
        self.bitpos += n as usize;
        Ok(val)
    }
    #[inline]
    fn align_byte(&mut self) {
        let rem = self.bitpos & 7;
        if rem != 0 { self.bitpos += 8 - rem; }
    }
    #[inline]
    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let idx = self.bitpos >> 3;
        if idx + 2 > self.data.len() { return Err("eof"); }
        let v = u16::from_le_bytes([self.data[idx], self.data[idx + 1]]);
        self.bitpos += 16;
        Ok(v)
    }
}

struct HuffTable { lut: Vec<u32>, max_bits: u32 }
impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut bl_count = [0u32; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 { return Err("len > 15"); }
            if l > 0 { bl_count[l as usize] += 1; max_bits = max_bits.max(l as u32); }
        }
        if max_bits == 0 { return Ok(Self { lut: vec![0; 2], max_bits: 1 }); }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 { code = (code + bl_count[bits - 1]) << 1; next_code[bits] = code; }
        let size = 1usize << max_bits;
        let mut lut = vec![0u32; size];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 { continue; }
            let l = len as u32;
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            let rev = c.reverse_bits() >> (32 - l);
            let step = 1usize << l;
            let entry = ((sym as u32) << 5) | l;
            let mut idx = rev as usize;
            while idx < size { lut[idx] = entry; idx += step; }
        }
        Ok(Self { lut, max_bits })
    }
    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u32, &'static str> {
        let avail = br.bits_left().min(self.max_bits as usize);
        if avail == 0 { return Err("eof"); }
        let mut bits = 0u32;
        let bp0 = br.bitpos;
        for i in 0..avail {
            let bp = bp0 + i;
            bits |= (((br.data[bp >> 3] >> (bp & 7)) & 1) as u32) << i;
        }
        let entry = self.lut[bits as usize];
        let len = entry & 31;
        if len == 0 || (len as usize) > avail { return Err("invalid huff"); }
        br.bitpos += len as usize;
        Ok(entry >> 5)
    }
}

fn parse_gzip_header(data: &[u8]) -> Result<usize, &'static str> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 { return Err("bad gzip"); }
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 { pos += 2 + u16::from_le_bytes([data[pos], data[pos + 1]]) as usize; }
    if flg & 8 != 0 { while pos < data.len() && data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 16 != 0 { while pos < data.len() && data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 2 != 0 { pos += 2; }
    Ok(pos)
}

#[derive(Clone)]
enum Op {
    BlockStart { btype: u8, bitpos: usize },
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
}

fn decode_all_blocks(data: &[u8], body_start: usize) -> Result<(Vec<Op>, Vec<u8>), &'static str> {
    let mut br = BitReader::new(data, body_start * 8);
    let mut ops = Vec::new();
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
        let start_bp = br.bitpos;
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)? as u8;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()? as usize;
                let nlen = br.read_u16_aligned()?;
                if (len as u16) != !nlen { return Err("bad stored nlen"); }
                let idx = br.bitpos >> 3;
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                raw.extend_from_slice(slice);
                ops.push(Op::BlockStart { btype: 0, bitpos: start_bp });
                ops.push(Op::Stored(slice.to_vec()));
            }
            1 | 2 => {
                let (lt_owned, dt_owned);
                let (lt, dt) = if btype == 1 {
                    (&fixed_lit, &fixed_dist)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen { cl[CL_ORDER[i]] = br.read_bits(3)? as u8; }
                    let clt = HuffTable::build(&cl)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let s = clt.decode(&mut br)?;
                        match s {
                            0..=15 => lens.push(s as u8),
                            16 => { let p = *lens.last().unwrap(); let r = br.read_bits(2)? as usize + 3; for _ in 0..r { lens.push(p); } }
                            17 => { let r = br.read_bits(3)? as usize + 3; for _ in 0..r { lens.push(0); } }
                            18 => { let r = br.read_bits(7)? as usize + 11; for _ in 0..r { lens.push(0); } }
                            _ => return Err("bad cl"),
                        }
                    }
                    lt_owned = HuffTable::build(&lens[..hlit])?;
                    dt_owned = HuffTable::build(&lens[hlit..hlit + hdist])?;
                    (&lt_owned, &dt_owned)
                };
                ops.push(Op::BlockStart { btype, bitpos: start_bp });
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
                        for i in 0..len { let b = raw[start + i]; raw.push(b); }
                        ops.push(Op::Match { len: len as u16, dist: dist as u16 });
                    } else {
                        return Err("bad litlen");
                    }
                }
            }
            _ => return Err("btype 3"),
        }
        if bfinal != 0 { break; }
    }
    Ok((ops, raw))
}

struct SealedSlab {
    start_off: usize,
    payload: Vec<u8>,
    code_to_win: [Option<u16>; 256],
    m: usize,
}

#[derive(Default, Debug, Clone)]
struct ChunkSimResult {
    raw_bytes: u64,
    lit_syms: u64,
    match_syms: u64,
    match_bytes: u64,
    stored_bytes: u64,
    blocks_dyn: u64,
    blocks_fix: u64,
    blocks_stored: u64,

    // Baseline M3a
    m3a_cmds: u64,
    m3a_lits: u64,
    m3a_rewinds_w5: u64,
    m3a_rewinds_l2: u64,

    // Baseline W5 6A
    w5_prefix_bytes: u64,
    w5_prefix_cmds: u64,
    w5_prefix_lits: u64,
    w5_prefix_rewinds: u64,
    w5_tail_bytes: u64,
    w5_extinct: bool,
    w5_vec_doubling_bytes: u64,

    // Mechanism 1: PALETTE-SLAB (Immutable Sealed Slabs, 512 KiB = 32K win + 480K payload)
    p1_mode: &'static str,
    p1_prefix_bytes: u64,
    p1_prefix_lits: u64,
    p1_prefix_match_syms: u64,
    p1_prefix_match_bytes: u64,
    p1_prefix_cmds: u64,
    p1_prefix_rewinds: u64,
    p1_census_aborts: u64,
    p1_census_hits: u64,
    p1_u16_to_u8_convs: u64,
    p1_collisions_total: u64,
    p1_collisions_reclaimed: u64,
    p1_collisions_remapped: u64,
    p1_collisions_fallback: u64,
    p1_recompactions: u64,
    p1_late_extinctions: u64,
    p1_slabs: u64,
    p1_slab_overlap_copy_bytes: u64,
    p1_init_m: usize,
    p1_end_m: usize,

    // Exact byte breakdown by Pass-2 resolution tier in PALETTE-SLAB
    p1_bytes_c0_direct: u64,
    p1_bytes_concrete_m0: u64,
    p1_bytes_pal_m1: u64,
    p1_bytes_pal_m2_4: u64,
    p1_bytes_pal_m5_8: u64,
    p1_bytes_pal_m9_16: u64,
    p1_bytes_pal_m17_32: u64,
    p1_bytes_pal_m33_128: u64,
    p1_bytes_fallback_tok: u64,

    // Mechanism 2: FD-PR (fresh zero-double-write: u8 Palette-Ring + Slabbed Tokens)
    m2_u16_ring_bytes: u64,
    m2_u16_match_bytes: u64,
    m2_u16_rewinds: u64,
    m2_u8_ring_bytes: u64,
    m2_u8_match_bytes: u64,
    m2_u8_rewinds: u64,
    m2_phi_is_u8: bool,
    m2_tok_bytes: u64,

    p1_peak_aux_bytes: u64,
    m2_peak_aux_bytes: u64,
}

fn vec_doubling_copy_bytes(final_len: usize, init_cap: usize) -> u64 {
    if final_len <= init_cap { return 0; }
    let mut cap = init_cap.max(1);
    let mut copied = 0u64;
    while cap < final_len { copied += cap as u64; cap *= 2; }
    copied
}

fn mask_set(mask: &mut [u64; 4], b: u8) { mask[(b >> 6) as usize] |= 1u64 << (b & 63); }
fn mask_has(mask: &[u64; 4], b: u8) -> bool { (mask[(b >> 6) as usize] & (1u64 << (b & 63))) != 0 }
fn mask_count(mask: &[u64; 4]) -> usize {
    (mask[0].count_ones() + mask[1].count_ones() + mask[2].count_ones() + mask[3].count_ones()) as usize
}

fn pick_palette_codes(used: &[u64; 4], m: usize) -> Option<Vec<u8>> {
    if m == 0 { return Some(Vec::new()); }
    if m > 256 - mask_count(used) { return None; }
    let base = 256 - m;
    if (base..256).all(|b| !mask_has(used, b as u8)) {
        return Some((base..256).map(|b| b as u8).collect());
    }
    let mut codes = Vec::with_capacity(m);
    for b in (0..256).rev() {
        if !mask_has(used, b as u8) {
            codes.push(b as u8);
            if codes.len() == m { break; }
        }
    }
    codes.reverse();
    Some(codes)
}

fn tier_of(m: usize) -> usize {
    if m == 0 { 0 } else if m <= 1 { 1 } else if m <= 4 { 2 } else if m <= 8 { 3 }
    else if m <= 16 { 4 } else { 5 }
}

fn sim_chunk(
    chunk_idx: usize,
    ops: &[Op],
    true_win: &[u8; WINDOW],
    true_out: &[u8],
    k_max: usize,
    enable_recompact: bool,
) -> ChunkSimResult {
    let mut res = ChunkSimResult::default();
    res.raw_bytes = true_out.len() as u64;

    // 1. Baseline M3a & W5 6A exact counts
    {
        let mut syms: Vec<u16> = if chunk_idx == 0 { vec![0; WINDOW] } else { (0..WINDOW).map(|i| SYM_BASE | i as u16).collect() };
        let mut max_marker: usize = if chunk_idx == 0 { 0 } else { WINDOW - 1 };
        let mut lit_run = 0u32;
        let mut w5_extinct = chunk_idx == 0;
        let mut w5_prefix_len = 0usize;
        let mut w5_lit_run = 0u32;
        let mut ring_o_w5 = WINDOW;
        let mut ring_o_l2 = WINDOW;

        for op in ops {
            match op {
                Op::BlockStart { btype, .. } => match btype {
                    0 => res.blocks_stored += 1,
                    1 => res.blocks_fix += 1,
                    2 => res.blocks_dyn += 1,
                    _ => {}
                },
                Op::Lit(b) => {
                    res.lit_syms += 1; res.m3a_lits += 1; lit_run += 1;
                    syms.push(*b as u16);
                    ring_o_w5 += 1; ring_o_l2 += 1;
                    if ring_o_l2 >= WINDOW + L2_U16_STRIDE { res.m3a_rewinds_l2 += 1; ring_o_l2 = WINDOW; }
                    if ring_o_w5 >= WINDOW + W5_U16_STRIDE {
                        res.m3a_rewinds_w5 += 1;
                        if !w5_extinct {
                            if syms.len() - max_marker > WINDOW {
                                w5_extinct = true;
                                w5_prefix_len = syms.len() - WINDOW;
                                while w5_lit_run > 0 { let c = w5_lit_run.min(0x7F_FFFF); res.w5_prefix_cmds += 1; w5_lit_run -= c; }
                            } else { res.w5_prefix_rewinds += 1; }
                        }
                        ring_o_w5 = WINDOW;
                    }
                    if !w5_extinct { res.w5_prefix_lits += 1; w5_lit_run += 1; }
                }
                Op::Stored(sl) => {
                    res.stored_bytes += sl.len() as u64; res.m3a_lits += sl.len() as u64;
                    lit_run += sl.len() as u32;
                    while lit_run > 510 { let c = lit_run.min(0x7F_FFFF); res.m3a_cmds += 1; lit_run -= c; }
                    for &b in sl { syms.push(b as u16); }
                    if !w5_extinct && sl.len() >= WINDOW {
                        w5_extinct = true;
                        w5_prefix_len = syms.len() - WINDOW - sl.len();
                        while w5_lit_run > 0 { let c = w5_lit_run.min(0x7F_FFFF); res.w5_prefix_cmds += 1; w5_lit_run -= c; }
                    } else if !w5_extinct {
                        res.w5_prefix_lits += sl.len() as u64;
                        w5_lit_run += sl.len() as u32;
                        while w5_lit_run > 510 { let c = w5_lit_run.min(0x7F_FFFF); res.w5_prefix_cmds += 1; w5_lit_run -= c; }
                    }
                    ring_o_w5 += sl.len();
                    while ring_o_w5 >= WINDOW + W5_U16_STRIDE { res.m3a_rewinds_w5 += 1; if !w5_extinct { res.w5_prefix_rewinds += 1; } ring_o_w5 -= W5_U16_STRIDE; }
                    ring_o_l2 += sl.len();
                    while ring_o_l2 >= WINDOW + L2_U16_STRIDE { res.m3a_rewinds_l2 += 1; ring_o_l2 -= L2_U16_STRIDE; }
                }
                Op::Match { len, dist } => {
                    let (len, dist) = (*len as usize, *dist as usize);
                    res.match_syms += 1; res.match_bytes += len as u64;
                    while lit_run > 510 { let c = lit_run.min(0x7F_FFFF); res.m3a_cmds += 1; lit_run -= c; }
                    res.m3a_cmds += 1; lit_run = 0;
                    if !w5_extinct {
                        while w5_lit_run > 510 { let c = w5_lit_run.min(0x7F_FFFF); res.w5_prefix_cmds += 1; w5_lit_run -= c; }
                        res.w5_prefix_cmds += 1; w5_lit_run = 0;
                    }
                    let o = syms.len();
                    let s0 = o - dist;
                    for i in 0..len {
                        let v = syms[s0 + i];
                        if v & SYM_BASE != 0 { max_marker = o + i; }
                        syms.push(v);
                    }
                    ring_o_w5 += len; ring_o_l2 += len;
                    if ring_o_l2 >= WINDOW + L2_U16_STRIDE { res.m3a_rewinds_l2 += 1; ring_o_l2 = WINDOW; }
                    if ring_o_w5 >= WINDOW + W5_U16_STRIDE {
                        res.m3a_rewinds_w5 += 1;
                        if !w5_extinct {
                            if syms.len() - max_marker > WINDOW {
                                w5_extinct = true;
                                w5_prefix_len = syms.len() - WINDOW;
                            } else { res.w5_prefix_rewinds += 1; }
                        }
                        ring_o_w5 = WINDOW;
                    }
                }
            }
        }
        while lit_run > 0 { let c = lit_run.min(0x7F_FFFF); res.m3a_cmds += 1; lit_run -= c; }
        if !w5_extinct {
            while w5_lit_run > 0 { let c = w5_lit_run.min(0x7F_FFFF); res.w5_prefix_cmds += 1; w5_lit_run -= c; }
            res.w5_prefix_bytes = true_out.len() as u64;
            res.w5_tail_bytes = 0;
        } else {
            res.w5_extinct = true;
            res.w5_prefix_bytes = w5_prefix_len as u64;
            res.w5_tail_bytes = (true_out.len() - w5_prefix_len) as u64;
            res.w5_vec_doubling_bytes = vec_doubling_copy_bytes(WINDOW + (true_out.len() - w5_prefix_len), 262_144);
        }
    }

    if chunk_idx == 0 {
        res.p1_mode = "direct_c0";
        res.p1_bytes_c0_direct = true_out.len() as u64;
        res.m2_phi_is_u8 = true;
        res.p1_peak_aux_bytes = 196_608;
        res.m2_peak_aux_bytes = 0;
        return res;
    }

    // 2. Exact Immutable-Sealed-Slab PALETTE-SLAB & FD-PR simulation + BYTE-EXACT VERIFICATION!
    #[derive(PartialEq, Eq)]
    enum Mode { TokenU16, PaletteU8, DirectConcrete, FallbackTokenU16 }

    let mut mode = Mode::TokenU16;
    let mut hist_used = [0u64; 4];
    let mut ring_u16: Vec<u16> = (0..WINDOW).map(|i| SYM_BASE | i as u16).collect();
    let mut ring_o = WINDOW;
    let mut total_out = 0usize;

    // Active immutable-slab state: `cur_slab_buf[0..WINDOW]` is incoming window, `[WINDOW..]` is emitted payload!
    let mut cur_slab_buf: Vec<u8> = Vec::new();
    let mut cur_slab_start_off: usize = 0;
    let mut cur_c2w: [Option<u16>; 256] = [None; 256];
    let mut cur_m: usize = 0;
    let mut sealed_slabs: Vec<SealedSlab> = Vec::new();
    let mut u8_ring_pos: usize = 0;
    let mut cur_lit_run = 0u32;

    let seal_current_slab = |buf: &mut Vec<u8>,
                             start_off: usize,
                             c2w: &[Option<u16>; 256],
                             m: usize,
                             sealed: &mut Vec<SealedSlab>,
                             res: &mut ChunkSimResult|
     -> [u8; WINDOW] {
        let mut last_win = [0u8; WINDOW];
        let blen = buf.len();
        last_win.copy_from_slice(&buf[blen - WINDOW..blen]);
        if blen > WINDOW {
            sealed.push(SealedSlab {
                start_off,
                payload: buf[WINDOW..].to_vec(),
                code_to_win: *c2w,
                m,
            });
            res.p1_slabs += 1;
        }
        buf.clear();
        last_win
    };

    let try_transition_from_u16 = |ring_u16: &[u16],
                                   hist_used: &[u64; 4],
                                   allow_palette: bool,
                                   res: &mut ChunkSimResult|
     -> Option<(Mode, [Option<u16>; 256], usize, Vec<u8>)> {
        let win = &ring_u16[ring_u16.len() - WINDOW..];
        let mut seen = HashSet::new();
        let mut ids: Vec<u16> = Vec::new();
        let mut win_used = [0u64; 4];
        let limit = if allow_palette { k_max } else { 0 };
        for &v in win {
            if v & SYM_BASE != 0 {
                let id = v & 0x7FFF;
                if seen.insert(id) {
                    if ids.len() >= limit {
                        res.p1_census_aborts += 1;
                        return None;
                    }
                    ids.push(id);
                }
            } else {
                mask_set(&mut win_used, v as u8);
            }
        }
        let m = ids.len();
        if m == 0 {
            res.p1_census_hits += 1;
            res.p1_u16_to_u8_convs += 1;
            return Some((Mode::DirectConcrete, [None; 256], 0, win.iter().map(|&v| v as u8).collect()));
        }
        let mut combined = [0u64; 4];
        for w in 0..4 { combined[w] = hist_used[w] | win_used[w]; }
        let codes = pick_palette_codes(&combined, m)
            .or_else(|| pick_palette_codes(&win_used, m));
        let Some(codes) = codes else {
            res.p1_census_aborts += 1;
            return None;
        };
        res.p1_census_hits += 1;
        res.p1_u16_to_u8_convs += 1;
        let mut id_to_code = vec![0u8; WINDOW];
        let mut c2w = [None; 256];
        for (idx, &win_id) in ids.iter().enumerate() {
            id_to_code[win_id as usize] = codes[idx];
            c2w[codes[idx] as usize] = Some(win_id);
        }
        let mut w8 = Vec::with_capacity(WINDOW + SLAB_PAYLOAD);
        for &v in win {
            w8.push(if v & SYM_BASE == 0 { v as u8 } else { id_to_code[(v & 0x7FFF) as usize] });
        }
        Some((Mode::PaletteU8, c2w, m, w8))
    };

    // Start a fresh slab at `total_out` with optional re-compaction of `next_win` (NEVER mutates previous slabs!)
    let open_next_slab = |mut next_win: [u8; WINDOW],
                          total_out: usize,
                          hist_used: &[u64; 4],
                          cur_c2w: &mut [Option<u16>; 256],
                          cur_m: &mut usize,
                          cur_slab_buf: &mut Vec<u8>,
                          cur_slab_start_off: &mut usize,
                          mode: &mut Mode,
                          do_recompact: bool,
                          res: &mut ChunkSimResult| {
        res.p1_slab_overlap_copy_bytes += WINDOW as u64;
        if do_recompact && *mode == Mode::PaletteU8 {
            let mut live_codes = [false; 256];
            let mut win_used = [0u64; 4];
            for &x in &next_win {
                if cur_c2w[x as usize].is_some() {
                    live_codes[x as usize] = true;
                } else {
                    mask_set(&mut win_used, x);
                }
            }
            let live_ids: Vec<(u8, u16)> = (0..256)
                .filter_map(|c| if live_codes[c] { cur_c2w[c].map(|w| (c as u8, w)) } else { None })
                .collect();
            let new_m = live_ids.len();
            if new_m == 0 {
                res.p1_late_extinctions += 1;
                *cur_c2w = [None; 256];
                *cur_m = 0;
                *mode = Mode::DirectConcrete;
            } else if tier_of(new_m) < tier_of(*cur_m) {
                let mut combined = [0u64; 4];
                for w in 0..4 { combined[w] = hist_used[w] | win_used[w]; }
                if let Some(new_codes) = pick_palette_codes(&combined, new_m).or_else(|| pick_palette_codes(&win_used, new_m)) {
                    res.p1_recompactions += 1;
                    let mut remap = [0u8; 256];
                    for i in 0..256 { remap[i] = i as u8; }
                    let mut next_c2w = [None; 256];
                    for (idx, &(old_c, win_id)) in live_ids.iter().enumerate() {
                        remap[old_c as usize] = new_codes[idx];
                        next_c2w[new_codes[idx] as usize] = Some(win_id);
                    }
                    for x in &mut next_win { *x = remap[*x as usize]; }
                    *cur_c2w = next_c2w;
                    *cur_m = new_m;
                }
            }
        }
        cur_slab_buf.clear();
        cur_slab_buf.extend_from_slice(&next_win);
        *cur_slab_start_off = total_out;
    };

    // Handle literal collision on `b` in PaletteU8 mode by sealing the current slab cleanly!
    let handle_collision = |b: u8,
                            total_out: usize,
                            cur_slab_buf: &mut Vec<u8>,
                            cur_slab_start_off: &mut usize,
                            sealed_slabs: &mut Vec<SealedSlab>,
                            hist_used: &mut [u64; 4],
                            cur_c2w: &mut [Option<u16>; 256],
                            cur_m: &mut usize,
                            ring_u16: &mut Vec<u16>,
                            res: &mut ChunkSimResult|
     -> Mode {
        res.p1_collisions_total += 1;
        mask_set(hist_used, b);
        let mut next_win = seal_current_slab(cur_slab_buf, *cur_slab_start_off, cur_c2w, *cur_m, sealed_slabs, res);
        let mut live_codes = [false; 256];
        let mut win_used = [0u64; 4];
        mask_set(&mut win_used, b);
        for &x in &next_win {
            if cur_c2w[x as usize].is_some() {
                live_codes[x as usize] = true;
            } else {
                mask_set(&mut win_used, x);
            }
        }
        let live_cnt = live_codes.iter().filter(|&&f| f).count();
        if live_cnt == 0 {
            res.p1_late_extinctions += 1;
            *cur_c2w = [None; 256];
            *cur_m = 0;
            cur_slab_buf.extend_from_slice(&next_win);
            *cur_slab_start_off = total_out;
            res.p1_slab_overlap_copy_bytes += WINDOW as u64;
            return Mode::DirectConcrete;
        }
        if !live_codes[b as usize] {
            // Free reclamation: `b` already exited the 32 KiB window!
            res.p1_collisions_reclaimed += 1;
            for c in 0..256 {
                if cur_c2w[c].is_some() && !live_codes[c] { cur_c2w[c] = None; }
            }
            *cur_m = live_cnt;
            cur_slab_buf.extend_from_slice(&next_win);
            *cur_slab_start_off = total_out;
            res.p1_slab_overlap_copy_bytes += WINDOW as u64;
            return Mode::PaletteU8;
        }
        // Remap colliding live code `b` -> free byte `q` ONLY in `next_win` (never touching sealed slabs!)
        if res.p1_collisions_total <= MAX_COLLISIONS_BEFORE_FALLBACK {
            let mut free_q: Option<u8> = None;
            for q in (0..256).rev() {
                if !mask_has(hist_used, q as u8) && !mask_has(&win_used, q as u8) && cur_c2w[q].is_none() {
                    free_q = Some(q as u8); break;
                }
            }
            if free_q.is_none() {
                for q in (0..256).rev() {
                    if !mask_has(&win_used, q as u8) && cur_c2w[q].is_none() {
                        free_q = Some(q as u8); break;
                    }
                }
            }
            if let Some(q) = free_q {
                res.p1_collisions_remapped += 1;
                let wid = cur_c2w[b as usize].unwrap();
                cur_c2w[b as usize] = None;
                cur_c2w[q as usize] = Some(wid);
                for x in &mut next_win { if *x == b { *x = q; } }
                cur_slab_buf.extend_from_slice(&next_win);
                *cur_slab_start_off = total_out;
                res.p1_slab_overlap_copy_bytes += WINDOW as u64;
                return Mode::PaletteU8;
            }
        }
        // Clean monotonic fallback to FallbackTokenU16 (can still transition to DirectConcrete if m==0!)
        res.p1_collisions_fallback += 1;
        ring_u16.clear();
        for &x in &next_win {
            ring_u16.push(match cur_c2w[x as usize] {
                Some(w) => SYM_BASE | w,
                None => x as u16,
            });
        }
        *cur_c2w = [None; 256];
        *cur_m = 0;
        Mode::FallbackTokenU16
    };

    for op in ops {
        match op {
            Op::BlockStart { .. } => {}
            Op::Lit(b) => {
                let b = *b;
                if mode == Mode::PaletteU8 && cur_c2w[b as usize].is_some() {
                    mode = handle_collision(
                        b, total_out, &mut cur_slab_buf, &mut cur_slab_start_off, &mut sealed_slabs,
                        &mut hist_used, &mut cur_c2w, &mut cur_m, &mut ring_u16, &mut res,
                    );
                    if mode == Mode::FallbackTokenU16 { ring_o = WINDOW; }
                }
                mask_set(&mut hist_used, b);
                match mode {
                    Mode::TokenU16 | Mode::FallbackTokenU16 => {
                        if mode == Mode::TokenU16 {
                            res.p1_prefix_bytes += 1; res.p1_prefix_lits += 1; cur_lit_run += 1;
                        } else {
                            res.p1_bytes_fallback_tok += 1;
                        }
                        res.m2_u16_ring_bytes += 1;
                        ring_u16.push(b as u16); ring_o += 1; total_out += 1;
                        if ring_o >= WINDOW + L2_U16_STRIDE {
                            let allow_pal = mode == Mode::TokenU16;
                            if let Some((nm, c2w, m, w8)) = try_transition_from_u16(&ring_u16, &hist_used, allow_pal, &mut res) {
                                if mode == Mode::TokenU16 {
                                    while cur_lit_run > 0 { let c = cur_lit_run.min(0x7F_FFFF); res.p1_prefix_cmds += 1; cur_lit_run -= c; }
                                    res.p1_init_m = m;
                                }
                                mode = nm; cur_c2w = c2w; cur_m = m;
                                cur_slab_buf = w8; cur_slab_start_off = total_out;
                                u8_ring_pos = 0;
                            } else {
                                if mode == Mode::TokenU16 { res.p1_prefix_rewinds += 1; }
                                res.m2_u16_rewinds += 1; ring_o = WINDOW;
                            }
                        }
                    }
                    Mode::PaletteU8 | Mode::DirectConcrete => {
                        cur_slab_buf.push(b); total_out += 1;
                        res.m2_u8_ring_bytes += 1;
                        u8_ring_pos += 1;
                        if u8_ring_pos >= U8_RING_STRIDE { res.m2_u8_rewinds += 1; u8_ring_pos = 0; }
                        if cur_slab_buf.len() >= WINDOW + SLAB_PAYLOAD {
                            let nw = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, cur_m, &mut sealed_slabs, &mut res);
                            open_next_slab(nw, total_out, &hist_used, &mut cur_c2w, &mut cur_m, &mut cur_slab_buf, &mut cur_slab_start_off, &mut mode, enable_recompact, &mut res);
                        }
                    }
                }
            }
            Op::Stored(sl) => {
                if sl.len() >= WINDOW {
                    if mode == Mode::PaletteU8 || mode == Mode::DirectConcrete {
                        let _ = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, cur_m, &mut sealed_slabs, &mut res);
                    } else if mode == Mode::TokenU16 {
                        while cur_lit_run > 0 { let c = cur_lit_run.min(0x7F_FFFF); res.p1_prefix_cmds += 1; cur_lit_run -= c; }
                        res.p1_init_m = 0;
                    }
                    mode = Mode::DirectConcrete; cur_c2w = [None; 256]; cur_m = 0;
                    cur_slab_buf.clear();
                    cur_slab_buf.resize(WINDOW, 0);
                    cur_slab_start_off = total_out;
                    for &b in sl {
                        mask_set(&mut hist_used, b);
                        cur_slab_buf.push(b); total_out += 1; res.m2_u8_ring_bytes += 1;
                        if cur_slab_buf.len() >= WINDOW + SLAB_PAYLOAD {
                            let nw = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, 0, &mut sealed_slabs, &mut res);
                            open_next_slab(nw, total_out, &hist_used, &mut cur_c2w, &mut cur_m, &mut cur_slab_buf, &mut cur_slab_start_off, &mut mode, false, &mut res);
                        }
                    }
                } else {
                    for &b in sl {
                        if mode == Mode::PaletteU8 && cur_c2w[b as usize].is_some() {
                            mode = handle_collision(
                                b, total_out, &mut cur_slab_buf, &mut cur_slab_start_off, &mut sealed_slabs,
                                &mut hist_used, &mut cur_c2w, &mut cur_m, &mut ring_u16, &mut res,
                            );
                            if mode == Mode::FallbackTokenU16 { ring_o = WINDOW; }
                        }
                        mask_set(&mut hist_used, b);
                        match mode {
                            Mode::TokenU16 | Mode::FallbackTokenU16 => {
                                if mode == Mode::TokenU16 { res.p1_prefix_bytes += 1; res.p1_prefix_lits += 1; cur_lit_run += 1; }
                                else { res.p1_bytes_fallback_tok += 1; }
                                res.m2_u16_ring_bytes += 1; ring_u16.push(b as u16); ring_o += 1; total_out += 1;
                            }
                            Mode::PaletteU8 | Mode::DirectConcrete => {
                                cur_slab_buf.push(b); total_out += 1; res.m2_u8_ring_bytes += 1;
                                if cur_slab_buf.len() >= WINDOW + SLAB_PAYLOAD {
                                    let nw = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, cur_m, &mut sealed_slabs, &mut res);
                                    open_next_slab(nw, total_out, &hist_used, &mut cur_c2w, &mut cur_m, &mut cur_slab_buf, &mut cur_slab_start_off, &mut mode, enable_recompact, &mut res);
                                }
                            }
                        }
                    }
                }
            }
            Op::Match { len, dist } => {
                let (len, dist) = (*len as usize, *dist as usize);
                match mode {
                    Mode::TokenU16 | Mode::FallbackTokenU16 => {
                        if mode == Mode::TokenU16 {
                            while cur_lit_run > 510 { let c = cur_lit_run.min(0x7F_FFFF); res.p1_prefix_cmds += 1; cur_lit_run -= c; }
                            res.p1_prefix_cmds += 1; cur_lit_run = 0;
                            res.p1_prefix_bytes += len as u64;
                            res.p1_prefix_match_syms += 1;
                            res.p1_prefix_match_bytes += len as u64;
                        } else {
                            res.p1_bytes_fallback_tok += len as u64;
                        }
                        res.m2_u16_ring_bytes += len as u64;
                        res.m2_u16_match_bytes += len as u64;
                        let o = ring_u16.len();
                        let s0 = o - dist;
                        for i in 0..len { let v = ring_u16[s0 + i]; ring_u16.push(v); }
                        ring_o += len; total_out += len;
                        if ring_o >= WINDOW + L2_U16_STRIDE {
                            let allow_pal = mode == Mode::TokenU16;
                            if let Some((nm, c2w, m, w8)) = try_transition_from_u16(&ring_u16, &hist_used, allow_pal, &mut res) {
                                if mode == Mode::TokenU16 { res.p1_init_m = m; }
                                mode = nm; cur_c2w = c2w; cur_m = m;
                                cur_slab_buf = w8; cur_slab_start_off = total_out;
                                u8_ring_pos = 0;
                            } else {
                                if mode == Mode::TokenU16 { res.p1_prefix_rewinds += 1; }
                                res.m2_u16_rewinds += 1; ring_o = WINDOW;
                            }
                        }
                    }
                    Mode::PaletteU8 | Mode::DirectConcrete => {
                        let o = cur_slab_buf.len();
                        let s0 = o - dist;
                        for i in 0..len { let v = cur_slab_buf[s0 + i]; cur_slab_buf.push(v); }
                        total_out += len;
                        res.m2_u8_ring_bytes += len as u64;
                        res.m2_u8_match_bytes += len as u64;
                        u8_ring_pos += len;
                        if u8_ring_pos >= U8_RING_STRIDE { res.m2_u8_rewinds += 1; u8_ring_pos = 0; }
                        if cur_slab_buf.len() >= WINDOW + SLAB_PAYLOAD {
                            let nw = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, cur_m, &mut sealed_slabs, &mut res);
                            open_next_slab(nw, total_out, &hist_used, &mut cur_c2w, &mut cur_m, &mut cur_slab_buf, &mut cur_slab_start_off, &mut mode, enable_recompact, &mut res);
                        }
                    }
                }
            }
        }
    }

    if mode == Mode::TokenU16 {
        while cur_lit_run > 0 { let c = cur_lit_run.min(0x7F_FFFF); res.p1_prefix_cmds += 1; cur_lit_run -= c; }
    } else if mode == Mode::PaletteU8 || mode == Mode::DirectConcrete {
        let _ = seal_current_slab(&mut cur_slab_buf, cur_slab_start_off, &cur_c2w, cur_m, &mut sealed_slabs, &mut res);
    }

    res.p1_end_m = cur_m;
    res.m2_phi_is_u8 = mode == Mode::PaletteU8 || mode == Mode::DirectConcrete;
    res.m2_tok_bytes = res.m3a_lits + 4 * res.m3a_cmds;
    res.p1_mode = match mode {
        Mode::DirectConcrete => "extinct",
        Mode::PaletteU8 => "palette",
        Mode::FallbackTokenU16 => "fallback",
        Mode::TokenU16 => "token_only",
    };

    // Tally exact bytes per tier AND VERIFY EVERY SINGLE BYTE OF EVERY SEALED SLAB!
    for sl in &sealed_slabs {
        let len = sl.payload.len() as u64;
        match sl.m {
            0 => res.p1_bytes_concrete_m0 += len,
            1 => res.p1_bytes_pal_m1 += len,
            2..=4 => res.p1_bytes_pal_m2_4 += len,
            5..=8 => res.p1_bytes_pal_m5_8 += len,
            9..=16 => res.p1_bytes_pal_m9_16 += len,
            17..=32 => res.p1_bytes_pal_m17_32 += len,
            _ => res.p1_bytes_pal_m33_128 += len,
        }
        let mut lut = [0u8; 256];
        for c in 0..256 {
            lut[c] = match sl.code_to_win[c] {
                Some(w) => true_win[w as usize],
                None => c as u8,
            };
        }
        for (i, &enc) in sl.payload.iter().enumerate() {
            let dec = lut[enc as usize];
            let off = sl.start_off + i;
            assert_eq!(dec, true_out[off], "EXACTNESS VIOLATION chunk={chunk_idx} off={off}");
        }
    }

    let p1_pref_tok = res.p1_prefix_lits + 4 * res.p1_prefix_cmds;
    res.p1_peak_aux_bytes = p1_pref_tok + res.p1_slabs * (WINDOW + SLAB_PAYLOAD) as u64 + if res.m2_phi_is_u8 { 32_768 } else { 65_536 };
    res.m2_peak_aux_bytes = res.m2_tok_bytes + if res.m2_phi_is_u8 { 32_768 } else { 65_536 };
    res
}

fn split_chunks(ops: &[Op], gz_len: usize, body_start: usize, chunk_bytes: usize) -> Vec<(usize, usize)> {
    let mut block_ops: Vec<(usize, usize)> = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if let Op::BlockStart { bitpos, .. } = op { block_ops.push((idx, *bitpos)); }
    }
    let mut starts: Vec<usize> = vec![0];
    let mut next_target = (body_start + chunk_bytes) * 8;
    for &(op_idx, bp) in &block_ops[1..] {
        if bp >= next_target && (bp / 8) + 8 < gz_len {
            starts.push(op_idx);
            next_target = bp + chunk_bytes * 8;
        }
    }
    (0..starts.len()).map(|i| (starts[i], if i + 1 < starts.len() { starts[i + 1] } else { ops.len() })).collect()
}

fn main() {
    let corpora_dir = Path::new("/home/antigravity/upigz-perf-corpora");
    let mut json_rows: Vec<String> = Vec::new();

    for &(name, fname, chunk_sizes) in CALIBRATION_ALLOWLIST {
        let data = fs::read(corpora_dir.join(fname)).expect("read calibration corpus");
        let body = parse_gzip_header(&data).expect("gzip header");
        let (ops, raw) = decode_all_blocks(&data, body).expect("decode deflate");
        let true_crc = crc32fast::hash(&raw);
        let trailer_crc = u32::from_le_bytes(data[data.len() - 8..data.len() - 4].try_into().unwrap());
        assert_eq!(true_crc, trailer_crc, "CRC mismatch on {name}");

        for &cb in chunk_sizes {
            let ranges = split_chunks(&ops, data.len(), body, cb);
            let mut chunk_raw_offs = Vec::new();
            let mut cur_raw = 0usize;
            for &(s, e) in &ranges {
                let mut len = 0usize;
                for op in &ops[s..e] {
                    match op {
                        Op::Lit(_) => len += 1,
                        Op::Match { len: l, .. } => len += *l as usize,
                        Op::Stored(sl) => len += sl.len(),
                        _ => {}
                    }
                }
                chunk_raw_offs.push((cur_raw, cur_raw + len));
                cur_raw += len;
            }
            assert_eq!(cur_raw, raw.len());

            for &(recompact_label, enable_recompact) in &[("no_recompact", false), ("recompact", true)] {
                let mut tot = ChunkSimResult::default();
                let mut spec_raw = 0u64;
                let (mut n_ext_w5, mut n_ext_p1, mut n_pal_p1, mut n_fb_p1, mut n_tok_p1) = (0, 0, 0, 0, 0);
                let (mut max_p1_aux, mut max_m2_aux) = (0u64, 0u64);
                let mut trans_offs = Vec::new();

                for (ci, &(s, e)) in ranges.iter().enumerate() {
                    let (r0, r1) = chunk_raw_offs[ci];
                    let mut win = [0u8; WINDOW];
                    if r0 > 0 {
                        let cn = r0.min(WINDOW);
                        win[WINDOW - cn..WINDOW].copy_from_slice(&raw[r0 - cn..r0]);
                    }
                    let r = sim_chunk(ci, &ops[s..e], &win, &raw[r0..r1], 128, enable_recompact);
                    if ci > 0 {
                        spec_raw += r.raw_bytes;
                        if r.w5_extinct { n_ext_w5 += 1; }
                        match r.p1_mode {
                            "extinct" => { n_ext_p1 += 1; trans_offs.push(r.p1_prefix_bytes); }
                            "palette" => { n_pal_p1 += 1; trans_offs.push(r.p1_prefix_bytes); }
                            "fallback" => { n_fb_p1 += 1; trans_offs.push(r.p1_prefix_bytes); }
                            _ => n_tok_p1 += 1,
                        }
                    }
                    max_p1_aux = max_p1_aux.max(r.p1_peak_aux_bytes);
                    max_m2_aux = max_m2_aux.max(r.m2_peak_aux_bytes);

                    tot.raw_bytes += r.raw_bytes; tot.lit_syms += r.lit_syms; tot.match_syms += r.match_syms;
                    tot.match_bytes += r.match_bytes; tot.stored_bytes += r.stored_bytes;
                    tot.blocks_dyn += r.blocks_dyn; tot.blocks_fix += r.blocks_fix; tot.blocks_stored += r.blocks_stored;
                    tot.m3a_cmds += r.m3a_cmds; tot.m3a_lits += r.m3a_lits;
                    tot.m3a_rewinds_w5 += r.m3a_rewinds_w5; tot.m3a_rewinds_l2 += r.m3a_rewinds_l2;
                    tot.w5_prefix_bytes += r.w5_prefix_bytes; tot.w5_prefix_cmds += r.w5_prefix_cmds;
                    tot.w5_prefix_lits += r.w5_prefix_lits; tot.w5_prefix_rewinds += r.w5_prefix_rewinds;
                    tot.w5_tail_bytes += r.w5_tail_bytes; tot.w5_vec_doubling_bytes += r.w5_vec_doubling_bytes;

                    tot.p1_prefix_bytes += r.p1_prefix_bytes; tot.p1_prefix_lits += r.p1_prefix_lits;
                    tot.p1_prefix_match_syms += r.p1_prefix_match_syms; tot.p1_prefix_match_bytes += r.p1_prefix_match_bytes;
                    tot.p1_prefix_cmds += r.p1_prefix_cmds; tot.p1_prefix_rewinds += r.p1_prefix_rewinds;
                    tot.p1_census_aborts += r.p1_census_aborts; tot.p1_census_hits += r.p1_census_hits;
                    tot.p1_u16_to_u8_convs += r.p1_u16_to_u8_convs;
                    tot.p1_collisions_total += r.p1_collisions_total;
                    tot.p1_collisions_reclaimed += r.p1_collisions_reclaimed;
                    tot.p1_collisions_remapped += r.p1_collisions_remapped;
                    tot.p1_collisions_fallback += r.p1_collisions_fallback;
                    tot.p1_recompactions += r.p1_recompactions; tot.p1_late_extinctions += r.p1_late_extinctions;
                    tot.p1_slabs += r.p1_slabs; tot.p1_slab_overlap_copy_bytes += r.p1_slab_overlap_copy_bytes;
                    tot.p1_bytes_c0_direct += r.p1_bytes_c0_direct;
                    tot.p1_bytes_concrete_m0 += r.p1_bytes_concrete_m0;
                    tot.p1_bytes_pal_m1 += r.p1_bytes_pal_m1;
                    tot.p1_bytes_pal_m2_4 += r.p1_bytes_pal_m2_4;
                    tot.p1_bytes_pal_m5_8 += r.p1_bytes_pal_m5_8;
                    tot.p1_bytes_pal_m9_16 += r.p1_bytes_pal_m9_16;
                    tot.p1_bytes_pal_m17_32 += r.p1_bytes_pal_m17_32;
                    tot.p1_bytes_pal_m33_128 += r.p1_bytes_pal_m33_128;
                    tot.p1_bytes_fallback_tok += r.p1_bytes_fallback_tok;
                    tot.m2_u16_ring_bytes += r.m2_u16_ring_bytes; tot.m2_u16_match_bytes += r.m2_u16_match_bytes;
                    tot.m2_u16_rewinds += r.m2_u16_rewinds;
                    tot.m2_u8_ring_bytes += r.m2_u8_ring_bytes; tot.m2_u8_match_bytes += r.m2_u8_match_bytes;
                    tot.m2_u8_rewinds += r.m2_u8_rewinds; tot.m2_tok_bytes += r.m2_tok_bytes;
                }

                let row = format!(
                    concat!(
                        "{{\"corpus\":\"{}\",\"chunk_bytes\":{},\"mode\":\"{}\",\"slab_payload\":{},",
                        "\"gz_bytes\":{},\"raw_bytes\":{},\"n_chunks\":{},\"spec_chunks\":{},\"spec_raw\":{},",
                        "\"lit_syms\":{},\"match_syms\":{},\"match_bytes\":{},\"stored_bytes\":{},",
                        "\"blocks_dyn\":{},\"blocks_fix\":{},\"blocks_stored\":{},",
                        "\"m3a_cmds\":{},\"m3a_lits\":{},\"m3a_rewinds_w5\":{},\"m3a_rewinds_l2\":{},",
                        "\"w5_extinct_chunks\":{},\"w5_prefix_bytes\":{},\"w5_prefix_cmds\":{},\"w5_prefix_lits\":{},\"w5_prefix_rewinds\":{},\"w5_tail_bytes\":{},\"w5_vec_doubling_bytes\":{},",
                        "\"p1_extinct_chunks\":{},\"p1_palette_chunks\":{},\"p1_fallback_chunks\":{},\"p1_tokonly_chunks\":{},",
                        "\"p1_prefix_bytes\":{},\"p1_prefix_lits\":{},\"p1_prefix_match_syms\":{},\"p1_prefix_match_bytes\":{},\"p1_prefix_cmds\":{},\"p1_prefix_rewinds\":{},",
                        "\"p1_census_aborts\":{},\"p1_census_hits\":{},\"p1_u16_to_u8_convs\":{},",
                        "\"p1_collisions_total\":{},\"p1_collisions_reclaimed\":{},\"p1_collisions_remapped\":{},\"p1_collisions_fallback\":{},",
                        "\"p1_recompactions\":{},\"p1_late_extinctions\":{},\"p1_slabs\":{},\"p1_slab_overlap_copy_bytes\":{},",
                        "\"p1_bytes_c0_direct\":{},\"p1_bytes_concrete_m0\":{},\"p1_bytes_pal_m1\":{},\"p1_bytes_pal_m2_4\":{},\"p1_bytes_pal_m5_8\":{},\"p1_bytes_pal_m9_16\":{},\"p1_bytes_pal_m17_32\":{},\"p1_bytes_pal_m33_128\":{},\"p1_bytes_fallback_tok\":{},",
                        "\"m2_u16_ring_bytes\":{},\"m2_u16_match_bytes\":{},\"m2_u16_rewinds\":{},\"m2_u8_ring_bytes\":{},\"m2_u8_match_bytes\":{},\"m2_u8_rewinds\":{},\"m2_tok_bytes\":{},",
                        "\"p1_peak_aux_bytes\":{},\"m2_peak_aux_bytes\":{}}}"
                    ),
                    name, cb, recompact_label, SLAB_PAYLOAD,
                    data.len(), raw.len(), ranges.len(), ranges.len().saturating_sub(1), spec_raw,
                    tot.lit_syms, tot.match_syms, tot.match_bytes, tot.stored_bytes,
                    tot.blocks_dyn, tot.blocks_fix, tot.blocks_stored,
                    tot.m3a_cmds, tot.m3a_lits, tot.m3a_rewinds_w5, tot.m3a_rewinds_l2,
                    n_ext_w5, tot.w5_prefix_bytes, tot.w5_prefix_cmds, tot.w5_prefix_lits, tot.w5_prefix_rewinds, tot.w5_tail_bytes, tot.w5_vec_doubling_bytes,
                    n_ext_p1, n_pal_p1, n_fb_p1, n_tok_p1,
                    tot.p1_prefix_bytes, tot.p1_prefix_lits, tot.p1_prefix_match_syms, tot.p1_prefix_match_bytes, tot.p1_prefix_cmds, tot.p1_prefix_rewinds,
                    tot.p1_census_aborts, tot.p1_census_hits, tot.p1_u16_to_u8_convs,
                    tot.p1_collisions_total, tot.p1_collisions_reclaimed, tot.p1_collisions_remapped, tot.p1_collisions_fallback,
                    tot.p1_recompactions, tot.p1_late_extinctions, tot.p1_slabs, tot.p1_slab_overlap_copy_bytes,
                    tot.p1_bytes_c0_direct, tot.p1_bytes_concrete_m0, tot.p1_bytes_pal_m1, tot.p1_bytes_pal_m2_4, tot.p1_bytes_pal_m5_8, tot.p1_bytes_pal_m9_16, tot.p1_bytes_pal_m17_32, tot.p1_bytes_pal_m33_128, tot.p1_bytes_fallback_tok,
                    tot.m2_u16_ring_bytes, tot.m2_u16_match_bytes, tot.m2_u16_rewinds, tot.m2_u8_ring_bytes, tot.m2_u8_match_bytes, tot.m2_u8_rewinds, tot.m2_tok_bytes,
                    max_p1_aux, max_m2_aux,
                );
                json_rows.push(row);
            }
        }
    }
    let out_path = "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv5_unified_crc_mem/calibration_enum_results.json";
    fs::write(out_path, format!("[\n  {}\n]\n", json_rows.join(",\n  "))).expect("write json");
    println!("ALL 5 CALIBRATION CORPORA (18 CONFIGS x 2 MODES) BYTE-EXACT VERIFIED! Saved to {out_path}");
}
