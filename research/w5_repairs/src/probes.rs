//! Defect reproducer micro-probes and diagnostic counters for all 4 Wave 4 cross-cutting defects.

use upigz_integration_candidate::bitwriter::{apply_ops, wrap_gzip, BitWriter, GzipOpts, Op};
use upigz_integration_candidate::fast_bce::{Decoder as FastBceDecoder, DB, DIST_ENOUGH, LB, LIT_ENOUGH};
use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::gzip::parse_header;
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, RingLinear, TokenDecoder, TokenStream, WINDOW,
};
use upigz_integration_candidate::m3a::RewindSize;

/// Synthetic match micro-probe descriptor matching Wave 4 Peer 1 probes.
#[derive(Clone, Copy, Debug)]
pub struct MatchProbeSpec {
    pub name: &'static str,
    pub dist: usize,
    pub len: usize,
    pub matches: usize,
    pub lit_prefix: usize,
}

pub const MATCH_PROBES: &[MatchProbeSpec] = &[
    MatchProbeSpec {
        name: "match_d1_len16",
        dist: 1,
        len: 16,
        matches: 40_000,
        lit_prefix: 1,
    },
    MatchProbeSpec {
        name: "match_d1_len258",
        dist: 1,
        len: 258,
        matches: 10_000,
        lit_prefix: 1,
    },
    MatchProbeSpec {
        name: "match_d4_len64",
        dist: 4,
        len: 64,
        matches: 40_000,
        lit_prefix: 4,
    },
    MatchProbeSpec {
        name: "match_d16_len64",
        dist: 16,
        len: 64,
        matches: 40_000,
        lit_prefix: 16,
    },
    MatchProbeSpec {
        name: "match_d1000_len16",
        dist: 1000,
        len: 16,
        matches: 40_000,
        lit_prefix: 1000,
    },
    MatchProbeSpec {
        name: "match_d1000_len258",
        dist: 1000,
        len: 258,
        matches: 10_000,
        lit_prefix: 1000,
    },
];

pub fn lookup_match_probe(name: &str) -> Option<MatchProbeSpec> {
    MATCH_PROBES.iter().copied().find(|p| p.name == name)
}

/// Build a fixed-Huffman DEFLATE stream + expected raw payload for a match micro-probe.
pub fn build_match_probe(spec: MatchProbeSpec) -> (Vec<u8>, Vec<u8>, u32) {
    let mut ops = Vec::with_capacity(spec.lit_prefix + spec.matches);
    for i in 0..spec.lit_prefix {
        ops.push(Op::Lit(((i.wrapping_mul(37)) ^ 0x5A) as u8));
    }
    for _ in 0..spec.matches {
        ops.push(Op::Match(spec.len, spec.dist));
    }
    let raw = apply_ops(&[], &ops).expect("valid synthetic match ops");
    let mut bw = BitWriter::new();
    bw.fixed_block(true, &ops);
    let deflate = bw.finish();
    let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
    let crc = crc32fast::hash(&raw);
    (gz, raw, crc)
}

/// Run baseline `m3a` Pass 1 + Pass 2 on a single DEFLATE body inside a gzip buffer.
pub fn run_baseline_match_probe(spec: MatchProbeSpec, phase: &str) -> Result<(usize, u32), &'static str> {
    let (gz, raw, want_crc) = build_match_probe(spec);
    let padded = pad_input(&gz);
    let body = parse_header(&gz, 0)?;
    if phase == "none" {
        return Ok((raw.len(), want_crc));
    }
    if phase == "direct" {
        let mut dec = FastBceDecoder::default();
        let mut out = vec![0u8; raw.len() + 336];
        let (n, _) = dec.decode(&padded, body, &mut out, raw.len() + 16)?;
        let crc = crc32fast::hash(&out[..n]);
        assert_eq!(n, raw.len());
        assert_eq!(crc, want_crc);
        return Ok((n, crc));
    }
    let mut dec = TokenDecoder::default();
    let mut tok = TokenStream::default();
    let mut ring = RingLinear::new(RewindSize::R192K);
    let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
    dec.run_tokens_fused_lin_start_bce(&padded, body as u64 * 8, u64::MAX, &mut tok, &mut ring, &mut phi)?;
    tok.finalize_cmds();
    if phase == "p1" {
        return Ok((tok.out_len, want_crc));
    }
    let window = [0u8; WINDOW];
    let mut out = vec![0u8; tok.out_len];
    let crc = replay_u8_fast_bce_direct_crc_stripe(&tok, &window, 0, &mut out)?;
    assert_eq!(out.len(), raw.len());
    assert_eq!(crc, want_crc);
    Ok((out.len(), crc))
}

