//! Host-independent algorithmic census over speculative chunks, including exact
//! LZ77 backward reachability from the final 32 KiB `Φ_k`.

use crate::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH, SUB,
};
use crate::gz::WINDOW;
use std::collections::BTreeMap;

pub const MATCH_LEN_LABELS: [&str; 12] = [
    "3", "4", "5-6", "7-8", "9-12", "13-16", "17-24", "25-32", "33-64", "65-128", "129-257", "258",
];

#[inline]
pub fn match_len_bucket(len: usize) -> usize {
    match len {
        3 => 0,
        4 => 1,
        5..=6 => 2,
        7..=8 => 3,
        9..=12 => 4,
        13..=16 => 5,
        17..=24 => 6,
        25..=32 => 7,
        33..=64 => 8,
        65..=128 => 9,
        129..=257 => 10,
        _ => 11,
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl Bits<'_> {
    fn at(inp: &[u8], bitpos: u64) -> Result<Bits<'_>, Err> {
        let mut b = Bits {
            inp,
            pos: (bitpos / 8) as usize,
            bb: 0,
            bc: 0,
        };
        let skip = (bitpos % 8) as u32;
        if skip != 0 {
            b.take(skip)?;
        }
        Ok(b)
    }
    fn refill(&mut self) -> Result<(), Err> {
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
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
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }
}

#[derive(Clone)]
pub struct ChunkCensus {
    pub len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub phi: [u16; WINDOW],

    pub blocks_stored: u64,
    pub blocks_fixed: u64,
    pub blocks_dynamic: u64,
    pub block_sizes: Vec<usize>,

    pub literals: u64,
    pub matches: u64,
    pub match_bytes: u64,
    pub match_len_hist: [u64; 12],
    pub dist_eq_1: u64,
    pub dist_lt_8: u64,
    pub dist_lt_len: u64,

    pub markers: u64,
    pub marker_matches: u64,
    pub marker_runs: u64,
    pub run_len_hist: BTreeMap<u32, u64>,
    pub body_win_refs: usize,
    pub phi_active_dom: usize,
    pub phi_markers: usize,
    pub last_marker: Option<usize>,

    // Backward reachability from final 32 KiB
    pub reachable_bytes: u64,
    pub reachable_pre_tail_bytes: u64,
    pub pre_tail_bytes: u64,
    pub reachable_tokens: u64,
    pub reachable_lit_tokens: u64,
    pub reachable_match_tokens: u64,
}

