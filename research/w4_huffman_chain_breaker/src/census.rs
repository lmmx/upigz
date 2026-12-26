#![forbid(unsafe_code)]
//! Exact DEFLATE Huffman block-tree and symbol-stream census for Wave 4 Peer 5.
//!
//! Computes exact stream-level and block-level counts for pricing:
//! - Variant 5A (packed 1-or-2 literal wild-store at LB=11 and LB=12, gated & ungated)
//! - Variant 5B (sign-bit dispatch & single-refill fused length+distance path)
//! - Variant 5C (2-symbol primary literal+length entry at LB=11 and LB=12)

use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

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

const MAX_BITS: usize = 15;

#[derive(Clone, Debug)]
struct HuffTable {
    lens: Vec<u8>,
    count: [u16; 16],
    /// Fast exact symbol decoder via canonical decode (indexed by bit length).
    first_code: [u32; 16],
    first_sym: [usize; 16],
    syms: Vec<u16>,
    /// Precomputed fast lookup table of size 1 << 11 (2048) for census speed.
    /// Packed: (sym << 8) | len, or u32::MAX if len > 11.
    fast11: Vec<u32>,
}

impl HuffTable {
    fn build(lens: &[u8]) -> Result<Self, &'static str> {
        let mut count = [0u16; 16];
        for &l in lens {
            if l as usize > MAX_BITS {
                return Err("code len > 15");
            }
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err("over-subscribed");
            }
        }
        let mut first_code = [0u32; 16];
        let mut first_sym = [0usize; 16];
        let mut code = 0u32;
        let mut off = 0usize;
        for l in 1..=MAX_BITS {
            first_code[l] = code;
            first_sym[l] = off;
            code = (code + count[l] as u32) << 1;
            off += count[l] as usize;
        }
        let mut offs = first_sym;
        let mut syms = vec![0u16; off];
        let mut next_code = first_code;
        let mut fast11 = vec![u32::MAX; 1 << 11];
        for (sym, &l) in lens.iter().enumerate() {
            let lu = l as usize;
            if lu == 0 {
                continue;
            }
            syms[offs[lu]] = sym as u16;
            offs[lu] += 1;
            let c = next_code[lu];
            next_code[lu] += 1;
            if lu <= 11 {
                let r = (c.reverse_bits() >> (32 - lu)) as usize;
                let e = ((sym as u32) << 8) | (lu as u32);
                let step = 1usize << lu;
                let mut i = r;
                while i < (1 << 11) {
                    fast11[i] = e;
                    i += step;
                }
            }
        }
        Ok(Self {
            lens: lens.to_vec(),
            count,
            first_code,
            first_sym,
            syms,
            fast11,
        })
    }

    #[inline(always)]
    fn decode(&self, b: &mut BitReader<'_>) -> Result<(usize, u32), &'static str> {
        b.ensure(15)?;
        let e = self.fast11[(b.bb & 2047) as usize];
        if e != u32::MAX {
            let len = e & 0xff;
            let sym = (e >> 8) as usize;
            b.bb >>= len;
            b.bc -= len;
            return Ok((sym, len));
        }
        let mut code = 0u32;
        for l in 1..=MAX_BITS {
            let bit = (b.bb & 1) as u32;
            b.bb >>= 1;
            b.bc -= 1;
            code = (code << 1) | bit;
            let c = self.count[l] as u32;
            if code >= self.first_code[l] && code - self.first_code[l] < c {
                let sym = self.syms[self.first_sym[l] + (code - self.first_code[l]) as usize];
                return Ok((sym as usize, l as u32));
            }
        }
        Err("invalid huffman code")
    }
}