/// Defect 3 census: count Huffman dynamic blocks hitting `min_len > bits`, `max_len > bits`,
/// or incomplete (`left != 0`) across a gzip buffer (for both lit/len `LB=11` and dist `DB=8`).
#[derive(Default, Debug, Clone, Copy)]
pub struct TableCensus {
    pub dyn_blocks: u64,
    pub lit_max_gt_11: u64,
    pub lit_min_gt_11: u64,
    pub lit_incomplete: u64,
    pub dist_max_gt_8: u64,
    pub dist_min_gt_8: u64,
    pub dist_incomplete: u64,
    pub dist_empty: u64,
    pub build_opt_fallback_lit: u64,
    pub build_opt_fallback_dist: u64,
}

/// Inspect `fast_bce::build_opt` fallback triggers on a given code-length slice.
pub fn classify_code_lens(lens: &[u8], bits: u32) -> (bool, bool, bool, bool) {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    for &l in lens {
        let lu = l as usize;
        count[lu] += 1;
        if lu != 0 {
            if lu > max_len {
                max_len = lu;
            }
            if lu < min_len {
                min_len = lu;
            }
        }
    }
    count[0] = 0;
    if max_len == 0 {
        return (false, false, false, true);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return (false, false, true, false);
        }
    }
    let max_gt = max_len as u32 > bits;
    let min_gt = min_len as u32 > bits;
    let incomplete = left != 0;
    (max_gt, min_gt, incomplete, false)
}

/// Simple bit reader for dynamic block Huffman table census.
struct CensusBits<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> CensusBits<'a> {
    fn take(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..n {
            let bi = self.bit + i;
            let byte = *self.data.get(bi / 8)?;
            v |= (((byte >> (bi % 8)) & 1) as u32) << i;
        }
        self.bit += n;
        Some(v)
    }
    fn align(&mut self) {
        let r = self.bit % 8;
        if r != 0 {
            self.bit += 8 - r;
        }
    }
}

