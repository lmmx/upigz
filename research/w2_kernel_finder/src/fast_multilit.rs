//! Item 3: Multi-Literal Huffman Entries (ISA-L-style 2-literal packed main-table
//! entries) and Optimized `build()` for complete codes (F5).
//!
//! Built on the exact same safe-Rust BCE decode loop as `fast_bce.rs` (zero `unsafe`
//! in default mode) so every delta isolates:
//!   - `DecoderOptBuild`: optimized complete-code `build()` only (1-lit entries).
//!   - `DecoderMultiLit`: optimized `build()` + 2-literal packed `LB=11` main entries.
//!
//! Encoding for `MultiLit` `u32` entry (bits `12..16` are the tag):
//!   - `0b0000` (`0`):         LENGTH  (bits `0..8` = len+extra, `8..12` = codelen, `16..31` = base)
//!   - `0b0001` (`LIT1`):      1 literal (bits `0..8` = l1, `16..24` = b1)
//!   - `0b0011` (`LIT2`):      2 literals (bits `0..8` = l1+l2, `16..24` = b1, `24..32` = b2)
//!   - `0b1000` (`EXC`):       INVALID
//!   - `0b1010` (`EXC | EOB`): EOB
//!   - `0b1100` (`EXC | SUB`): subtable pointer (`bits 16..31` = off, `8..12` = sub_bits, `0..8` = LB)
//! Note: `e & LIT1 != 0` matches BOTH `LIT1` and `LIT2` in a single bit test,
//! and is zero for LENGTH, INVALID, EOB, and SUB.

use crate::fast::{Err, DB, DIST_ENOUGH, LB, LIT_ENOUGH};
use crate::fast_bce::{SymBce, OUT_MARGIN, SLACK};

const COPY_WIN: usize = 288;

const LIT1: u32 = 1 << 12;
const LIT2_BIT: u32 = 1 << 13;
const LIT2: u32 = LIT1 | LIT2_BIT;
const EOB: u32 = 1 << 13; // only when EXC is set
const SUB: u32 = 1 << 14; // only when EXC is set
const EXC: u32 = 1 << 15;
const INVALID: u32 = EXC;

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

#[inline(always)]
fn lit_entry_ml(sym: usize, l: u32) -> u32 {
    match sym {
        0..=255 => LIT1 | ((sym as u32) << 16) | (l << 8) | l,
        256 => EXC | EOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            ((LEN_BASE[i] as u32) << 16) | (l << 8) | (l + LEN_EXTRA[i] as u32)
        }
        _ => INVALID | l,
    }
}

#[inline(always)]
fn dist_entry_ml(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
}

/// Statistics for multi-literal table promotion & decode hits (diagnostic only).
#[derive(Default, Clone, Debug)]
pub struct MultiLitStats {
    pub blocks: usize,
    pub promoted_blocks: usize,
    pub skipped_blocks: usize,
    pub promoted_slots: usize,
    pub lit2_hits: u64,
    pub lit1_hits: u64,
    pub sub_hits: u64,
    pub match_hits: u64,
}

fn build_slow<F: Fn(usize, u32) -> u32>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let main = 1usize << bits;
    table[..main].fill(INVALID);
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
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(INVALID);
            table[p] = EXC | SUB | ((end as u32) << 16) | (sb << 8) | bits;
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

