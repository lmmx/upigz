#![forbid(unsafe_code)]
//! Real-block LZ77 copy-ancestry, boundary-window, extinction, taint,
//! sentinel-byte, and backward-reachability census on calibration corpora.
//!
//! Strictly uses calibration corpora only (never touches validation splits).

use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;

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

#[derive(Clone)]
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
    // 15-bit direct lookup: (sym << 5) | len, 0 = invalid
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
        // Peek up to max_bits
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
        if pos + 2 > data.len() {
            return Err("trunc");
        }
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
    if pos >= data.len() {
        return Err("trunc");
    }
    Ok(pos)
}

#[derive(Clone, Debug)]
enum Op {
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
    BlockEnd { btype: u8, bitpos_after: usize },
}

fn decode_all_blocks(data: &[u8], body_start: usize) -> Result<(Vec<Op>, Vec<usize>, Vec<u8>), &'static str> {
    let mut br = BitReader::new(data, body_start * 8);
    let mut ops = Vec::new();
    let mut block_starts_bitpos = Vec::new();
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
        block_starts_bitpos.push(br.bitpos);
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)? as u8;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()? as usize;
                let nlen = br.read_u16_aligned()?;
                if (len as u16) != !nlen {
                    return Err("bad stored nlen");
                }
                let idx = br.bitpos >> 3;
                if idx + len > data.len() {
                    return Err("stored eof");
                }
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                raw.extend_from_slice(slice);
                ops.push(Op::Stored(slice.to_vec()));
                ops.push(Op::BlockEnd { btype: 0, bitpos_after: br.bitpos });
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
                        if ds >= 30 {
                            return Err("bad dist");
                        }
                        let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32)? as usize;
                        if dist > raw.len() {
                            return Err("dist > raw");
                        }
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
                ops.push(Op::BlockEnd { btype, bitpos_after: br.bitpos });
            }
            _ => return Err("btype 3"),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok((ops, block_starts_bitpos, raw))
}

#[derive(Default)]
struct ChunkStats {
    raw_bytes: u64,
    lit_syms: u64,
    match_syms: u64,
    match_bytes: u64,
    stored_bytes: u64,
    blocks_stored: u64,
    blocks_fixed: u64,
    blocks_dynamic: u64,
    token_cmds: u64,
    sentinel_cmds: u64,
    token_lit_bytes: u64,

    // Taint stats
    tainted_bytes: u64,
    matches_concrete: u64,
    matches_concrete_bytes: u64,
    matches_direct_win: u64,
    matches_direct_win_bytes: u64,
    matches_trans_all: u64,
    matches_trans_all_bytes: u64,
    matches_mixed: u64,
    matches_mixed_bytes: u64,
    matches_mixed_tainted_bytes: u64,

    // Positional buckets: [0..32K, 32..64K, 64..128K, 128..256K, 256..512K, 512K..1M, 1M..2M, 2M+]
    bucket_bytes: [u64; 8],
    bucket_tainted: [u64; 8],

    // Distance & length buckets for all vs tainted matches
    dist_bins_all: [u64; 6],     // <=32, <=256, <=1K, <=4K, <=16K, <=32K
    dist_bins_tainted: [u64; 6],
    len_bins_all: [u64; 5],      // <=8, <=16, <=32, <=64, >64
    len_bins_tainted: [u64; 5],

    // Coarse taint blocks for G in [16, 64, 256, 1024, 4096]
    coarse_total_blocks: [u64; 5],
    coarse_dirty_blocks: [u64; 5],
    coarse_match_hits: [u64; 5],

    // Extinction
    extinct_exact: bool,
    exact_extinct_off: u64,
    post_extinct_exact_bytes: u64,
    post_extinct_65k_bytes: u64,
    post_extinct_163k_bytes: u64,
    post_extinct_blk_bytes: u64,
    last_tainted_off: u64,

    // Phi & Ancestry
    phi_marker_slots: u64,
    phi_active_dom_unique: u64,
    chunk_active_dom_unique: u64,
    phi_affine_runs: u64,
    out_affine_runs: u64,
    out_marker_runs: u64,

    // Copy chain depth: 0(concrete), 1, 2, 3..4, 5..8, 9..16, >16
    depth_bins_out: [u64; 7],
    depth_bins_phi: [u64; 7],

    // Backward reachability of Phi_k
    phi_reach_bytes: u64,
    phi_reach_matches: u64,
    phi_reach_lits: u64,
    phi_earliest_from_end: u64,
    phi_reach_within_64k_frac: f64,
    phi_reach_within_128k_frac: f64,
    phi_reach_within_256k_frac: f64,