/// Walk all gzip members and count dynamic block table characteristics using `fast_bce`
/// for accurate block-end positions (pure diagnostic, never used on hot path).
pub fn census_tables(gz: &[u8]) -> Result<TableCensus, &'static str> {
    let mut c = TableCensus::default();
    let mut lit_tbl = [0u32; LIT_ENOUGH];
    let mut dist_tbl = [0u32; DIST_ENOUGH];
    let cl_order: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut pos = 0usize;
    while pos < gz.len() {
        let body = parse_header(gz, pos)?;
        let mut b = CensusBits {
            data: gz,
            bit: body * 8,
        };
        loop {
            let bfinal = b.take(1).ok_or("eof")?;
            let btype = b.take(2).ok_or("eof")?;
            if btype == 0 {
                b.align();
                let len = b.take(16).ok_or("eof")? as usize;
                let nlen = b.take(16).ok_or("eof")? as usize;
                if (len ^ nlen) != 0xffff {
                    return Err("bad stored len");
                }
                b.bit += len * 8;
            } else if btype == 1 {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                let d = [5u8; 32];
                build_census_tbl(&mut lit_tbl, &l, LB, census_lit_entry)?;
                build_census_tbl(&mut dist_tbl, &d, DB, census_dist_entry)?;
                // Walk symbols using tables
                loop {
                    let sym = decode_one_census(&mut b, &lit_tbl, LB)?;
                    if sym < 256 {
                        continue;
                    }
                    if sym == 256 {
                        break;
                    }
                    let le = [
                        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5,
                        5, 5, 5, 0,
                    ][(sym - 257) as usize];
                    let _ = b.take(le).ok_or("eof")?;
                    let ds = decode_one_census(&mut b, &dist_tbl, DB)?;
                    let de = [
                        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10,
                        11, 11, 12, 12, 13, 13,
                    ][ds as usize];
                    let _ = b.take(de).ok_or("eof")?;
                }
            } else if btype == 2 {
                c.dyn_blocks += 1;
                let hlit = b.take(5).ok_or("eof")? as usize + 257;
                let hdist = b.take(5).ok_or("eof")? as usize + 1;
                let hclen = b.take(4).ok_or("eof")? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    return Err("bad hlit/hdist");
                }
                let mut pl = [0u8; 19];
                for i in 0..hclen {
                    pl[cl_order[i]] = b.take(3).ok_or("eof")? as u8;
                }
                let mut pt = [0u32; 128];
                build_census_tbl(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
                let total = hlit + hdist;
                let mut l = [0u8; 320];
                let mut i = 0usize;
                while i < total {
                    let mut peek = 0u32;
                    for k in 0..7 {
                        let bi = b.bit + k;
                        if let Some(&byte) = b.data.get(bi / 8) {
                            peek |= (((byte >> (bi % 8)) & 1) as u32) << k;
                        }
                    }
                    let e = pt[peek as usize];
                    let sym = (e >> 16) as usize;
                    let len = (e & 0x3f) as usize;
                    b.bit += len;
                    if sym < 16 {
                        l[i] = sym as u8;
                        i += 1;
                    } else if sym == 16 {
                        let rep = b.take(2).ok_or("eof")? as usize + 3;
                        let v = l[i - 1];
                        l[i..i + rep].fill(v);
                        i += rep;
                    } else if sym == 17 {
                        let rep = b.take(3).ok_or("eof")? as usize + 3;
                        i += rep;
                    } else {
                        let rep = b.take(7).ok_or("eof")? as usize + 11;
                        i += rep;
                    }
                }
                let (lm, lmin, li, _) = classify_code_lens(&l[..hlit], LB);
                let (dm, dmin, di, de) = classify_code_lens(&l[hlit..total], DB);
                if lm {
                    c.lit_max_gt_11 += 1;
                }
                if lmin {
                    c.lit_min_gt_11 += 1;
                }
                if li {
                    c.lit_incomplete += 1;
                }
                if lmin || li {
                    c.build_opt_fallback_lit += 1;
                }
                if dm {
                    c.dist_max_gt_8 += 1;
                }
                if dmin {
                    c.dist_min_gt_8 += 1;
                }
                if di {
                    c.dist_incomplete += 1;
                }
                if de {
                    c.dist_empty += 1;
                }
                if dmin || di || de {
                    c.build_opt_fallback_dist += 1;
                }
                build_census_tbl(&mut lit_tbl, &l[..hlit], LB, census_lit_entry)?;
                build_census_tbl(&mut dist_tbl, &l[hlit..total], DB, census_dist_entry)?;
                loop {
                    let sym = decode_one_census(&mut b, &lit_tbl, LB)?;
                    if sym < 256 {
                        continue;
                    }
                    if sym == 256 {
                        break;
                    }
                    let le = [
                        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5,
                        5, 5, 5, 0,
                    ][(sym - 257) as usize];
                    let _ = b.take(le).ok_or("eof")?;
                    let ds = decode_one_census(&mut b, &dist_tbl, DB)?;
                    let de = [
                        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10,
                        11, 11, 12, 12, 13, 13,
                    ][ds as usize];
                    let _ = b.take(de).ok_or("eof")?;
                }
            } else {
                return Err("reserved btype");
            }
            if bfinal == 1 {
                b.align();
                break;
            }
        }
        pos = b.bit / 8 + 8;
    }
    Ok(c)
}

fn census_lit_entry(sym: usize, l: u32) -> u32 {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    match sym {
        0..=255 => (1 << 31) | ((sym as u32) << 16) | (l << 8) | l,
        256 => (1 << 15) | (1 << 13) | (l << 8) | l,
        257..=285 => ((LEN_BASE[sym - 257] as u32) << 16) | (l << 8) | l,
        _ => (1 << 15) | l,
    }
}

fn census_dist_entry(sym: usize, l: u32) -> u32 {
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | l
    } else {
        (1 << 15) | l
    }
}

fn build_census_tbl<F: Fn(usize, u32) -> u32>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), &'static str> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return Err("over-subscribed");
        }
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let main = 1usize << bits;
    table[..main].fill(1 << 15);
    let mut rev = [0u32; 288];
    let mut prefix_max = [0u8; 1 << LB];
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let c = next[l as usize];
        next[l as usize] += 1;
        let r = c.reverse_bits() >> (32 - l as u32);
        rev[s] = r;
        if l as u32 > bits {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for p in 0..main {
        if prefix_max[p] != 0 {
            let sb = prefix_max[p] as u32 - bits;
            table[end..end + (1 << sb)].fill(1 << 15);
            table[p] = (1 << 15) | (1 << 14) | ((end as u32) << 16) | (sb << 8) | bits;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= bits {
            let e = entry(s, l);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = entry(s, l - bits);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> bits) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - bits);
            }
        }
    }
    Ok(())
}