pub struct CensusDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for CensusDecoder {
    fn default() -> Self {
        CensusDecoder {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl CensusDecoder {
    pub fn run_chunk(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
    ) -> Result<ChunkCensus, Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut out: Vec<u16> = Vec::with_capacity(WINDOW + (1 << 18));
        for i in 0..WINDOW as u16 {
            out.push(256 + i);
        }
        let mut src_dist: Vec<u16> = Vec::with_capacity(1 << 18);
        let mut tok_id: Vec<u32> = Vec::with_capacity(1 << 18);
        let mut tok_is_match: Vec<u8> = Vec::with_capacity(1 << 18);

        let mut blocks_stored = 0u64;
        let mut blocks_fixed = 0u64;
        let mut blocks_dynamic = 0u64;
        let mut block_sizes: Vec<usize> = Vec::new();

        let mut literals = 0u64;
        let mut matches = 0u64;
        let mut match_bytes = 0u64;
        let mut match_len_hist = [0u64; 12];
        let mut dist_eq_1 = 0u64;
        let mut dist_lt_8 = 0u64;
        let mut dist_lt_len = 0u64;
        let mut marker_matches = 0u64;

        let end_bitpos: u64;
        let finished: bool;

        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                end_bitpos = bp;
                finished = false;
                break;
            }
            let block_start_len = out.len();
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            match t {
                0 => {
                    blocks_stored += 1;
                    b.align();
                    let p = b.byte_pos();
                    let h = inp.get(p..p + 4).ok_or("input overrun")?;
                    let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                    if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                        return Err("stored length mismatch");
                    }
                    let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                    for &x in src {
                        let tid = tok_is_match.len() as u32;
                        out.push(x as u16);
                        src_dist.push(0);
                        tok_id.push(tid);
                        tok_is_match.push(0);
                        literals += 1;
                    }
                    b = Bits {
                        inp,
                        pos: p + 4 + len,
                        bb: 0,
                        bc: 0,
                    };
                }
                1 | 2 => {
                    if t == 1 {
                        blocks_fixed += 1;
                        let mut l = [0u8; 320];
                        l[..144].fill(8);
                        l[144..256].fill(9);
                        l[256..280].fill(7);
                        l[280..288].fill(8);
                        l[288..320].fill(5);
                        build(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                        build(&mut self.dist[..], &l[288..320], DB, dist_entry)?;
                    } else {
                        blocks_dynamic += 1;
                        self.dynamic(&mut b)?;
                    }
                    loop {
                        if b.bc < 48 {
                            b.refill()?;
                        }
                        let mut e = self.lit[(b.bb & ((1 << LB) - 1)) as usize];
                        if e & SUB != 0 {
                            b.bb >>= e & 0x3f;
                            b.bc -= e & 0xff;
                            e = self.lit[((e >> 16) & 0x7fff) as usize
                                + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                        }
                        let saved = b.bb;
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        if e & LIT != 0 {
                            let tid = tok_is_match.len() as u32;
                            out.push(((e >> 16) & 0xff) as u16);
                            src_dist.push(0);
                            tok_id.push(tid);
                            tok_is_match.push(0);
                            literals += 1;
                            continue;
                        }
                        if e & EXC != 0 {
                            if e & EOB != 0 {
                                break;
                            }
                            return Err("invalid literal/length code");
                        }
                        let len = (e >> 16) as usize
                            + ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize;
                        let mut d = self.dist[(b.bb & ((1 << DB) - 1)) as usize];
                        if d & SUB != 0 {
                            b.bb >>= d & 0x3f;
                            b.bc -= d & 0xff;
                            d = self.dist[((d >> 16) & 0x7fff) as usize
                                + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                        }
                        if d & EXC != 0 {
                            return Err("invalid distance code");
                        }
                        let saved = b.bb;
                        b.bb >>= d & 0x3f;
                        b.bc -= d & 0xff;
                        let dst = (d >> 16) as usize
                            + ((saved & !(u64::MAX << (d & 0x3f))) >> ((d >> 8) & 0xf)) as usize;
                        if dst > out.len() {
                            return Err("distance too far back");
                        }
                        let tid = tok_is_match.len() as u32;
                        tok_is_match.push(1);
                        let s = out.len() - dst;
                        let mut any_marker = false;
                        for k in 0..len {
                            let v = out[s + k];
                            any_marker |= v >= 256;
                            out.push(v);
                            src_dist.push(dst as u16);
                            tok_id.push(tid);
                        }
                        matches += 1;
                        match_bytes += len as u64;
                        match_len_hist[match_len_bucket(len)] += 1;
                        if dst == 1 {
                            dist_eq_1 += 1;
                        }
                        if dst < 8 {
                            dist_lt_8 += 1;
                        }
                        if dst < len {
                            dist_lt_len += 1;
                        }
                        if any_marker {
                            marker_matches += 1;
                        }
                    }
                }
                _ => return Err("invalid block type"),
            }
            block_sizes.push(out.len() - block_start_len);
            if last {
                b.align();
                end_bitpos = b.bitpos();
                finished = true;
                break;
            }
        }

        let dec = &out[WINDOW..];
        let chunk_len = dec.len();

        // Final 32 KiB Φ_k
        let mut phi = [0u16; WINDOW];
        phi.copy_from_slice(&out[out.len() - WINDOW..out.len()]);

        // Marker census & run lengths
        let mut markers = 0u64;
        let mut last_marker = None;
        let mut body_seen = vec![false; WINDOW];
        let mut marker_runs = 0u64;
        let mut run_len_hist: BTreeMap<u32, u64> = BTreeMap::new();
        let mut cur_run = 0u32;
        let mut prev_marker: Option<u16> = None;

        for (i, &v) in dec.iter().enumerate() {
            if v >= 256 {
                markers += 1;
                last_marker = Some(i);
                body_seen[(v - 256) as usize] = true;
                if let Some(p) = prev_marker {
                    if p + 1 == v {
                        cur_run += 1;
                    } else {
                        *run_len_hist.entry(cur_run).or_insert(0) += 1;
                        marker_runs += 1;
                        cur_run = 1;
                    }
                } else {
                    marker_runs += 1;
                    cur_run = 1;
                }
                prev_marker = Some(v);
            } else {
                if cur_run > 0 {
                    *run_len_hist.entry(cur_run).or_insert(0) += 1;
                    cur_run = 0;
                }
                prev_marker = None;
            }
        }
        if cur_run > 0 {
            *run_len_hist.entry(cur_run).or_insert(0) += 1;
        }
        let body_win_refs = body_seen.iter().filter(|&&x| x).count();

        let mut phi_seen = vec![false; WINDOW];
        let mut phi_markers = 0usize;
        for &v in &phi {
            if v >= 256 {
                phi_markers += 1;
                phi_seen[(v - 256) as usize] = true;
            }
        }
        let phi_active_dom = phi_seen.iter().filter(|&&x| x).count();

        // Exact backward reachability from final 32 KiB
        let mut reachable = vec![0u8; chunk_len];
        let tail_start = chunk_len.saturating_sub(WINDOW);
        reachable[tail_start..chunk_len].fill(1);
        let mut tok_reach = vec![0u8; tok_is_match.len()];

        let mut reachable_bytes = 0u64;
        let mut reachable_pre_tail_bytes = 0u64;
        for p in (0..chunk_len).rev() {
            if reachable[p] != 0 {
                reachable_bytes += 1;
                if p < tail_start {
                    reachable_pre_tail_bytes += 1;
                }
                let tid = tok_id[p] as usize;
                tok_reach[tid] = 1;
                let d = src_dist[p] as usize;
                if d > 0 && p >= d {
                    reachable[p - d] = 1;
                }
            }
        }

        let mut reachable_tokens = 0u64;
        let mut reachable_lit_tokens = 0u64;
        let mut reachable_match_tokens = 0u64;
        for (i, &r) in tok_reach.iter().enumerate() {
            if r != 0 {
                reachable_tokens += 1;
                if tok_is_match[i] != 0 {
                    reachable_match_tokens += 1;
                } else {
                    reachable_lit_tokens += 1;
                }
            }
        }

        Ok(ChunkCensus {
            len: chunk_len,
            end_bitpos,
            finished,
            phi,
            blocks_stored,
            blocks_fixed,
            blocks_dynamic,
            block_sizes,
            literals,
            matches,
            match_bytes,
            match_len_hist,
            dist_eq_1,
            dist_lt_8,
            dist_lt_len,
            markers,
            marker_matches,
            marker_runs,
            run_len_hist,
            body_win_refs,
            phi_active_dom,
            phi_markers,
            last_marker,
            reachable_bytes,
            reachable_pre_tail_bytes,
            pre_tail_bytes: tail_start as u64,
            reachable_tokens,
            reachable_lit_tokens,
            reachable_match_tokens,
        })
    }

    fn dynamic(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("too many codes");
        }
        const ORD: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut pl = [0u8; 19];
        for &i in &ORD[..hclen] {
            pl[i] = b.take(3)? as u8;
        }
        let mut pt = [INVALID; 128];
        build(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
        let total = hlit + hdist;
        let mut l = [0u8; 320];
        let mut i = 0;
        while i < total {
            if b.bc < 16 {
                b.refill()?;
            }
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            b.bb >>= e & 0xff;
            b.bc -= e & 0xff;
            let s = (e >> 16) as usize;
            let (v, n) = match s {
                0..=15 => (s as u8, 1),
                16 => {
                    if i == 0 {
                        return Err("repeat with no previous length");
                    }
                    (l[i - 1], 3 + b.take(2)? as usize)
                }
                17 => (0, 3 + b.take(3)? as usize),
                _ => (0, 11 + b.take(7)? as usize),
            };
            if i + n > total {
                return Err("code lengths overflow");
            }
            l[i..i + n].fill(v);
            i += n;
        }
        if l[256] == 0 {
            return Err("no end-of-block code");
        }
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)
    }
}

pub fn percentile_usize(sorted: &[usize], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)] as f64
}

pub fn percentile_f64(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn hist_stats(hist: &BTreeMap<u32, u64>) -> (u64, f64, f64, f64) {
    let total: u64 = hist.values().sum();
    if total == 0 {
        return (0, 0.0, 0.0, 0.0);
    }
    let sum: u128 = hist.iter().map(|(&k, &v)| k as u128 * v as u128).sum();
    let mean = sum as f64 / total as f64;
    let p50_target = (total - 1) / 2;
    let p90_target = ((total - 1) as f64 * 0.9).round() as u64;
    let mut acc = 0u64;
    let mut p50 = 0.0;
    let mut p90 = 0.0;
    let mut got50 = false;
    for (&k, &v) in hist {
        acc += v;
        if !got50 && acc > p50_target {
            p50 = k as f64;
            got50 = true;
        }
        if acc > p90_target {
            p90 = k as f64;
            break;
        }
    }
    (total, mean, p50, p90)
}