struct BitReader<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> BitReader<'a> {
    fn new(inp: &'a [u8], pos: usize) -> Self {
        Self {
            inp,
            pos,
            bb: 0,
            bc: 0,
        }
    }
    #[inline(always)]
    fn ensure(&mut self, n: u32) -> Result<(), &'static str> {
        while self.bc < n {
            if self.pos >= self.inp.len() {
                if n == 15 {
                    // Zero-pad at EOF for peek
                    self.bb |= 0u64 << self.bc;
                    self.bc += 8;
                    continue;
                }
                return Err("eof");
            }
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
        Ok(())
    }
    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n)?;
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    fn align_byte(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CensusStats {
    pub corpus: String,
    pub gz_bytes: u64,
    pub raw_bytes: u64,
    pub members: u64,
    pub blocks_total: u64,
    pub blocks_stored: u64,
    pub blocks_fixed: u64,
    pub blocks_dynamic: u64,

    pub total_lits: u64,
    pub total_matches: u64,
    pub total_match_bytes: u64,
    pub total_lit_sub_hits: u64,
    pub total_dist_sub_hits: u64,
    pub total_lit_bits: u64,
    pub total_len_bits: u64,
    pub total_len_extra_bits: u64,
    pub total_dist_bits: u64,
    pub total_dist_extra_bits: u64,

    // Literal-run length histogram: [0, 1, 2, 3, 4, 5..=7, 8..=15, 16+]
    pub lit_run_hist: [u64; 8],
    pub lit_runs_count: u64,

    // Consecutive symbol transitions inside Huffman blocks
    pub adj_lit_lit: u64,
    pub adj_lit_len: u64,
    pub adj_len_lit: u64,
    pub adj_len_len: u64,

    // Static tree histogram aggregates across Huffman blocks (weighted by block count)
    pub sum_count_1_5: u64,
    pub sum_count_1_6: u64,
    pub blocks_c15_ge_1: u64,
    pub blocks_c15_ge_2: u64,
    pub blocks_c15_ge_4: u64,
    pub blocks_c15_ge_8: u64,
    pub blocks_c15_ge_16: u64,
    pub sum_short_lit_count_11: u64, // lits with l <= 11 - min_lit_len
    pub sum_short_lit_count_12: u64,

    // Variant 5A: exact 2-lit table build & dynamic coverage
    pub pairs_ll_static_11: u64,
    pub pairs_ll_writes_11: u64,
    pub pairs_ll_static_12: u64,
    pub pairs_ll_writes_12: u64,
    // Dynamic greedy 2-lit parsing (exact simulation of lookup table matching!)
    pub dyn_lit_lookups_11: u64, // lookups to consume all literals in 5A (LB=11)
    pub dyn_lit_2hit_11: u64,    // times a single lookup emitted 2 literals (LB=11)
    pub dyn_lit_lookups_12: u64, // LB=12
    pub dyn_lit_2hit_12: u64,    // LB=12
    // Gated 5A (only build 2-lit if block count[1..=5] >= K)
    pub dyn_lit_2hit_11_k2: u64,
    pub dyn_lit_2hit_11_k4: u64,
    pub dyn_lit_2hit_11_k8: u64,
    pub pairs_ll_writes_11_k2: u64,
    pub pairs_ll_writes_11_k4: u64,
    pub pairs_ll_writes_11_k8: u64,
    pub pairs_ll_static_11_k2: u64,
    pub pairs_ll_static_11_k4: u64,
    pub pairs_ll_static_11_k8: u64,

    // Also count actual dynamic 1-lit+len (5C) greedy hits
    pub pairs_lm_static_11: u64,
    pub pairs_lm_writes_11: u64,
    pub pairs_lm_static_12: u64,
    pub pairs_lm_writes_12: u64,
    pub dyn_lm_2hit_11: u64,
    pub dyn_lm_2hit_12: u64,
    // Dynamic 5A+5C combined greedy lookups (for upper-bound check)
    pub dyn_combined_lookups_11: u64,
    pub dyn_combined_lookups_12: u64,

    // Dynamic refill simulation for fast_bce vs 5A vs 5B
    pub sim_refills_base: u64,
    pub sim_refills_5b_single: u64,
    pub sim_match_cond_refills_base: u64,
    pub sim_dist_exc_refills: u64,
    pub sim_lit_sub_hits_fast: u64,
    pub sim_dist_sub_hits_fast: u64,
    // Exact fast_bce loop iteration counts
    pub sim_lit_fast_3step_full: u64,
    pub sim_lit_fast_2step_exit: u64,
    pub sim_lit_fast_1step_exit: u64,
    pub sim_lit_fast_0step_exit: u64,
    // For 5A (LB=11), simulate exact 3-step loop iterations
    pub sim_5a_3step_full: u64,
    pub sim_5a_2step_exit: u64,
    pub sim_5a_1step_exit: u64,
    pub sim_5a_0step_exit: u64,
    pub sim_5a_refills: u64,
    pub sim_5a_lit_sub_hits: u64,

    // Build cost proxies: total code entries written by build_opt (baseline)
    pub sum_lit_syms_nonzero: u64,
    pub sum_dist_syms_nonzero: u64,
    pub sum_precode_syms_nonzero: u64,
    pub sum_lit_max_len: u64,
    pub sum_lit_min_len: u64,
    pub sum_lit_sub_entries: u64,
    pub sum_dist_sub_entries: u64,
    pub sum_lit_doubling_bytes_2048: u64,
    pub sum_lit_doubling_bytes_4096: u64,
}

fn bucket_lit_run(run: u64) -> usize {
    match run {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 3,
        4 => 4,
        5..=7 => 5,
        8..=15 => 6,
        _ => 7,
    }
}

pub fn analyze_gzip(corpus: &str, data: &[u8]) -> Result<CensusStats, &'static str> {
    let mut st = CensusStats {
        corpus: corpus.to_string(),
        gz_bytes: data.len() as u64,
        ..Default::default()
    };
    let mut out_all = Vec::with_capacity(data.len().saturating_mul(4));
    let mut pos = 0usize;

    while pos < data.len() {
        let hdr_end = parse_header(data, pos)?;
        let member_out_start = out_all.len();
        let mut br = BitReader::new(data, hdr_end);
        st.members += 1;

        loop {
            let bfinal = br.take(1)?;
            let btype = br.take(2)?;
            st.blocks_total += 1;

            match btype {
                0 => {
                    st.blocks_stored += 1;
                    br.align_byte();
                    let p = br.byte_pos();
                    if p + 4 > data.len() {
                        return Err("stored header eof");
                    }
                    let len = u16::from_le_bytes([data[p], data[p + 1]]) as usize;
                    let nlen = u16::from_le_bytes([data[p + 2], data[p + 3]]) as usize;
                    if len != (!nlen & 0xffff) {
                        return Err("stored len mismatch");
                    }
                    if p + 4 + len > data.len() {
                        return Err("stored body eof");
                    }
                    out_all.extend_from_slice(&data[p + 4..p + 4 + len]);
                    br = BitReader::new(data, p + 4 + len);
                }
                1 | 2 => {
                    let (lt, dt, pre_nz) = if btype == 1 {
                        st.blocks_fixed += 1;
                        let mut ll = [0u8; 288];
                        ll[..144].fill(8);
                        ll[144..256].fill(9);
                        ll[256..280].fill(7);
                        ll[280..288].fill(8);
                        let dl = [5u8; 32];
                        (HuffTable::build(&ll)?, HuffTable::build(&dl)?, 0u64)
                    } else {
                        st.blocks_dynamic += 1;
                        read_dynamic_tables(&mut br)?
                    };
                    analyze_block_static(&mut st, &lt, &dt, pre_nz);
                    decode_huff_block(&mut st, &mut br, &lt, &dt, &mut out_all)?;
                }
                _ => return Err("invalid btype"),
            }

            if bfinal == 1 {
                br.align_byte();
                pos = br.byte_pos();
                break;
            }
        }

        let member_out = &out_all[member_out_start..];
        let crc = crc32fast::hash(member_out);
        pos = verify_trailer(data, pos, crc, member_out.len() as u32)?;
    }

    st.raw_bytes = out_all.len() as u64;
    Ok(st)
}

