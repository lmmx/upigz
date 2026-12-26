//! Exact DEFLATE stream telemetry for CP1 per-lever pricing.
//!
//! Records block counts, symbol/match distributions, distance buckets,
//! match-length buckets, literal-run lengths, subtable hits, and refills.

use upigz_integration_candidate::m3a::gzip::parse_header;

#[derive(Clone, Debug, Default)]
pub struct StreamTelemetry {
    pub raw_bytes: u64,
    pub gz_bytes: u64,
    pub members: u64,
    pub blocks_stored: u64,
    pub blocks_fixed: u64,
    pub blocks_dynamic: u64,
    pub stored_bytes: u64,
    pub total_lits: u64,
    pub total_matches: u64,
    pub lit_subtable_hits: u64,
    pub dist_subtable_hits: u64,
    // Distance buckets
    pub dist_1: u64,
    pub dist_2_7: u64,
    pub dist_8_15: u64,
    pub dist_16_31: u64,
    pub dist_32_plus: u64,
    pub dist_ge_len: u64,
    pub dist_ge_rounded32: u64,
    pub dist_ge_rounded16: u64,
    pub dist_ge_rounded8: u64,
    // Length buckets
    pub len_3_8: u64,
    pub len_9_16: u64,
    pub len_17_32: u64,
    pub len_33_plus: u64,
    pub match_bytes: u64,
    // Literal run lengths before a match/EOB
    pub litrun_0: u64,
    pub litrun_1: u64,
    pub litrun_2: u64,
    pub litrun_3: u64,
    pub litrun_4_plus: u64,
    // Dynamic header details
    pub dyn_hclen_sum: u64,
    pub dyn_hlit_sum: u64,
    pub dyn_hdist_sum: u64,
    pub dyn_pre_syms: u64,
    pub dyn_rle16: u64,
    pub dyn_rle17: u64,
    pub dyn_rle18: u64,
    pub dyn_sub_lit_tables: u64,
    pub dyn_sub_dist_tables: u64,
    pub dyn_main_lit_max_gt11: u64,
    pub dyn_main_dist_max_gt8: u64,
}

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

struct BitR<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> BitR<'a> {
    fn new(inp: &'a [u8], pos: usize) -> Self {
        Self { inp, pos, bb: 0, bc: 0 }
    }
    fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.inp.len() {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }
    fn take(&mut self, n: u32) -> Result<u32, &'static str> {
        if self.bc < n {
            self.refill();
        }
        if self.bc < n {
            return Err("eof");
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }
}

struct Huff {
    table: Vec<(u16, u8)>, // (sym, len)
    max_len: u8,
}

impl Huff {
    fn build(lens: &[u8]) -> Result<Self, &'static str> {
        let max_len = *lens.iter().max().unwrap_or(&0);
        if max_len == 0 {
            return Ok(Self { table: vec![(0, 0)], max_len: 0 });
        }
        let mut count = [0u16; 16];
        for &l in lens {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for l in 1..=15 {
            code = (code + count[l - 1] as u32) << 1;
            next[l] = code;
        }
        let size = 1usize << max_len;
        let mut table = vec![(u16::MAX, 0u8); size];
        for (sym, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            let r = (c.reverse_bits() >> (32 - l as u32)) as usize;
            let step = 1usize << l;
            let mut idx = r;
            while idx < size {
                table[idx] = (sym as u16, l);
                idx += step;
            }
        }
        Ok(Self { table, max_len })
    }