fn decode_one_census(b: &mut CensusBits<'_>, tbl: &[u32], bits: u32) -> Result<u32, &'static str> {
    let mut peek = 0u32;
    for k in 0..bits as usize {
        let bi = b.bit + k;
        if let Some(&byte) = b.data.get(bi / 8) {
            peek |= (((byte >> (bi % 8)) & 1) as u32) << k;
        }
    }
    let mut e = tbl[peek as usize];
    const EXC: u32 = 1 << 15;
    const SUB: u32 = 1 << 14;
    const EOB: u32 = 1 << 13;
    const LIT: u32 = 1 << 31;
    let is_lit_table = bits == LB;
    if is_lit_table {
        if e & LIT != 0 {
            b.bit += ((e >> 8) & 0xf) as usize;
            return Ok((e >> 16) & 0xff);
        }
        if e & EXC != 0 && e & SUB != 0 {
            b.bit += bits as usize;
            let sb = ((e >> 8) & 0xf) as usize;
            let off = ((e >> 16) & 0x7fff) as usize;
            let sub_p = b.take(0).unwrap();
            let _ = sub_p;
            let mut sp = 0u32;
            for k in 0..sb {
                let bi = b.bit + k;
                if let Some(&byte) = b.data.get(bi / 8) {
                    sp |= (((byte >> (bi % 8)) & 1) as u32) << k;
                }
            }
            e = tbl[off + sp as usize];
            if e & LIT != 0 {
                b.bit += ((e >> 8) & 0xf) as usize;
                return Ok((e >> 16) & 0xff);
            }
            if e & EXC != 0 && e & EOB != 0 {
                b.bit += ((e >> 8) & 0xf) as usize;
                return Ok(256);
            }
            // length code
            let base = (e >> 16) as usize;
            b.bit += ((e >> 8) & 0xf) as usize;
            return Ok(len_base_to_sym(base));
        }
        if e & EXC != 0 && e & EOB != 0 {
            b.bit += ((e >> 8) & 0xf) as usize;
            return Ok(256);
        }
        let base = (e >> 16) as usize;
        b.bit += ((e >> 8) & 0xf) as usize;
        Ok(len_base_to_sym(base))
    } else {
        if e & EXC != 0 && e & SUB != 0 {
            b.bit += bits as usize;
            let sb = ((e >> 8) & 0xf) as usize;
            let off = ((e >> 16) & 0x7fff) as usize;
            let mut sp = 0u32;
            for k in 0..sb {
                let bi = b.bit + k;
                if let Some(&byte) = b.data.get(bi / 8) {
                    sp |= (((byte >> (bi % 8)) & 1) as u32) << k;
                }
            }
            e = tbl[off + sp as usize];
        }
        let base = (e >> 16) as usize;
        b.bit += ((e >> 8) & 0xf) as usize;
        Ok(dist_base_to_sym(base))
    }
}

fn len_base_to_sym(base: usize) -> u32 {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    for (i, &b) in LEN_BASE.iter().enumerate() {
        if b as usize == base {
            return (257 + i) as u32;
        }
    }
    257
}

fn dist_base_to_sym(base: usize) -> u32 {
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    for (i, &b) in DIST_BASE.iter().enumerate() {
        if b as usize == base {
            return i as u32;
        }
    }
    0
}

/// Inspect Defect 2 baseline `find_chunks_parallel_nibble` across a gzip file (single member view
/// matching `m3a/pipeline.rs`).
pub fn baseline_finder_stats(gz: &[u8], chunk_bytes: usize) -> (usize, usize, Vec<u64>) {
    let padded = pad_input(gz);
    let mut members = 0usize;
    let pos = 0usize;
    let mut total_starts = 0usize;
    let mut first_starts = Vec::new();
    while pos < gz.len() {
        members += 1;
        let body = parse_header(gz, pos).expect("valid header");
        let body_end = gz.len() - 8;
        let s = find_chunks_parallel_nibble(&padded, body, body_end, chunk_bytes, 1);
        total_starts += s.len().saturating_sub(1);
        if members == 1 {
            first_starts = s;
        }
        // Only run first member view since m3a/pipeline.rs passes body_end = data_len - 8.
        break;
    }
    (members, total_starts, first_starts)
}