fn read_dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable, u64), &'static str> {
    let hlit = br.take(5)? as usize + 257;
    let hdist = br.take(5)? as usize + 1;
    let hclen = br.take(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("hlit/hdist overflow");
    }
    const ORD: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut pl = [0u8; 19];
    for &i in &ORD[..hclen] {
        pl[i] = br.take(3)? as u8;
    }
    let pre_nz = pl.iter().filter(|&&x| x != 0).count() as u64;
    let pt = HuffTable::build(&pl)?;
    let total = hlit + hdist;
    let mut lens = vec![0u8; total];
    let mut i = 0usize;
    while i < total {
        let (sym, _) = pt.decode(br)?;
        match sym {
            0..=15 => {
                lens[i] = sym as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err("rep prev at 0");
                }
                let n = 3 + br.take(2)? as usize;
                let v = lens[i - 1];
                if i + n > total {
                    return Err("rep overflow");
                }
                for k in 0..n {
                    lens[i + k] = v;
                }
                i += n;
            }
            17 => {
                let n = 3 + br.take(3)? as usize;
                if i + n > total {
                    return Err("rep0 overflow");
                }
                i += n;
            }
            18 => {
                let n = 11 + br.take(7)? as usize;
                if i + n > total {
                    return Err("rep0l overflow");
                }
                i += n;
            }
            _ => return Err("bad precode"),
        }
    }
    let lt = HuffTable::build(&lens[..hlit])?;
    let dt = HuffTable::build(&lens[hlit..total])?;
    Ok((lt, dt, pre_nz))
}