    // Rare / sentinel byte counts
    min_byte_count: u64,
    min_byte_val: u8,
    zero_byte_count: u64,
    ff_byte_count: u64,
    high_bit_count: u64,
    block_min_byte_sum: u64,

    // Matches that produce concrete bytes vs tainted matches; also how many concrete matches read from >max_marker_pos (watermark fast-path!)
    matches_above_watermark: u64,
    matches_above_watermark_bytes: u64,
    matches_below_watermark_but_concrete: u64,
}

fn bucket_idx(off: usize) -> usize {
    if off < 32_768 { 0 }
    else if off < 65_536 { 1 }
    else if off < 131_072 { 2 }
    else if off < 262_144 { 3 }
    else if off < 524_288 { 4 }
    else if off < 1_048_576 { 5 }
    else if off < 2_097_152 { 6 }
    else { 7 }
}

fn dist_bin(d: usize) -> usize {
    if d <= 32 { 0 }
    else if d <= 256 { 1 }
    else if d <= 1024 { 2 }
    else if d <= 4096 { 3 }
    else if d <= 16384 { 4 }
    else { 5 }
}

fn len_bin(l: usize) -> usize {
    if l <= 8 { 0 }
    else if l <= 16 { 1 }
    else if l <= 32 { 2 }
    else if l <= 64 { 3 }
    else { 4 }
}

fn depth_bin(d: u16) -> usize {
    match d {
        0 => 0,
        1 => 1,
        2 => 2,
        3..=4 => 3,
        5..=8 => 4,
        9..=16 => 5,
        _ => 6,
    }
}