    fn decode(&self, b: &mut BitR<'_>) -> Result<(u16, u8), &'static str> {
        if self.max_len == 0 {
            return Err("empty table");
        }
        if b.bc < self.max_len as u32 {
            b.refill();
        }
        let mask = (1u64 << self.max_len) - 1;
        let (sym, l) = self.table[(b.bb & mask) as usize];
        if l == 0 || b.bc < l as u32 {
            return Err("bad huff");
        }
        b.bb >>= l;
        b.bc -= l as u32;
        Ok((sym, l))
    }
}

pub fn collect_telemetry(data: &[u8]) -> Result<StreamTelemetry, &'static str> {
    let mut t = StreamTelemetry::default();
    t.gz_bytes = data.len() as u64;
    let mut off = 0usize;
    while off < data.len() {
        t.members += 1;
        let body = parse_header(data, off)?;
        let mut b = BitR::new(data, body);
        loop {
            let bfinal = b.take(1)?;
            let btype = b.take(2)?;
            match btype {
                0 => {
                    t.blocks_stored += 1;
                    b.align();
                    let p = b.byte_pos();
                    let len = u16::from_le_bytes([data[p], data[p + 1]]) as usize;
                    t.stored_bytes += len as u64;
                    t.raw_bytes += len as u64;
                    b = BitR::new(data, p + 4 + len);
                }
                1 | 2 => {
                    let (ll_lens, d_lens) = if btype == 1 {
                        t.blocks_fixed += 1;
                        let mut ll = vec![0u8; 288];
                        ll[..144].fill(8);
                        ll[144..256].fill(9);
                        ll[256..280].fill(7);
                        ll[280..288].fill(8);
                        (ll, vec![5u8; 32])
                    } else {
                        t.blocks_dynamic += 1;
                        let hlit = b.take(5)? as usize + 257;
                        let hdist = b.take(5)? as usize + 1;
                        let hclen = b.take(4)? as usize + 4;
                        t.dyn_hlit_sum += hlit as u64;
                        t.dyn_hdist_sum += hdist as u64;
                        t.dyn_hclen_sum += hclen as u64;
                        const ORD: [usize; 19] = [
                            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                        ];
                        let mut pl = [0u8; 19];
                        for &i in &ORD[..hclen] {
                            pl[i] = b.take(3)? as u8;
                        }
                        let pt = Huff::build(&pl)?;
                        let total = hlit + hdist;
                        let mut lens = vec![0u8; total];
                        let mut i = 0usize;
                        while i < total {
                            let (sym, _) = pt.decode(&mut b)?;
                            t.dyn_pre_syms += 1;
                            if sym < 16 {
                                lens[i] = sym as u8;
                                i += 1;
                            } else if sym == 16 {
                                t.dyn_rle16 += 1;
                                let n = 3 + b.take(2)? as usize;
                                let v = lens[i - 1];
                                lens[i..i + n].fill(v);
                                i += n;
                            } else if sym == 17 {
                                t.dyn_rle17 += 1;
                                let n = 3 + b.take(3)? as usize;
                                i += n;
                            } else {
                                t.dyn_rle18 += 1;
                                let n = 11 + b.take(7)? as usize;
                                i += n;
                            }
                        }
                        let ll = lens[..hlit].to_vec();
                        let dl = lens[hlit..total].to_vec();
                        if ll.iter().copied().max().unwrap_or(0) > 11 {
                            t.dyn_main_lit_max_gt11 += 1;
                        }
                        if dl.iter().copied().max().unwrap_or(0) > 8 {
                            t.dyn_main_dist_max_gt8 += 1;
                        }
                        (ll, dl)
                    };
                    let lh = Huff::build(&ll_lens)?;
                    let dh = Huff::build(&d_lens)?;
                    let mut litrun = 0u64;
                    loop {
                        let (sym, l) = lh.decode(&mut b)?;
                        if l > 11 {
                            t.lit_subtable_hits += 1;
                        }
                        if sym < 256 {
                            t.total_lits += 1;
                            t.raw_bytes += 1;
                            litrun += 1;
                        } else if sym == 256 {
                            break;
                        } else {
                            match litrun {
                                0 => t.litrun_0 += 1,
                                1 => t.litrun_1 += 1,
                                2 => t.litrun_2 += 1,
                                3 => t.litrun_3 += 1,
                                _ => t.litrun_4_plus += 1,
                            }
                            litrun = 0;
                            let li = (sym - 257) as usize;
                            let len = LEN_BASE[li] as usize + b.take(LEN_EXTRA[li] as u32)? as usize;
                            let (dsym, dl) = dh.decode(&mut b)?;
                            if dl > 8 {
                                t.dist_subtable_hits += 1;
                            }
                            let dist = DIST_BASE[dsym as usize] as usize
                                + b.take(DIST_EXTRA[dsym as usize] as u32)? as usize;
                            t.total_matches += 1;
                            t.match_bytes += len as u64;
                            t.raw_bytes += len as u64;
                            if dist == 1 {
                                t.dist_1 += 1;
                            } else if dist < 8 {
                                t.dist_2_7 += 1;
                            } else if dist < 16 {
                                t.dist_8_15 += 1;
                            } else if dist < 32 {
                                t.dist_16_31 += 1;
                            } else {
                                t.dist_32_plus += 1;
                            }
                            if dist >= len {
                                t.dist_ge_len += 1;
                            }
                            if dist >= ((len + 31) & !31) {
                                t.dist_ge_rounded32 += 1;
                            }
                            if dist >= ((len + 15) & !15) {
                                t.dist_ge_rounded16 += 1;
                            }
                            if dist >= ((len + 7) & !7) {
                                t.dist_ge_rounded8 += 1;
                            }
                            if len <= 8 {
                                t.len_3_8 += 1;
                            } else if len <= 16 {
                                t.len_9_16 += 1;
                            } else if len <= 32 {
                                t.len_17_32 += 1;
                            } else {
                                t.len_33_plus += 1;
                            }
                        }
                    }
                }
                _ => return Err("bad btype"),
            }
            if bfinal == 1 {
                b.align();
                off = b.byte_pos() + 8;
                break;
            }
        }
    }
    Ok(t)
}