fn analyze_block_static(st: &mut CensusStats, lt: &HuffTable, dt: &HuffTable, pre_nz: u64) {
    let mut c15 = 0u64;
    let mut c16 = 0u64;
    let mut lit_cnt = [0u64; 16];
    let mut len_cnt = [0u64; 16];
    let mut min_l = 16usize;
    let mut max_l = 0usize;
    let mut lit_nz = 0u64;
    let mut min_lit_l = 16usize;

    for (sym, &l) in lt.lens.iter().enumerate() {
        let lu = l as usize;
        if lu == 0 {
            continue;
        }
        lit_nz += 1;
        min_l = min_l.min(lu);
        max_l = max_l.max(lu);
        if lu <= 5 {
            c15 += 1;
        }
        if lu <= 6 {
            c16 += 1;
        }
        if sym < 256 {
            lit_cnt[lu] += 1;
            min_lit_l = min_lit_l.min(lu);
        } else if sym > 256 && sym <= 285 {
            len_cnt[lu] += 1;
        }
    }
    let dist_nz = dt.lens.iter().filter(|&&x| x != 0).count() as u64;

    st.sum_count_1_5 += c15;
    st.sum_count_1_6 += c16;
    if c15 >= 1 {
        st.blocks_c15_ge_1 += 1;
    }
    if c15 >= 2 {
        st.blocks_c15_ge_2 += 1;
    }
    if c15 >= 4 {
        st.blocks_c15_ge_4 += 1;
    }
    if c15 >= 8 {
        st.blocks_c15_ge_8 += 1;
    }
    if c15 >= 16 {
        st.blocks_c15_ge_16 += 1;
    }

    st.sum_lit_syms_nonzero += lit_nz;
    st.sum_dist_syms_nonzero += dist_nz;
    st.sum_precode_syms_nonzero += pre_nz;
    st.sum_lit_min_len += if min_l < 16 { min_l as u64 } else { 0 };
    st.sum_lit_max_len += max_l as u64;

    // Doubling bytes written by build_opt (cumulative 2^(l)*4 for l = min_l..=LB)
    if min_l <= 11 {
        let mut cur = 1u64 << min_l;
        let mut b = 0u64;
        while cur < (1u64 << 11) {
            b += cur * 4;
            cur <<= 1;
        }
        st.sum_lit_doubling_bytes_2048 += b;
    }
    if min_l <= 12 {
        let mut cur = 1u64 << min_l;
        let mut b = 0u64;
        while cur < (1u64 << 12) {
            b += cur * 4;
            cur <<= 1;
        }
        st.sum_lit_doubling_bytes_4096 += b;
    }

    // Subtable entries (exact sum of 2^(max_len_for_prefix - LB))
    let mut sub_l = [0u8; 1 << 11];
    let mut code = 0u32;
    let mut next_c = [0u32; 16];
    for l in 1..=15 {
        next_c[l] = code;
        code = (code + lt.count[l] as u32) << 1;
    }
    for &l in &lt.lens {
        let lu = l as usize;
        if lu == 0 {
            continue;
        }
        let c = next_c[lu];
        next_c[lu] += 1;
        if lu > 11 {
            let r = (c.reverse_bits() >> (32 - lu)) as usize;
            let p = r & 2047;
            sub_l[p] = sub_l[p].max(l);
        }
    }
    let lit_sub: u64 = sub_l
        .iter()
        .filter(|&&m| m > 11)
        .map(|&m| 1u64 << (m - 11))
        .sum();
    st.sum_lit_sub_entries += lit_sub;

    let mut sub_d = [0u8; 1 << 8];
    code = 0;
    for l in 1..=15 {
        next_c[l] = code;
        code = (code + dt.count[l] as u32) << 1;
    }
    for &l in &dt.lens {
        let lu = l as usize;
        if lu == 0 {
            continue;
        }
        let c = next_c[lu];
        next_c[lu] += 1;
        if lu > 8 {
            let r = (c.reverse_bits() >> (32 - lu)) as usize;
            let p = r & 255;
            sub_d[p] = sub_d[p].max(l);
        }
    }
    let dist_sub: u64 = sub_d
        .iter()
        .filter(|&&m| m > 8)
        .map(|&m| 1u64 << (m - 8))
        .sum();
    st.sum_dist_sub_entries += dist_sub;

    // 2-lit and lit+len static pair counts & exact table writes
    let (mut p_ll_11, mut w_ll_11, mut p_lm_11, mut w_lm_11) = (0u64, 0u64, 0u64, 0u64);
    let (mut p_ll_12, mut w_ll_12, mut p_lm_12, mut w_lm_12) = (0u64, 0u64, 0u64, 0u64);
    let mut sl_11 = 0u64;
    let mut sl_12 = 0u64;
    for l1 in 1..=11usize {
        if lit_cnt[l1] == 0 {
            continue;
        }
        if l1 + min_lit_l <= 11 {
            sl_11 += lit_cnt[l1];
        }
        if l1 + min_lit_l <= 12 {
            sl_12 += lit_cnt[l1];
        }
        for l2 in 1..=11usize {
            let s = l1 + l2;
            if s <= 11 {
                let np = lit_cnt[l1] * lit_cnt[l2];
                p_ll_11 += np;
                w_ll_11 += np << (11 - s);
                let nm = lit_cnt[l1] * len_cnt[l2];
                p_lm_11 += nm;
                w_lm_11 += nm << (11 - s);
            }
            if s <= 12 {
                let np = lit_cnt[l1] * lit_cnt[l2];
                p_ll_12 += np;
                w_ll_12 += np << (12 - s);
                let nm = lit_cnt[l1] * len_cnt[l2];
                p_lm_12 += nm;
                w_lm_12 += nm << (12 - s);
            }
        }
    }
    st.sum_short_lit_count_11 += sl_11;
    st.sum_short_lit_count_12 += sl_12;
    st.pairs_ll_static_11 += p_ll_11;
    st.pairs_ll_writes_11 += w_ll_11;
    st.pairs_ll_static_12 += p_ll_12;
    st.pairs_ll_writes_12 += w_ll_12;
    st.pairs_lm_static_11 += p_lm_11;
    st.pairs_lm_writes_11 += w_lm_11;
    st.pairs_lm_static_12 += p_lm_12;
    st.pairs_lm_writes_12 += w_lm_12;
    if c15 >= 2 {
        st.pairs_ll_static_11_k2 += p_ll_11;
        st.pairs_ll_writes_11_k2 += w_ll_11;
    }
    if c15 >= 4 {
        st.pairs_ll_static_11_k4 += p_ll_11;
        st.pairs_ll_writes_11_k4 += w_ll_11;
    }
    if c15 >= 8 {
        st.pairs_ll_static_11_k8 += p_ll_11;
        st.pairs_ll_writes_11_k8 += w_ll_11;
    }
}