/// Optimized complete-code table builder:
/// - Tracks `min_len` and `max_len` during the single count pass.
/// - Uses non-overlapping `split_at_mut` + `copy_from_slice` for table doubling
///   (AVX2 `vmovdqu` / no `memmove` overlap branch).
/// - Avoids subtable setup when `max_len <= bits`.
/// - Returns `Ok(min_len)` so callers can skip 2-literal promotion when `2 * min_len > bits`.
#[inline(always)]
fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(u32, u32, bool), Err> {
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
        return build_slow(table, lens, bits, entry).map(|_| (16, 0, false));
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 || min_len as u32 > bits {
        return build_slow(table, lens, bits, entry).map(|_| (min_len as u32, max_len as u32, false));
    }

    let mut offs = [0u16; 16];
    let mut sum = 0u16;
    for l in min_len..=max_len {
        offs[l] = sum;
        sum += count[l];
    }
    let mut sorted = [0u16; 288];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let lu = l as usize;
            let idx = offs[lu] as usize;
            sorted[idx] = sym as u16;
            offs[lu] = idx as u16 + 1;
        }
    }

    let main = 1usize << bits;
    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;

    let main_max = max_len.min(bits as usize);
    while len <= main_max {
        let c = count[len];
        for _ in 0..c {
            table[cw] = entry(sorted[i] as usize, len as u32);
            i += 1;
            if cw == cur_end - 1 {
                while cur_end < main {
                    let (src, dst) = table.split_at_mut(cur_end);
                    dst[..cur_end].copy_from_slice(src);
                    cur_end <<= 1;
                }
                return Ok((min_len as u32, max_len as u32, true));
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        len += 1;
        if len as u32 > bits {
            break;
        }
        let (src, dst) = table.split_at_mut(cur_end);
        dst[..cur_end].copy_from_slice(src);
        cur_end <<= 1;
    }

    // Complete code with subtables (max_len > bits).
    let mut cnt = count;
    let mut cur_end_l = 1usize << len;
    let mut prefix = usize::MAX;
    let mut sub_start = 0usize;
    let mut sub_bits = 0u32;
    let mut next_sub = main;
    loop {
        while cnt[len] == 0 {
            len += 1;
            cur_end_l <<= 1;
            if len > 15 {
                return Err("bad code");
            }
        }
        let p = cw & (main - 1);
        if p != prefix {
            prefix = p;
            sub_start = next_sub;
            sub_bits = len as u32 - bits;
            let mut used = cnt[len] as u32;
            while used < (1 << sub_bits) {
                sub_bits += 1;
                if bits + sub_bits > 15 {
                    return Err("bad code");
                }
                used = (used << 1) + cnt[(bits + sub_bits) as usize] as u32;
            }
            next_sub = sub_start + (1 << sub_bits);
            if next_sub > table.len() {
                return Err("table overflow");
            }
            table[p] = EXC | SUB | ((sub_start as u32) << 16) | (sub_bits << 8) | bits;
        }
        let e = entry(sorted[i] as usize, len as u32 - bits);
        i += 1;
        cnt[len] -= 1;
        let stride = 1usize << (len as u32 - bits);
        let mut j = cw >> bits;
        while j < (1 << sub_bits) {
            table[sub_start + j] = e;
            j += stride;
        }
        if cw == cur_end_l - 1 {
            return Ok((min_len as u32, max_len as u32, true));
        }
        let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
        cw &= bit - 1;
        cw |= bit;
    }
}

/// Promote valid `(lit1, lit2)` pairs with `l1 + l2 <= LB` in the main table.
/// Returns the number of promoted main-table slots.
#[inline(always)]
fn promote_two_lit(table: &mut [u32; LIT_ENOUGH], min_lit_len: u32, base: &mut [u32; 1 << LB]) -> usize {
    const MAIN: usize = 1 << LB;
    if min_lit_len * 2 > LB {
        return 0;
    }
    base.copy_from_slice(&table[..MAIN]);
    let mut promoted = 0usize;
    let max_l1 = LB - min_lit_len;
    for idx in 0..MAIN {
        let e1 = base[idx];
        if e1 & LIT1 != 0 {
            let l1 = e1 & 0xff;
            if l1 <= max_l1 {
                let rem = LB - l1;
                let e2 = base[idx >> l1];
                if e2 & LIT1 != 0 {
                    let l2 = e2 & 0xff;
                    if l2 <= rem {
                        let b1 = (e1 >> 16) & 0xff;
                        let b2 = (e2 >> 16) & 0xff;
                        table[idx] = LIT2 | (b2 << 24) | (b1 << 16) | (l1 + l2);
                        promoted += 1;
                    }
                }
            }
        }
    }
    promoted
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
    #[inline(always)]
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

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

fn parse_dynamic_lens<'a>(
    b: &mut Bits<'_>,
    l: &'a mut [u8; 320 + 160],
) -> Result<(usize, usize), Err> {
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
    build_opt(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
    let total = hlit + hdist;
    let mut i = 0;
    'lens: while i < total {
        if b.bc < 56 {
            b.refill()?;
        }
        for _ in 0..4 {
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let sl = e & 0xff;
            b.bb >>= sl;
            b.bc -= sl;
            let sym = e >> 16;
            if sym < 16 {
                l[i] = sym as u8;
                i += 1;
            } else if sym == 16 {
                if i == 0 {
                    return Err("repeat with no previous length");
                }
                let n = 3 + (b.bb & 3) as usize;
                b.bb >>= 2;
                b.bc -= 2;
                let v = l[i - 1];
                l[i..i + 8].copy_from_slice(&[v; 8]);
                i += n;
            } else if sym == 17 {
                let n = 3 + (b.bb & 7) as usize;
                b.bb >>= 3;
                b.bc -= 3;
                l[i..i + 16].copy_from_slice(&[0; 16]);
                i += n;
            } else {
                let n = 11 + (b.bb & 127) as usize;
                b.bb >>= 7;
                b.bc -= 7;
                l[i..i + 138].fill(0);
                i += n;
            }
            if i >= total {
                break 'lens;
            }
        }
    }
    if i > total {
        return Err("code lengths overflow");
    }
    if l[256] == 0 {
        return Err("no end-of-block code");
    }
    Ok((hlit, total))
}

fn stored<T: SymBce>(
    b: &mut Bits<'_>,
    out: &mut [T],
    o: usize,
    limit: usize,
) -> Result<usize, Err> {
    b.align();
    let inp = b.inp;
    let p = b.byte_pos();
    let h = inp.get(p..p + 4).ok_or("input overrun")?;
    let len = u16::from_le_bytes([h[0], h[1]]) as usize;
    if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
        return Err("stored length mismatch");
    }
    let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
    if o + len > limit {
        return Err("output overrun");
    }
    for (d, &x) in out[o..o + len].iter_mut().zip(src) {
        *d = T::lit(x);
    }
    *b = Bits {
        inp,
        pos: p + 4 + len,
        bb: 0,
        bc: 0,
    };
    Ok(o + len)
}