fn analyze_spec_chunk(ops: &[Op]) -> ChunkStats {
    let mut st = ChunkStats::default();
    // Pre-size estimate
    let mut syms: Vec<u16> = Vec::with_capacity(WINDOW + 1_048_576);
    let mut depth: Vec<u16> = Vec::with_capacity(WINDOW + 1_048_576);
    // For backward reachability: producer tag per byte (u32::MAX = initial window, else op index)
    let mut prod_op: Vec<u32> = Vec::with_capacity(WINDOW + 1_048_576);
    let mut src_pos: Vec<u32> = Vec::with_capacity(WINDOW + 1_048_576); // for matches, exact source index in syms

    for i in 0..WINDOW {
        syms.push(SYM_BASE | (i as u16));
        depth.push(0);
        prod_op.push(u32::MAX);
        src_pos.push(u32::MAX);
    }

    let coarse_gs = [16usize, 64, 256, 1024, 4096];
    let mut coarse_dirty: [Vec<bool>; 5] = [
        vec![true; WINDOW / 16],
        vec![true; WINDOW / 64],
        vec![true; WINDOW / 256],
        vec![true; WINDOW / 1024],
        vec![true; WINDOW / 4096],
    ];

    let mut max_marker_pos: usize = WINDOW - 1; // index in `syms`
    let mut extinct_exact_off: Option<usize> = None;
    let mut extinct_65k_off: Option<usize> = None;
    let mut extinct_163k_off: Option<usize> = None;
    let mut extinct_blk_off: Option<usize> = None;
    let mut lit_run = 0u32;
    let mut byte_hist = [0u64; 256];
    let mut blk_hist = [0u64; 256];
    let mut blk_bytes = 0u64;

    let mut last_tainted_local: usize = 0;
    let mut any_tainted = false;

    for (op_idx, op) in ops.iter().enumerate() {
        match op {
            Op::Lit(b) => {
                let o = syms.len();
                let local = o - WINDOW;
                syms.push(*b as u16);
                depth.push(0);
                prod_op.push(op_idx as u32);
                src_pos.push(u32::MAX);

                st.lit_syms += 1;
                st.token_lit_bytes += 1;
                lit_run += 1;
                byte_hist[*b as usize] += 1;
                blk_hist[*b as usize] += 1;
                blk_bytes += 1;
                st.bucket_bytes[bucket_idx(local)] += 1;
                st.depth_bins_out[0] += 1;

                for (gi, &g) in coarse_gs.iter().enumerate() {
                    let bidx = o / g;
                    if bidx >= coarse_dirty[gi].len() {
                        coarse_dirty[gi].resize(bidx + 1, false);
                    }
                }
            }
            Op::Stored(slice) => {
                for &b in slice {
                    let o = syms.len();
                    let local = o - WINDOW;
                    syms.push(b as u16);
                    depth.push(0);
                    prod_op.push(op_idx as u32);
                    src_pos.push(u32::MAX);
                    byte_hist[b as usize] += 1;
                    blk_hist[b as usize] += 1;
                    blk_bytes += 1;
                    st.bucket_bytes[bucket_idx(local)] += 1;
                    st.depth_bins_out[0] += 1;
                    for (gi, &g) in coarse_gs.iter().enumerate() {
                        let bidx = o / g;
                        if bidx >= coarse_dirty[gi].len() {
                            coarse_dirty[gi].resize(bidx + 1, false);
                        }
                    }
                }
                st.stored_bytes += slice.len() as u64;
                st.token_lit_bytes += slice.len() as u64;
                lit_run += slice.len() as u32;
                while lit_run > 510 {
                    let c = lit_run.min(0x007F_FFFF);
                    st.token_cmds += 1;
                    st.sentinel_cmds += 1;
                    lit_run -= c;
                }
            }
            Op::Match { len, dist } => {
                let len = *len as usize;
                let dist = *dist as usize;
                let o = syms.len();
                let local = o - WINDOW;
                let s0 = o - dist;

                while lit_run > 510 {
                    let c = lit_run.min(0x007F_FFFF);
                    st.token_cmds += 1;
                    st.sentinel_cmds += 1;
                    lit_run -= c;
                }
                st.token_cmds += 1;
                lit_run = 0;

                st.match_syms += 1;
                st.match_bytes += len as u64;
                st.dist_bins_all[dist_bin(dist)] += 1;
                st.len_bins_all[len_bin(len)] += 1;

                // Check coarse dirty hit before writing
                for (gi, &g) in coarse_gs.iter().enumerate() {
                    let b_start = s0 / g;
                    let b_end = (s0 + len.min(dist) - 1) / g;
                    let mut hit = false;
                    for bi in b_start..=b_end {
                        if bi < coarse_dirty[gi].len() && coarse_dirty[gi][bi] {
                            hit = true;
                            break;
                        }
                    }
                    if hit {
                        st.coarse_match_hits[gi] += 1;
                    }
                }

                let above_wm = s0 > max_marker_pos;
                let mut tainted_in_match = 0usize;
                for i in 0..len {
                    let cur_o = o + i;
                    let cur_s = s0 + i;
                    let v = syms[cur_s];
                    let d = if v & SYM_BASE != 0 {
                        depth[cur_s].saturating_add(1)
                    } else {
                        0
                    };
                    syms.push(v);
                    depth.push(d);
                    prod_op.push(op_idx as u32);
                    src_pos.push(cur_s as u32);

                    let loc = cur_o - WINDOW;
                    st.bucket_bytes[bucket_idx(loc)] += 1;
                    if v & SYM_BASE != 0 {
                        tainted_in_match += 1;
                        st.tainted_bytes += 1;
                        st.bucket_tainted[bucket_idx(loc)] += 1;
                        max_marker_pos = cur_o;
                        last_tainted_local = loc;
                        any_tainted = true;
                        st.depth_bins_out[depth_bin(d)] += 1;
                        for (gi, &g) in coarse_gs.iter().enumerate() {
                            let bidx = cur_o / g;
                            if bidx >= coarse_dirty[gi].len() {
                                coarse_dirty[gi].resize(bidx + 1, false);
                            }
                            coarse_dirty[gi][bidx] = true;
                        }
                    } else {
                        let b = v as u8;
                        byte_hist[b as usize] += 1;
                        blk_hist[b as usize] += 1;
                        blk_bytes += 1;
                        st.depth_bins_out[0] += 1;
                        for (gi, &g) in coarse_gs.iter().enumerate() {
                            let bidx = cur_o / g;
                            if bidx >= coarse_dirty[gi].len() {
                                coarse_dirty[gi].resize(bidx + 1, false);
                            }
                        }
                    }
                }

                if above_wm {
                    debug_assert_eq!(tainted_in_match, 0);
                    st.matches_above_watermark += 1;
                    st.matches_above_watermark_bytes += len as u64;
                }
                if tainted_in_match == 0 {
                    st.matches_concrete += 1;
                    st.matches_concrete_bytes += len as u64;
                    if !above_wm {
                        st.matches_below_watermark_but_concrete += 1;
                    }
                } else {
                    st.dist_bins_tainted[dist_bin(dist)] += 1;
                    st.len_bins_tainted[len_bin(len)] += 1;
                    if dist > local {
                        st.matches_direct_win += 1;
                        st.matches_direct_win_bytes += len as u64;
                    } else if tainted_in_match == len {
                        st.matches_trans_all += 1;
                        st.matches_trans_all_bytes += len as u64;
                    } else {
                        st.matches_mixed += 1;
                        st.matches_mixed_bytes += len as u64;
                        st.matches_mixed_tainted_bytes += tainted_in_match as u64;
                    }
                }
            }
            Op::BlockEnd { btype, .. } => {
                match btype {
                    0 => st.blocks_stored += 1,
                    1 => st.blocks_fixed += 1,
                    2 => st.blocks_dynamic += 1,
                    _ => {}
                }
                if blk_bytes > 0 {
                    let min_c = *blk_hist.iter().min().unwrap();
                    st.block_min_byte_sum += min_c;
                    blk_hist = [0u64; 256];
                    blk_bytes = 0;
                }
                let local = syms.len() - WINDOW;
                if extinct_blk_off.is_none() && syms.len() - max_marker_pos > WINDOW {
                    extinct_blk_off = Some(local);
                }
            }
        }
        let cur_len = syms.len();
        let local = cur_len - WINDOW;
        if extinct_exact_off.is_none() && cur_len - max_marker_pos > WINDOW {
            extinct_exact_off = Some(local);
        }
        if extinct_65k_off.is_none() && local > 0 && (local / 65214) > ((local.saturating_sub(258)) / 65214) {
            if cur_len - max_marker_pos > WINDOW {
                extinct_65k_off = Some(local);
            }
        }
        if extinct_163k_off.is_none() && local > 0 && (local / 163518) > ((local.saturating_sub(258)) / 163518) {
            if cur_len - max_marker_pos > WINDOW {
                extinct_163k_off = Some(local);
            }
        }
    }

    while lit_run > 0 {
        let c = lit_run.min(0x007F_FFFF);
        st.token_cmds += 1;
        st.sentinel_cmds += 1;
        lit_run -= c;
    }

    let raw_len = syms.len() - WINDOW;
    st.raw_bytes = raw_len as u64;
    st.last_tainted_off = if any_tainted { last_tainted_local as u64 } else { 0 };
    if let Some(ex) = extinct_exact_off {
        st.extinct_exact = true;
        st.exact_extinct_off = ex as u64;
        st.post_extinct_exact_bytes = (raw_len - ex) as u64;
    }
    if let Some(ex) = extinct_65k_off {
        st.post_extinct_65k_bytes = (raw_len - ex) as u64;
    }
    if let Some(ex) = extinct_163k_off {
        st.post_extinct_163k_bytes = (raw_len - ex) as u64;
    }
    if let Some(ex) = extinct_blk_off {
        st.post_extinct_blk_bytes = (raw_len - ex) as u64;
    }

    // Coarse dirty counts (excluding initial 32K window)
    for (gi, &g) in coarse_gs.iter().enumerate() {
        let start_b = WINDOW / g;
        let end_b = (syms.len() + g - 1) / g;
        let mut tot = 0u64;
        let mut dir = 0u64;
        for bi in start_b..end_b {
            tot += 1;
            if bi < coarse_dirty[gi].len() && coarse_dirty[gi][bi] {
                dir += 1;
            }
        }
        st.coarse_total_blocks[gi] = tot;
        st.coarse_dirty_blocks[gi] = dir;
    }

    // Rare / sentinel bytes
    let (mut min_b, mut min_c) = (0u8, u64::MAX);
    for (b, &c) in byte_hist.iter().enumerate() {
        if c < min_c {
            min_c = c;
            min_b = b as u8;
        }
        if b >= 128 {
            st.high_bit_count += c;
        }
    }
    st.min_byte_count = min_c;
    st.min_byte_val = min_b;
    st.zero_byte_count = byte_hist[0];
    st.ff_byte_count = byte_hist[255];

    // Affine & marker runs in output + chunk activeDom
    let mut chunk_dom = HashSet::new();
    let mut prev_sym: Option<u16> = None;
    for &v in &syms[WINDOW..] {
        if v & SYM_BASE != 0 {
            chunk_dom.insert(v & 0x7FFF);
            match prev_sym {
                None => {
                    st.out_marker_runs += 1;
                    st.out_affine_runs += 1;
                }
                Some(p) => {
                    if p + 1 != v {
                        st.out_affine_runs += 1;
                    }
                }
            }
            prev_sym = Some(v);
        } else {
            prev_sym = None;
        }
    }
    st.chunk_active_dom_unique = chunk_dom.len() as u64;

    // Final window Phi_k stats
    let phi_start = syms.len() - WINDOW;
    let mut phi_dom = HashSet::new();
    let mut prev_phi: Option<u16> = None;
    for i in phi_start..syms.len() {
        let v = syms[i];
        if v & SYM_BASE != 0 {
            st.phi_marker_slots += 1;
            phi_dom.insert(v & 0x7FFF);
            st.depth_bins_phi[depth_bin(depth[i])] += 1;
            match prev_phi {
                None => st.phi_affine_runs += 1,
                Some(p) => {
                    if p + 1 != v {
                        st.phi_affine_runs += 1;
                    }
                }
            }
            prev_phi = Some(v);
        } else {
            st.depth_bins_phi[0] += 1;
            prev_phi = None;
        }
    }
    st.phi_active_dom_unique = phi_dom.len() as u64;

    // Exact backward reachability from final 32 KiB window (Phi_k)
    let mut visited = vec![false; syms.len()];
    let mut stack: Vec<usize> = (phi_start..syms.len()).collect();
    for &p in &stack {
        visited[p] = true;
    }
    let mut reach_ops: HashSet<u32> = HashSet::new();
    let mut earliest = syms.len();
    let mut total_reach_chunk_bytes = 0u64;
    let mut reach_within_64k = 0u64;
    let mut reach_within_128k = 0u64;
    let mut reach_within_256k = 0u64;
    while let Some(p) = stack.pop() {
        if p >= WINDOW {
            total_reach_chunk_bytes += 1;
            if p < earliest {
                earliest = p;
            }
            let from_end = syms.len() - p;
            if from_end <= 65_536 { reach_within_64k += 1; }
            if from_end <= 131_072 { reach_within_128k += 1; }
            if from_end <= 262_144 { reach_within_256k += 1; }
            let oid = prod_op[p];
            if oid != u32::MAX {
                reach_ops.insert(oid);
            }
            let sp = src_pos[p];
            if sp != u32::MAX {
                let spu = sp as usize;
                if !visited[spu] {
                    visited[spu] = true;
                    stack.push(spu);
                }
            }
        }
    }
    let mut rm = 0u64;
    let mut rl = 0u64;
    for &oid in &reach_ops {
        match &ops[oid as usize] {
            Op::Match { .. } => rm += 1,
            Op::Lit(_) => rl += 1,
            _ => {}
        }
    }
    st.phi_reach_bytes = total_reach_chunk_bytes;
    st.phi_reach_matches = rm;
    st.phi_reach_lits = rl;
    st.phi_earliest_from_end = if earliest < syms.len() { (syms.len() - earliest) as u64 } else { 0 };
    if total_reach_chunk_bytes > 0 {
        st.phi_reach_within_64k_frac = reach_within_64k as f64 / total_reach_chunk_bytes as f64;
        st.phi_reach_within_128k_frac = reach_within_128k as f64 / total_reach_chunk_bytes as f64;
        st.phi_reach_within_256k_frac = reach_within_256k as f64 / total_reach_chunk_bytes as f64;
    }

    st
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: block_census <gz_path> <chunk_kib> [chunk_kib ...]");
        std::process::exit(1);
    }
    let gz_path = Path::new(&args[1]);
    let data = fs::read(gz_path).expect("read gz");
    let body_start = parse_gzip_header(&data).expect("gzip header");
    let (ops, block_starts, raw) = decode_all_blocks(&data, body_start).expect("decode");
    // Verify against miniz_oxide
    let expected = miniz_oxide::inflate::decompress_to_vec(&data[body_start..data.len() - 8])
        .expect("miniz_oxide");
    assert_eq!(raw, expected, "exact decode mismatch");

    // Map each op index to its block index
    let mut block_op_ranges: Vec<(usize, usize, usize)> = Vec::new(); // (start_bitpos, op_start, op_end)
    let mut cur_op_start = 0usize;
    let mut blk_i = 0usize;
    for (i, op) in ops.iter().enumerate() {
        if matches!(op, Op::BlockEnd { .. }) {
            block_op_ranges.push((block_starts[blk_i], cur_op_start, i + 1));
            cur_op_start = i + 1;
            blk_i += 1;
        }
    }

    println!("=== CORPUS: {} (gz={} B, raw={} B, ratio={:.3}x, blocks={}) ===",
        gz_path.file_name().unwrap().to_string_lossy(),
        data.len(), raw.len(), raw.len() as f64 / data.len() as f64, block_op_ranges.len());

    for cs_arg in &args[2..] {
        let chunk_kib: usize = cs_arg.parse().expect("chunk_kib");
        let chunk_bits = chunk_kib * 1024 * 8;
        // Partition blocks into chunks at exact block starts >= k * chunk_bits (oracle exact block boundaries, matching finder!)
        let mut chunk_blk_starts = vec![0usize];
        let mut target = body_start * 8 + chunk_bits;
        for (bi, &(bp, _, _)) in block_op_ranges.iter().enumerate().skip(1) {
            if bp >= target {
                chunk_blk_starts.push(bi);
                target = bp + chunk_bits;
            }
        }
        chunk_blk_starts.push(block_op_ranges.len());

        let n_chunks = chunk_blk_starts.len() - 1;
        if n_chunks <= 1 {
            println!("  [chunk={} KiB] only 1 chunk (no speculative chunks)", chunk_kib);
            continue;
        }

        let mut agg = BTreeMap::<&str, f64>::new();
        let mut bucket_b = [0u64; 8];
        let mut bucket_t = [0u64; 8];
        let mut dist_all = [0u64; 6];
        let mut dist_t = [0u64; 6];
        let mut len_all = [0u64; 5];
        let mut len_t = [0u64; 5];
        let mut c_tot = [0u64; 5];
        let mut c_dir = [0u64; 5];
        let mut c_mhit = [0u64; 5];
        let mut depth_o = [0u64; 7];
        let mut depth_p = [0u64; 7];
        let mut extinct_cnt = 0u64;
        let mut extinct_offs = Vec::new();
        let mut reach_64k_sum = 0.0;
        let mut reach_128k_sum = 0.0;
        let mut reach_256k_sum = 0.0;
        let mut max_earliest = 0u64;

        let spec_chunks = (n_chunks - 1) as u64;
        for c in 1..n_chunks {
            let b0 = chunk_blk_starts[c];
            let b1 = chunk_blk_starts[c + 1];
            let op0 = block_op_ranges[b0].1;
            let op1 = block_op_ranges[b1 - 1].2;
            let st = analyze_spec_chunk(&ops[op0..op1]);

            *agg.entry("raw_bytes").or_default() += st.raw_bytes as f64;
            *agg.entry("lit_syms").or_default() += st.lit_syms as f64;
            *agg.entry("match_syms").or_default() += st.match_syms as f64;
            *agg.entry("match_bytes").or_default() += st.match_bytes as f64;
            *agg.entry("stored_bytes").or_default() += st.stored_bytes as f64;
            *agg.entry("blocks_dyn").or_default() += st.blocks_dynamic as f64;
            *agg.entry("blocks_fix").or_default() += st.blocks_fixed as f64;
            *agg.entry("blocks_sto").or_default() += st.blocks_stored as f64;
            *agg.entry("token_cmds").or_default() += st.token_cmds as f64;
            *agg.entry("sentinel_cmds").or_default() += st.sentinel_cmds as f64;
            *agg.entry("token_lit_bytes").or_default() += st.token_lit_bytes as f64;
            *agg.entry("tainted_bytes").or_default() += st.tainted_bytes as f64;
            *agg.entry("m_conc").or_default() += st.matches_concrete as f64;
            *agg.entry("m_conc_b").or_default() += st.matches_concrete_bytes as f64;
            *agg.entry("m_dirw").or_default() += st.matches_direct_win as f64;
            *agg.entry("m_dirw_b").or_default() += st.matches_direct_win_bytes as f64;
            *agg.entry("m_tall").or_default() += st.matches_trans_all as f64;
            *agg.entry("m_tall_b").or_default() += st.matches_trans_all_bytes as f64;
            *agg.entry("m_mix").or_default() += st.matches_mixed as f64;
            *agg.entry("m_mix_b").or_default() += st.matches_mixed_bytes as f64;
            *agg.entry("m_mix_tb").or_default() += st.matches_mixed_tainted_bytes as f64;
            *agg.entry("m_above_wm").or_default() += st.matches_above_watermark as f64;
            *agg.entry("m_above_wm_b").or_default() += st.matches_above_watermark_bytes as f64;
            *agg.entry("m_below_wm_conc").or_default() += st.matches_below_watermark_but_concrete as f64;
            *agg.entry("post_ext_exact").or_default() += st.post_extinct_exact_bytes as f64;
            *agg.entry("post_ext_65k").or_default() += st.post_extinct_65k_bytes as f64;
            *agg.entry("post_ext_163k").or_default() += st.post_extinct_163k_bytes as f64;
            *agg.entry("post_ext_blk").or_default() += st.post_extinct_blk_bytes as f64;
            *agg.entry("phi_markers").or_default() += st.phi_marker_slots as f64;
            *agg.entry("phi_active_dom").or_default() += st.phi_active_dom_unique as f64;
            *agg.entry("chunk_active_dom").or_default() += st.chunk_active_dom_unique as f64;
            *agg.entry("phi_affine_runs").or_default() += st.phi_affine_runs as f64;
            *agg.entry("out_affine_runs").or_default() += st.out_affine_runs as f64;
            *agg.entry("out_marker_runs").or_default() += st.out_marker_runs as f64;
            *agg.entry("phi_reach_bytes").or_default() += st.phi_reach_bytes as f64;
            *agg.entry("phi_reach_matches").or_default() += st.phi_reach_matches as f64;
            *agg.entry("phi_reach_lits").or_default() += st.phi_reach_lits as f64;
            *agg.entry("min_byte_cnt").or_default() += st.min_byte_count as f64;
            *agg.entry("blk_min_byte_cnt").or_default() += st.block_min_byte_sum as f64;
            *agg.entry("zero_cnt").or_default() += st.zero_byte_count as f64;
            *agg.entry("ff_cnt").or_default() += st.ff_byte_count as f64;
            *agg.entry("hi_cnt").or_default() += st.high_bit_count as f64;
            *agg.entry("after_last_taint").or_default() += (st.raw_bytes - st.last_tainted_off) as f64;

            if st.extinct_exact {
                extinct_cnt += 1;
                extinct_offs.push(st.exact_extinct_off);
            }
            for i in 0..8 { bucket_b[i] += st.bucket_bytes[i]; bucket_t[i] += st.bucket_tainted[i]; }
            for i in 0..6 { dist_all[i] += st.dist_bins_all[i]; dist_t[i] += st.dist_bins_tainted[i]; }
            for i in 0..5 {
                len_all[i] += st.len_bins_all[i];
                len_t[i] += st.len_bins_tainted[i];
                c_tot[i] += st.coarse_total_blocks[i];
                c_dir[i] += st.coarse_dirty_blocks[i];
                c_mhit[i] += st.coarse_match_hits[i];
            }
            for i in 0..7 { depth_o[i] += st.depth_bins_out[i]; depth_p[i] += st.depth_bins_phi[i]; }
            reach_64k_sum += st.phi_reach_within_64k_frac;
            reach_128k_sum += st.phi_reach_within_128k_frac;
            reach_256k_sum += st.phi_reach_within_256k_frac;
            max_earliest = max_earliest.max(st.phi_earliest_from_end);
        }

        let rb = agg["raw_bytes"].max(1.0);
        let ms = agg["match_syms"].max(1.0);
        let mb = agg["match_bytes"].max(1.0);
        let tok_bytes = agg["token_lit_bytes"] + 4.0 * agg["token_cmds"];
        let tainted_m = agg["m_dirw"] + agg["m_tall"] + agg["m_mix"];
        let tainted_mb = agg["m_dirw_b"] + agg["m_tall_b"] + agg["m_mix_b"];

        println!("  [chunk={} KiB | n_chunks={} | spec_chunks={} | spec_raw={:.2} MiB ({:.0} B/chunk)]",
            chunk_kib, n_chunks, spec_chunks, rb / 1048576.0, rb / spec_chunks as f64);
        println!("    Syms: lit={:.3} B/B, match={:.4} /B (avg_len={:.2}), stored={:.3} B/B, dyn_blk={:.0}, tok={:.4} B/B (cmds={:.0}, sent={:.0})",
            agg["lit_syms"] / rb, ms / rb, mb / ms, agg["stored_bytes"] / rb, agg["blocks_dyn"],
            tok_bytes / rb, agg["token_cmds"], agg["sentinel_cmds"]);
        println!("    TAINT BYTES: {:.2}% ({:.0}/{:.0}) | concrete: {:.2}%",
            100.0 * agg["tainted_bytes"] / rb, agg["tainted_bytes"], rb,
            100.0 * (rb - agg["tainted_bytes"]) / rb);
        println!("    TAINT MATCHES: {:.2}% of matches ({:.2}% of match_bytes) | direct_win={:.2}%, trans_all={:.2}%, mixed={:.2}% (tainted_in_mix={:.2}%)",
            100.0 * tainted_m / ms, 100.0 * tainted_mb / mb,
            100.0 * agg["m_dirw"] / ms, 100.0 * agg["m_tall"] / ms, 100.0 * agg["m_mix"] / ms,
            100.0 * agg["m_mix_tb"] / agg["m_mix_b"].max(1.0));
        println!("    WATERMARK FAST-PATH: above_wm={:.2}% of matches ({:.2}% of match_bytes) | below_wm_but_concrete={:.2}%",
            100.0 * agg["m_above_wm"] / ms, 100.0 * agg["m_above_wm_b"] / mb,
            100.0 * agg["m_below_wm_conc"] / ms);
        println!("    EXTINCTION: {}/{} chunks extinct | post_extinct: exact={:.2}%, blk={:.2}%, 65k={:.2}%, 163k={:.2}% | after_last_taint={:.2}% | extinct_offs={:?}",
            extinct_cnt, spec_chunks,
            100.0 * agg["post_ext_exact"] / rb,
            100.0 * agg["post_ext_blk"] / rb,
            100.0 * agg["post_ext_65k"] / rb,
            100.0 * agg["post_ext_163k"] / rb,
            100.0 * agg["after_last_taint"] / rb,
            extinct_offs);
        let bnames = ["0-32K", "32-64K", "64-128K", "128-256K", "256-512K", "512K-1M", "1M-2M", "2M+"];
        print!("    POS DECAY (tainted%): ");
        for i in 0..8 {
            if bucket_b[i] > 0 {
                print!("{}={:.1}% ", bnames[i], 100.0 * bucket_t[i] as f64 / bucket_b[i] as f64);
            }
        }
        println!();
        let cnames = ["16B", "64B", "256B", "1K", "4K"];
        print!("    COARSE DIRTY (dirty_blk% / match_hit%): ");
        for i in 0..5 {
            print!("{}={:.1}%/{:.1}% ", cnames[i],
                100.0 * c_dir[i] as f64 / c_tot[i].max(1) as f64,
                100.0 * c_mhit[i] as f64 / ms);
        }
        println!();
        println!("    PHI_K: marker_slots={:.2}% ({:.0}/32768/chunk) | activeDom={:.0}/chunk (chunk_dom={:.0}) | phi_affine_runs={:.0}/chunk (avg_run={:.2}) | out_affine_runs={:.0} (avg_run={:.2}, m_runs={:.0})",
            100.0 * agg["phi_markers"] / (32768.0 * spec_chunks as f64),
            agg["phi_markers"] / spec_chunks as f64,
            agg["phi_active_dom"] / spec_chunks as f64,
            agg["chunk_active_dom"] / spec_chunks as f64,
            agg["phi_affine_runs"] / spec_chunks as f64,
            agg["phi_markers"] / agg["phi_affine_runs"].max(1.0),
            agg["out_affine_runs"],
            agg["tainted_bytes"] / agg["out_affine_runs"].max(1.0),
            agg["out_marker_runs"]);
        println!("    PHI_K BACKWARD REACH: bytes={:.2}% of spec_raw, matches={:.2}% of matches, lits={:.2}% of lits | within 64K={:.1}%, 128K={:.1}%, 256K={:.1}% | max_earliest_from_end={} B",
            100.0 * agg["phi_reach_bytes"] / rb,
            100.0 * agg["phi_reach_matches"] / ms,
            100.0 * agg["phi_reach_lits"] / agg["lit_syms"].max(1.0),
            100.0 * reach_64k_sum / spec_chunks as f64,
            100.0 * reach_128k_sum / spec_chunks as f64,
            100.0 * reach_256k_sum / spec_chunks as f64,
            max_earliest);
        let dbins = ["d0", "d1", "d2", "d3-4", "d5-8", "d9-16", "d17+"];
        print!("    COPY DEPTH OUT: ");
        let tot_do: u64 = depth_o.iter().sum::<u64>().max(1);
        for i in 0..7 { print!("{}={:.1}% ", dbins[i], 100.0 * depth_o[i] as f64 / tot_do as f64); }
        println!();
        print!("    COPY DEPTH PHI: ");
        let tot_dp: u64 = depth_p.iter().sum::<u64>().max(1);
        for i in 0..7 { print!("{}={:.1}% ", dbins[i], 100.0 * depth_p[i] as f64 / tot_dp as f64); }
        println!();
        let d_lbl = ["<=32", "<=256", "<=1K", "<=4K", "<=16K", "<=32K"];
        print!("    DIST ALL/TAINT: ");
        let tm_u = tainted_m.max(1.0);
        for i in 0..6 {
            print!("{}={:.1}%/{:.1}% ", d_lbl[i], 100.0 * dist_all[i] as f64 / ms, 100.0 * dist_t[i] as f64 / tm_u);
        }
        println!();
        println!("    RARE/ESCAPE BYTES (concrete): chunk_min={:.4}%, blk_min={:.4}%, 0x00={:.3}%, 0xFF={:.3}%, >=0x80={:.2}%",
            100.0 * agg["min_byte_cnt"] / rb,
            100.0 * agg["blk_min_byte_cnt"] / rb,
            100.0 * agg["zero_cnt"] / rb,
            100.0 * agg["ff_cnt"] / rb,
            100.0 * agg["hi_cnt"] / rb);
    }
}