fn decode_huff_block(
    st: &mut CensusStats,
    br: &mut BitReader<'_>,
    lt: &HuffTable,
    dt: &HuffTable,
    out: &mut Vec<u8>,
) -> Result<(), &'static str> {
    let mut c15 = 0u64;
    for &l in &lt.lens {
        if l != 0 && l <= 5 {
            c15 += 1;
        }
    }
    let g_k2 = c15 >= 2;
    let g_k4 = c15 >= 4;
    let g_k8 = c15 >= 8;

    // Collect compact per-symbol bit-length stream for exact simulation
    let mut events: Vec<(bool, u8, u8)> = Vec::new(); // (is_lit, lit_len_bits, total_bits_if_match)
    // Also simulate exact bit-buffer refill counts directly!
    // Base fast_bce loop state:
    let mut bc_base: u32 = 56;
    let mut bc_5b: u32 = 56;
    let mut bc_5a: u32 = 56;
    let mut pending_lit_run = 0u64;
    let mut prev_is_lit: Option<bool> = None;

    // Also track 5A greedy state
    let mut lit_queue: Vec<u8> = Vec::new();
    let mut pending_5a_bits: Vec<u32> = Vec::new(); // token bit widths fed into 5A 3-step simulator

    let flush_lit_queue = |st: &mut CensusStats,
                           q: &mut Vec<u8>,
                           toks_5a: &mut Vec<u32>,
                           followed_by_match_len: Option<u8>| {
        // LB=11 greedy 5A
        let mut i = 0;
        let mut hits_11 = 0u64;
        let mut lk_11 = 0u64;
        while i < q.len() {
            if i + 1 < q.len() && q[i] + q[i + 1] <= 11 {
                toks_5a.push((q[i] + q[i + 1]) as u32);
                i += 2;
                hits_11 += 1;
            } else {
                toks_5a.push(q[i] as u32);
                i += 1;
            }
            lk_11 += 1;
        }
        st.dyn_lit_lookups_11 += lk_11;
        st.dyn_lit_2hit_11 += hits_11;
        if g_k2 {
            st.dyn_lit_2hit_11_k2 += hits_11;
        }
        if g_k4 {
            st.dyn_lit_2hit_11_k4 += hits_11;
        }
        if g_k8 {
            st.dyn_lit_2hit_11_k8 += hits_11;
        }
        // Combined 5A+5C greedy LB=11
        let mut comb11 = lk_11;
        if let Some(ml) = followed_by_match_len {
            if i == q.len() && q.last().map_or(false, |&l| l + ml <= 11) {
                // Only if last lit wasn't already paired into a 2-lit
                let mut j = 0;
                let mut last_single = false;
                while j < q.len() {
                    if j + 1 < q.len() && q[j] + q[j + 1] <= 11 {
                        j += 2;
                        last_single = false;
                    } else {
                        j += 1;
                        last_single = true;
                    }
                }
                if last_single {
                    comb11 -= 1; // merged last lit with match len
                    st.dyn_lm_2hit_11 += 1;
                }
            }
        }
        st.dyn_combined_lookups_11 += comb11;

        // LB=12 greedy 5A
        let mut i = 0;
        let mut hits_12 = 0u64;
        let mut lk_12 = 0u64;
        let mut last_single_12 = false;
        while i < q.len() {
            if i + 1 < q.len() && q[i] + q[i + 1] <= 12 {
                i += 2;
                hits_12 += 1;
                last_single_12 = false;
            } else {
                i += 1;
                last_single_12 = true;
            }
            lk_12 += 1;
        }
        st.dyn_lit_lookups_12 += lk_12;
        st.dyn_lit_2hit_12 += hits_12;
        let mut comb12 = lk_12;
        if let Some(ml) = followed_by_match_len {
            if last_single_12 && q.last().map_or(false, |&l| l + ml <= 12) {
                comb12 -= 1;
                st.dyn_lm_2hit_12 += 1;
            }
        }
        st.dyn_combined_lookups_12 += comb12;
        q.clear();
    };

    // Actually simulate fast_bce's exact 3-step literal loop + refill semantics!
    let mut step_in_iter = 0u32;
    let mut step_in_iter_5a = 0u32;
    let _ = &mut bc_5a;

    loop {
        let (sym, lbits) = lt.decode(br)?;
        if sym < 256 {
            st.total_lits += 1;
            st.total_lit_bits += lbits as u64;
            if lbits > 11 {
                st.total_lit_sub_hits += 1;
            }
            if let Some(pl) = prev_is_lit {
                if pl {
                    st.adj_lit_lit += 1;
                } else {
                    st.adj_len_lit += 1;
                }
            }
            prev_is_lit = Some(true);
            pending_lit_run += 1;
            out.push(sym as u8);
            lit_queue.push(lbits as u8);
            events.push((true, lbits as u8, lbits as u8));

            // Base fast_bce 3-step sim
            if lbits > 11 {
                st.sim_lit_sub_hits_fast += 1;
                // Subtable lit triggers refill & continue
                st.sim_refills_base += 1;
                st.sim_refills_5b_single += 1;
                bc_base = 59; // average 56..63
                bc_5b = 59;
                step_in_iter = 0;
            } else {
                bc_base = bc_base.saturating_sub(lbits);
                bc_5b = bc_5b.saturating_sub(lbits);
                step_in_iter += 1;
                if step_in_iter == 3 {
                    st.sim_lit_fast_3step_full += 1;
                    st.sim_refills_base += 1;
                    st.sim_refills_5b_single += 1;
                    bc_base = 59;
                    bc_5b = 59;
                    step_in_iter = 0;
                }
            }
        } else if sym == 256 {
            st.lit_run_hist[bucket_lit_run(pending_lit_run)] += 1;
            st.lit_runs_count += 1;
            flush_lit_queue(st, &mut lit_queue, &mut pending_5a_bits, None);
            // Simulate 5A 3-step refills on flushed lit tokens (plus match tokens interspersed)
            for &tb in &pending_5a_bits {
                if tb > 11 {
                    st.sim_5a_lit_sub_hits += 1;
                    st.sim_5a_refills += 1;
                    step_in_iter_5a = 0;
                } else {
                    step_in_iter_5a += 1;
                    if step_in_iter_5a == 3 {
                        st.sim_5a_3step_full += 1;
                        st.sim_5a_refills += 1;
                        step_in_iter_5a = 0;
                    }
                }
            }
            pending_5a_bits.clear();
            let _ = step_in_iter_5a;
            break;
        } else if sym <= 285 {
            let li = sym - 257;
            let le = LEN_EXTRA[li] as u32;
            let lv = br.take(le)?;
            let len = LEN_BASE[li] as usize + lv as usize;
            let (dsym, dbits) = dt.decode(br)?;
            if dsym >= 30 {
                return Err("bad dist sym");
            }
            let de = DIST_EXTRA[dsym] as u32;
            let dv = br.take(de)?;
            let dist = DIST_BASE[dsym] as usize + dv as usize;
            if dist == 0 || dist > out.len() {
                return Err("dist too far back");
            }
            for _ in 0..len {
                let b = out[out.len() - dist];
                out.push(b);
            }

            st.total_matches += 1;
            st.total_match_bytes += len as u64;
            st.total_len_bits += lbits as u64;
            st.total_len_extra_bits += le as u64;
            st.total_dist_bits += dbits as u64;
            st.total_dist_extra_bits += de as u64;
            if lbits > 11 {
                st.total_lit_sub_hits += 1;
            }
            if dbits > 8 {
                st.total_dist_sub_hits += 1;
            }
            if let Some(pl) = prev_is_lit {
                if pl {
                    st.adj_lit_len += 1;
                } else {
                    st.adj_len_len += 1;
                }
            }
            prev_is_lit = Some(false);
            st.lit_run_hist[bucket_lit_run(pending_lit_run)] += 1;
            st.lit_runs_count += 1;
            pending_lit_run = 0;

            flush_lit_queue(st, &mut lit_queue, &mut pending_5a_bits, Some(lbits as u8));
            for &tb in &pending_5a_bits {
                if tb > 11 {
                    st.sim_5a_lit_sub_hits += 1;
                    st.sim_5a_refills += 1;
                    step_in_iter_5a = 0;
                } else {
                    step_in_iter_5a += 1;
                    if step_in_iter_5a == 3 {
                        st.sim_5a_3step_full += 1;
                        st.sim_5a_refills += 1;
                        step_in_iter_5a = 0;
                    }
                }
            }
            pending_5a_bits.clear();
            match step_in_iter_5a {
                0 => st.sim_5a_0step_exit += 1,
                1 => st.sim_5a_1step_exit += 1,
                _ => st.sim_5a_2step_exit += 1,
            }
            st.sim_5a_refills += 1; // match end refill
            step_in_iter_5a = 0;

            // Base fast_bce loop exit counting
            match step_in_iter {
                0 => st.sim_lit_fast_0step_exit += 1,
                1 => st.sim_lit_fast_1step_exit += 1,
                _ => st.sim_lit_fast_2step_exit += 1,
            }
            if lbits > 11 {
                st.sim_lit_sub_hits_fast += 1;
            }
            bc_base = bc_base.saturating_sub(lbits + le);
            if dbits > 8 {
                st.sim_dist_sub_hits_fast += 1;
                st.sim_dist_exc_refills += 1;
            }
            if bc_base < 39 {
                st.sim_match_cond_refills_base += 1;
                st.sim_refills_base += 1;
            }
            // Base fast_bce ALSO does unconditional refill after consuming dist!
            st.sim_refills_base += 1;
            bc_base = 59;

            // Variant 5B single-refill match path: refill once unconditionally BEFORE dist,
            // covering len_extra(5) + dist(15) + dist_extra(13) + next_lit(11) = 44 <= 56.
            st.sim_refills_5b_single += 1;
            bc_5b = 59;
            let _ = bc_5b;
            step_in_iter = 0;
        } else {
            return Err("invalid lit/len sym");
        }
    }
    Ok(())
}