pub struct Out {
    pub o: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
}

enum Body {
    End(usize),
    Full(usize),
}

pub struct DecoderMultiLit {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
    base_scratch: Box<[u32; 1 << LB]>,
    pub enable_multilit: bool,
    pub stats: Option<MultiLitStats>,
}

impl DecoderMultiLit {
    pub fn new(enable_multilit: bool) -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
            base_scratch: Box::new([0; 1 << LB]),
            enable_multilit,
            stats: None,
        }
    }

    pub fn new_with_stats(enable_multilit: bool) -> Self {
        let mut d = Self::new(enable_multilit);
        d.stats = Some(MultiLitStats::default());
        d
    }

    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        let mut l = [0u8; 320 + 160];
        let (hlit, total) = match t {
            1 => {
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                (288, 320)
            }
            2 => parse_dynamic_lens(b, &mut l)?,
            _ => return Err("invalid block type"),
        };
        let (min_len, _max_len, _complete) =
            build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry_ml)?;
        build_opt(&mut self.dist[..], &l[hlit..total], DB, dist_entry_ml)?;
        if self.enable_multilit {
            // Find shortest literal code length specifically (syms 0..256).
            let mut min_lit = 16u32;
            for &cl in &l[..256.min(hlit)] {
                if cl != 0 && (cl as u32) < min_lit {
                    min_lit = cl as u32;
                }
            }
            let _ = min_len;
            let promoted = promote_two_lit(&mut self.lit, min_lit, &mut self.base_scratch);
            if let Some(st) = &mut self.stats {
                st.blocks += 1;
                if promoted > 0 {
                    st.promoted_blocks += 1;
                    st.promoted_slots += promoted;
                } else {
                    st.skipped_blocks += 1;
                }
            }
        } else if let Some(st) = &mut self.stats {
            st.blocks += 1;
            st.skipped_blocks += 1;
        }
        Ok(())
    }

    pub fn build_only_bench(&mut self, lens: &[u8]) -> Result<usize, Err> {
        let (min_len, _max_len, _) = build_opt(&mut self.lit[..], lens, LB, lit_entry_ml)?;
        if self.enable_multilit {
            let mut min_lit = min_len;
            for &cl in &lens[..256.min(lens.len())] {
                if cl != 0 && (cl as u32) < min_lit {
                    min_lit = cl as u32;
                }
            }
            Ok(promote_two_lit(&mut self.lit, min_lit, &mut self.base_scratch))
        } else {
            Ok(0)
        }
    }

    pub fn decode(
        &mut self,
        inp: &[u8],
        start: usize,
        out: &mut [u8],
        limit: usize,
    ) -> Result<(usize, usize), Err> {
        let mut b = Bits {
            inp,
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = 0usize;
        loop {
            let last = b.take(1)? == 1;
            match b.take(2)? {
                0 => o = stored(&mut b, out, o, limit)?,
                t => {
                    self.tables(&mut b, t)?;
                    match self.body::<u8>(&mut b, out, o, limit, false)? {
                        Body::End(n) => o = n,
                        Body::Full(_) => unreachable!(),
                    }
                }
            }
            if last {
                b.align();
                return Ok((o, b.byte_pos()));
            }
        }
    }

    pub fn run<T: SymBce>(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        out: &mut Vec<T>,
        o0: usize,
        stop_bitpos: u64,
    ) -> Result<Out, Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut o = o0;
        let mut blocks = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                return Ok(Out {
                    o,
                    end_bitpos: bp,
                    finished: false,
                    blocks,
                });
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                if out.len() < o + 65536 + SLACK {
                    out.resize((out.len() * 2).max(o + 65536 + SLACK), T::default());
                }
                let lim = out.len() - SLACK;
                o = stored(&mut b, out, o, lim)?;
            } else {
                self.tables(&mut b, t)?;
                loop {
                    if out.len() < o + (1 << 20) + SLACK {
                        out.resize((out.len() * 2).max(o + (1 << 20) + SLACK), T::default());
                    }
                    let lim = out.len() - SLACK;
                    match self.body::<T>(&mut b, out, o, lim, true)? {
                        Body::End(n) => {
                            o = n;
                            break;
                        }
                        Body::Full(n) => o = n,
                    }
                }
            }
            if last {
                b.align();
                return Ok(Out {
                    o,
                    end_bitpos: b.bitpos(),
                    finished: true,
                    blocks,
                });
            }
        }
    }

    #[inline(never)]
    fn body<T: SymBce>(
        &mut self,
        b: &mut Bits<'_>,
        out: &mut [T],
        mut o: usize,
        limit: usize,
        grow: bool,
    ) -> Result<Body, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        macro_rules! refill {
            () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }};
        }
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_sub($x);
            }};
        }

        let safe_limit = limit.min(out.len());
        let mut s_lit2 = 0u64;
        let mut s_lit1 = 0u64;
        let mut s_sub = 0u64;
        let mut s_match = 0u64;
        let track = self.stats.is_some();

        let ended = if safe_limit <= OUT_MARGIN || pos > in_end || o > safe_limit - OUT_MARGIN {
            false
        } else {
            let out_end = safe_limit - OUT_MARGIN;
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end || o > out_end {
                    break false;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT1 != 0 {
                    // Up to 2 entries before refill: worst case 2 * 11 = 22 bits -> leaves >= 34 bits
                    // for a third entry (length + extra <= 20 bits) inside 56 claimed bits!
                    if e & LIT2_BIT != 0 {
                        let b0 = (e >> 16) as u8;
                        let b1 = (e >> 24) as u8;
                        if track {
                            s_lit2 += 1;
                        }
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        let d2: &mut [T; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                        d2[0] = T::lit(b0);
                        d2[1] = T::lit(b1);
                        o += 2;
                    } else {
                        let b0 = (e >> 16) as u8;
                        if track {
                            s_lit1 += 1;
                        }
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = T::lit(b0);
                        o += 1;
                    }
                    if e & LIT1 != 0 {
                        if e & LIT2_BIT != 0 {
                            let b0 = (e >> 16) as u8;
                            let b1 = (e >> 24) as u8;
                            if track {
                                s_lit2 += 1;
                            }
                            e = lit[(bb & LM) as usize];
                            refill!();
                            let d2: &mut [T; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                            d2[0] = T::lit(b0);
                            d2[1] = T::lit(b1);
                            o += 2;
                            continue;
                        } else {
                            let b0 = (e >> 16) as u8;
                            if track {
                                s_lit1 += 1;
                            }
                            e = lit[(bb & LM) as usize];
                            refill!();
                            out[o] = T::lit(b0);
                            o += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        return Err("invalid literal/length code");
                    }
                    if track {
                        s_sub += 1;
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if e & LIT1 != 0 {
                        let l = (e >> 16) as u8;
                        if track {
                            s_lit1 += 1;
                        }
                        e = lit[(bb & LM) as usize];
                        refill!();
                        out[o] = T::lit(l);
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        return Err("invalid literal/length code");
                    }
                }
                if track {
                    s_match += 1;
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst > o || dst == 0 {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                let s = o - dst;
                let (hist, tail) = out.split_at_mut(o);
                if let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [T; COPY_WIN]>::try_from(sl).ok())
                {
                    let rounded_end = (len + (T::P32 - 1)) & !(T::P32 - 1);
                    if dst >= rounded_end || (len <= T::P32 && dst >= T::P32) {
                        T::copy_match_w4_nonoverlap(hist, s, dest, len);
                    } else if dst == 1 {
                        T::copy_match_dist1(hist[s], dest, len);
                    } else if dst >= T::P32 {
                        let mut filled = 0usize;
                        while filled < len {
                            let step = T::P32.min(len - filled);
                            if filled < dst {
                                if filled + T::P32 <= dst {
                                    dest[filled..filled + T::P32]
                                        .copy_from_slice(&hist[s + filled..s + filled + T::P32]);
                                } else {
                                    let h_n = (dst - filled).min(step);
                                    dest[filled..filled + h_n]
                                        .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                                    if step > h_n {
                                        let rem = step - h_n;
                                        let (l, r) = dest.split_at_mut(filled + h_n);
                                        r[..rem].copy_from_slice(&l[..rem]);
                                    }
                                }
                            } else {
                                let (l, r) = dest.split_at_mut(filled);
                                r[..T::P32].copy_from_slice(&l[filled - dst..filled - dst + T::P32]);
                            }
                            filled += T::P32;
                        }
                    } else {
                        T::copy_match_overlap(hist, s, dst, dest, len);
                    }
                    o += len;
                    continue 'fast;
                } else {
                    break false;
                }
            }
        };

        if let Some(st) = &mut self.stats {
            st.lit2_hits += s_lit2;
            st.lit1_hits += s_lit1;
            st.sub_hits += s_sub;
            st.match_hits += s_match;
        }

        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(Body::End(o));
        }

        // Exact checked slow loop (handles LIT1 and LIT2 safely — never overshoots limit).
        loop {
            if grow && o + 258 > limit {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(Body::Full(o));
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            if e & SUB != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let sub_idx = ((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT1 != 0 {
                if e & LIT2_BIT != 0 {
                    // Emit BOTH literals only if both fit; otherwise emit lit1 using its
                    // single-literal length by falling back to `base`? Actually we can't
                    // split a LIT2 entry if EOB immediately follows lit1 because `limit`
                    // might be `o + 1`! So check if `o + 2 <= limit`; if not, we must re-decode
                    // via 1-lit lookup (`lit_single`), or simply only trigger LIT2 when
                    // `o + 2 <= limit` (Wait: in valid DEFLATE, if `limit == o + 1`, the next
                    // symbol MUST be EOB, not a literal! And if a malformed stream ends early,
                    // `o + 2 > limit` returns `Err("output overrun")`).
                    if o + 2 > limit {
                        // Safe disambiguation: rebuild or use base_scratch if valid 1-lit entry
                        // exists (only happens at exact end of buffer when caller passed tight
                        // limit with valid 1-byte tail + EOB!).
                        if o < limit && !self.base_scratch.is_empty() {
                            let e1 = self.base_scratch[(bb & LM) as usize];
                            if e1 & LIT1 != 0 && e1 & LIT2_BIT == 0 {
                                bb >>= e1 & 0x3f;
                                bc -= e1 & 0xff;
                                out[o] = T::lit((e1 >> 16) as u8);
                                o += 1;
                                continue;
                            }
                        }
                        return Err("output overrun");
                    }
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    out[o] = T::lit((e >> 16) as u8);
                    out[o + 1] = T::lit((e >> 24) as u8);
                    o += 2;
                    continue;
                }
                if o >= limit {
                    return Err("output overrun");
                }
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = T::lit((e >> 16) as u8);
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    break;
                }
                return Err("invalid literal/length code");
            }
            let saved = bb;
            bb >>= e & 0x3f;
            bc -= e & 0xff;
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let sub_idx = ((d >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o || dst == 0 {
                return Err("distance too far back");
            }
            if o + len > limit {
                return Err("output overrun");
            }
            for t in o..o + len {
                out[t] = out[t - dst];
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(Body::End(o))
    }
}
