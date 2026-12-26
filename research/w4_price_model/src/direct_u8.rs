//! Clean, 100% safe-Rust (`#![forbid(unsafe_code)]`) direct `u8` DEFLATE/gzip decoder.
//!
//! Zero speculation, zero block finder, zero `u16` intermediates, zero token buffers.
//! Implements the exact same strict RFC 1952 semantics as `upigz_integration_candidate`
//! (`FHCRC`, `FEXTRA`, `FNAME`, `FCOMMENT`, reserved flags, truncation, trailing garbage,
//! `hlit <= 286`, `hdist <= 30`, `limit <= OUT_MARGIN (322)`, short-history back-ref checks,
//! multi-member streams, CRC-32, and `ISIZE mod 2^32`).
//!
//! Built on the same `x86-64-v3` safe BCE + 1-lit `build_opt` loop structure as `fast_bce::Decoder`:
//! - `fresh`: single exact allocation via bomb-safe RFC 1952 `ISIZE` hint (zero 2x doubling on
//!   normal single-member streams), with seamless streaming fallback for multi-member or >32x streams.
//! - `stream`: bounded reusable sliding ring buffer (`WINDOW + STRIPE + 65536 + OUT_MARGIN`),
//!   stripe-fused CRC-32, zero steady-state allocations.

use crc32fast::Hasher;
use std::io::Write;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub type Err = &'static str;

pub const WINDOW: usize = 32768;
pub const STREAM_STRIPE: usize = 65536;
pub const OUT_MARGIN: usize = 258 + 64; // 322
const COPY_WIN: usize = 288; // ceil(258/32)*32 <= OUT_MARGIN - 2
const STORED_MAX: usize = 65535;
const RING_FLUSH_AT: usize = WINDOW + STREAM_STRIPE;
const RING_CAP: usize = RING_FLUSH_AT + STORED_MAX + OUT_MARGIN + 64;
const MAX_SAFE_HINT: usize = 512 << 20;

const LB: u32 = 11;
const DB: u32 = 8;
const LIT_ENOUGH: usize = 2342;
const DIST_ENOUGH: usize = 402;

const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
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

macro_rules! rd8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}

#[derive(Clone, Debug, Default)]
pub struct DirectStats {
    pub members: usize,
    pub out_bytes: u64,
    pub blocks: usize,
    pub crc32_last: u32,
    pub exact_hint_used: bool,
    pub fallback_used: bool,
}

#[inline(always)]
fn lit_entry(sym: usize, l: u32) -> u32 {
    match sym {
        0..=255 => LIT | ((sym as u32) << 16) | (l << 8) | l,
        256 => EXC | EOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            ((LEN_BASE[i] as u32) << 16) | (l << 8) | (l + LEN_EXTRA[i] as u32)
        }
        _ => INVALID | l,
    }
}

#[inline(always)]
fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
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

#[inline(always)]
fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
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
        return build_slow(table, lens, bits, entry);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 || min_len as u32 > bits {
        return build_slow(table, lens, bits, entry);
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
                return Ok(());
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
            return Ok(());
        }
        let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
        cw &= bit - 1;
        cw |= bit;
    }
}

#[derive(Clone, Copy)]
struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Self, Err> {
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
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }

    #[inline(always)]
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }

    #[inline(always)]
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

enum Body {
    End(usize),
    Full(usize),
}

pub struct DirectDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for DirectDecoder {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl DirectDecoder {
    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build_opt(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build_opt(&mut self.dist[..], &l[288..320], DB, dist_entry)
            }
            2 => self.dynamic_header(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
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
        let mut l = [0u8; 320 + 160];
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
        build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build_opt(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    fn stored(
        &mut self,
        b: &mut Bits<'_>,
        out: &mut [u8],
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
        out[o..o + len].copy_from_slice(src);
        *b = Bits {
            inp,
            pos: p + 4 + len,
            bb: 0,
            bc: 0,
        };
        Ok(o + len)
    }

    #[inline(never)]
    fn body_u8(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        stop_on_full: bool,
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
                let w: [u8; 8] = rd8!(inp, pos);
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
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            let d3: &mut [u8; 3] = (&mut out[o..o + 3]).try_into().unwrap();
                            d3[0] = l0;
                            d3[1] = l1;
                            d3[2] = l2;
                            o += 3;
                            continue;
                        }
                        let d2: &mut [u8; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                        d2[0] = l0;
                        d2[1] = l1;
                        o += 2;
                    } else {
                        out[o] = l0;
                        o += 1;
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        return Err("invalid literal/length code");
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        out[o] = l;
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
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                {
                    if dst >= 32 {
                        let sa: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                        let da: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                        *da = *sa;
                        if len > 32 {
                            let rounded = (len + 31) & !31;
                            if dst >= rounded {
                                for (sc, dc) in hist[s + 32..s + rounded]
                                    .chunks_exact(32)
                                    .zip(dest[32..rounded].chunks_exact_mut(32))
                                {
                                    let sa: &[u8; 32] = sc.try_into().unwrap();
                                    let da: &mut [u8; 32] = dc.try_into().unwrap();
                                    *da = *sa;
                                }
                            } else {
                                let mut filled = 32usize;
                                while filled < len {
                                    let step = 32.min(len - filled);
                                    if filled + 32 <= dst {
                                        let sa: &[u8; 32] =
                                            hist[s + filled..s + filled + 32].try_into().unwrap();
                                        let da: &mut [u8; 32] =
                                            (&mut dest[filled..filled + 32]).try_into().unwrap();
                                        *da = *sa;
                                    } else if filled >= dst {
                                        let (l, r) = dest.split_at_mut(filled);
                                        let sa: &[u8; 32] =
                                            l[filled - dst..filled - dst + 32].try_into().unwrap();
                                        let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                        *da = *sa;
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
                                    filled += 32;
                                }
                            }
                        }
                    } else if dst >= 8 {
                        let sa: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                        let da: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                        *da = *sa;
                        let mut filled = 8usize;
                        while filled < len {
                            let step = 8.min(len - filled);
                            if filled + 8 <= dst {
                                let sa: &[u8; 8] =
                                    hist[s + filled..s + filled + 8].try_into().unwrap();
                                let da: &mut [u8; 8] =
                                    (&mut dest[filled..filled + 8]).try_into().unwrap();
                                *da = *sa;
                            } else if filled >= dst {
                                let (l, r) = dest.split_at_mut(filled);
                                let sa: &[u8; 8] =
                                    l[filled - dst..filled - dst + 8].try_into().unwrap();
                                let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                                *da = *sa;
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
                            filled += 8;
                        }
                    } else if dst == 1 {
                        let pat = [hist[s]; 32];
                        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                        *d0 = pat;
                        if len > 32 {
                            let rounded = (len + 31) & !31;
                            for dc in dest[32..rounded].chunks_exact_mut(32) {
                                let da: &mut [u8; 32] = dc.try_into().unwrap();
                                *da = pat;
                            }
                        }
                    } else {
                        let d_init = dst.min(len);
                        dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
                        let mut filled = d_init;
                        while filled < len {
                            let step = filled.min(len - filled);
                            let (l, r) = dest.split_at_mut(filled);
                            r[..step].copy_from_slice(&l[..step]);
                            filled += step;
                        }
                    }
                    o += len;
                    continue 'fast;
                } else {
                    break false;
                }
            }
        };

        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(Body::End(o));
        }

        // Exact checked tail / flush-boundary loop.
        loop {
            if stop_on_full && o + 258 > safe_limit {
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
            if e & LIT != 0 {
                if o >= safe_limit {
                    return Err("output overrun");
                }
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = (e >> 16) as u8;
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
            if o + len > safe_limit {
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

    /// Decode a member starting at `body` into the bounded sliding ring, flushing to `sink`.
    /// Returns `(end_byte, crc32, member_bytes, blocks)`.
    pub fn decode_member_streaming(
        &mut self,
        padded: &[u8],
        body: usize,
        ring: &mut [u8],
        mut sink: impl Write,
    ) -> Result<(usize, u32, u64, usize), Err> {
        let mut b = Bits {
            inp: padded,
            pos: body,
            bb: 0,
            bc: 0,
        };
        let mut hasher = Hasher::new();
        let mut o = 0usize;
        let mut emitted = 0usize;
        let mut total_bytes = 0u64;
        let mut blocks = 0usize;
        let ring_lim = RING_CAP - OUT_MARGIN;

        macro_rules! flush_ring {
            () => {{
                if o > emitted {
                    let sl = &ring[emitted..o];
                    hasher.update(sl);
                    sink.write_all(sl).map_err(|_| "write failed")?;
                    total_bytes += sl.len() as u64;
                }
                if o > WINDOW {
                    let keep_from = o - WINDOW;
                    ring.copy_within(keep_from..o, 0);
                    o = WINDOW;
                    emitted = WINDOW;
                } else {
                    emitted = o;
                }
            }};
        }

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            blocks += 1;
            if t == 0 {
                if o + STORED_MAX > ring_lim {
                    flush_ring!();
                }
                o = self.stored(&mut b, ring, o, ring_lim)?;
                if o >= RING_FLUSH_AT {
                    flush_ring!();
                }
            } else {
                self.tables(&mut b, t)?;
                loop {
                    let lim = (o + STREAM_STRIPE + OUT_MARGIN).min(ring_lim);
                    match self.body_u8(&mut b, ring, o, lim, true)? {
                        Body::End(n) => {
                            o = n;
                            if o >= RING_FLUSH_AT {
                                flush_ring!();
                            }
                            break;
                        }
                        Body::Full(n) => {
                            o = n;
                            flush_ring!();
                        }
                    }
                }
            }
            if last {
                b.align();
                if o > emitted {
                    let sl = &ring[emitted..o];
                    hasher.update(sl);
                    sink.write_all(sl).map_err(|_| "write failed")?;
                    total_bytes += sl.len() as u64;
                }
                return Ok((b.byte_pos(), hasher.finalize(), total_bytes, blocks));
            }
        }
    }

    /// Decode a member starting at `start_bitpos` stopping at the first block boundary `>= stop_bitpos`
    /// or `BFINAL`. Used by `direct_chunk0_bypass` to stream Chunk 0 straight to `u8` + CRC + window
    /// with zero `u16` intermediates, zero tokens, and zero replay.
    pub fn decode_prefix_streaming(
        &mut self,
        padded: &[u8],
        start_bitpos: u64,
        stop_bitpos: u64,
        ring: &mut [u8],
        state: &mut PrefixState,
        mut sink: impl Write,
    ) -> Result<(), Err> {
        let mut b = Bits::at(padded, start_bitpos)?;
        let ring_lim = RING_CAP - OUT_MARGIN;
        let mut o = state.o;
        let mut emitted = state.emitted;

        macro_rules! flush_ring {
            () => {{
                if o > emitted {
                    let sl = &ring[emitted..o];
                    state.hasher.update(sl);
                    sink.write_all(sl).map_err(|_| "write failed")?;
                    state.out_bytes += sl.len() as u64;
                }
                if o > WINDOW {
                    let keep_from = o - WINDOW;
                    ring.copy_within(keep_from..o, 0);
                    o = WINDOW;
                    emitted = WINDOW;
                } else {
                    emitted = o;
                }
            }};
        }

        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if o > emitted {
                    let sl = &ring[emitted..o];
                    state.hasher.update(sl);
                    sink.write_all(sl).map_err(|_| "write failed")?;
                    state.out_bytes += sl.len() as u64;
                    emitted = o;
                }
                state.o = o;
                state.emitted = emitted;
                state.end_bitpos = bp;
                state.finished = false;
                return Ok(());
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            state.blocks += 1;
            if t == 0 {
                if o + STORED_MAX > ring_lim {
                    flush_ring!();
                }
                o = self.stored(&mut b, ring, o, ring_lim)?;
                if o >= RING_FLUSH_AT {
                    flush_ring!();
                }
            } else {
                self.tables(&mut b, t)?;
                loop {
                    let lim = (o + STREAM_STRIPE + OUT_MARGIN).min(ring_lim);
                    match self.body_u8(&mut b, ring, o, lim, true)? {
                        Body::End(n) => {
                            o = n;
                            if o >= RING_FLUSH_AT {
                                flush_ring!();
                            }
                            break;
                        }
                        Body::Full(n) => {
                            o = n;
                            flush_ring!();
                        }
                    }
                }
            }
            if last {
                b.align();
                if o > emitted {
                    let sl = &ring[emitted..o];
                    state.hasher.update(sl);
                    sink.write_all(sl).map_err(|_| "write failed")?;
                    state.out_bytes += sl.len() as u64;
                    emitted = o;
                }
                state.o = o;
                state.emitted = emitted;
                state.end_bitpos = b.bitpos();
                state.finished = true;
                return Ok(());
            }
        }
    }

    /// Decode a member starting at `start_bitpos` into a caller-supplied slice (for `fresh` mode).
    /// Returns `Ok(Some((written, end_byte, crc32, blocks)))` if it fit inside `out`, or `Ok(None)`
    /// if the actual output exceeds `out.len()` (caller falls back cleanly to streaming).
    pub fn decode_member_exact_slice(
        &mut self,
        padded: &[u8],
        body: usize,
        out: &mut [u8],
    ) -> Result<Option<(usize, usize, u32, usize)>, Err> {
        let mut b = Bits {
            inp: padded,
            pos: body,
            bb: 0,
            bc: 0,
        };
        let mut hasher = Hasher::new();
        let mut o = 0usize;
        let mut crc_at = 0usize;
        let mut blocks = 0usize;
        let limit = out.len();

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            blocks += 1;
            if t == 0 {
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
                    return Ok(None);
                }
                out[o..o + len].copy_from_slice(src);
                b = Bits {
                    inp,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
                o += len;
                while o - crc_at >= STREAM_STRIPE {
                    hasher.update(&out[crc_at..crc_at + STREAM_STRIPE]);
                    crc_at += STREAM_STRIPE;
                }
            } else {
                self.tables(&mut b, t)?;
                loop {
                    let stripe_lim = (crc_at + STREAM_STRIPE + OUT_MARGIN).min(limit);
                    let stop_on_full = stripe_lim < limit;
                    match self.body_u8(&mut b, out, o, stripe_lim, stop_on_full) {
                        Ok(Body::End(n)) => {
                            o = n;
                            while o - crc_at >= STREAM_STRIPE {
                                hasher.update(&out[crc_at..crc_at + STREAM_STRIPE]);
                                crc_at += STREAM_STRIPE;
                            }
                            break;
                        }
                        Ok(Body::Full(n)) => {
                            o = n;
                            if o - crc_at >= STREAM_STRIPE {
                                hasher.update(&out[crc_at..crc_at + STREAM_STRIPE]);
                                crc_at += STREAM_STRIPE;
                            } else {
                                // Only reachable if `stripe_lim` was bounded by `limit` — not stop_on_full.
                                return Ok(None);
                            }
                        }
                        Err("output overrun") => return Ok(None),
                        Err(e) => return Err(e),
                    }
                }
            }
            if last {
                b.align();
                if o > crc_at {
                    hasher.update(&out[crc_at..o]);
                }
                return Ok(Some((o, b.byte_pos(), hasher.finalize(), blocks)));
            }
        }
    }

    /// Decode a chunk prefix directly into an existing `Vec<u8>` (used by `direct_chunk0_bypass` fresh mode).
    pub fn decode_prefix_vec(
        &mut self,
        padded: &[u8],
        start_bitpos: u64,
        stop_bitpos: u64,
        out: &mut Vec<u8>,
        state: &mut PrefixVecState,
    ) -> Result<(), Err> {
        let mut b = Bits::at(padded, start_bitpos)?;
        let mut o = out.len();
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if o > state.crc_at {
                    state.hasher.update(&out[state.crc_at..o]);
                    state.crc_at = o;
                }
                state.end_bitpos = bp;
                state.finished = false;
                return Ok(());
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            state.blocks += 1;
            if t == 0 {
                if out.len() < o + STORED_MAX + OUT_MARGIN {
                    let cap = (out.len() * 2).max(o + STORED_MAX + OUT_MARGIN);
                    out.resize(cap, 0);
                }
                let lim = out.len() - OUT_MARGIN;
                o = self.stored(&mut b, out, o, lim)?;
                while o - state.crc_at >= STREAM_STRIPE {
                    state.hasher.update(&out[state.crc_at..state.crc_at + STREAM_STRIPE]);
                    state.crc_at += STREAM_STRIPE;
                }
            } else {
                self.tables(&mut b, t)?;
                loop {
                    if out.len() < o + STREAM_STRIPE + OUT_MARGIN {
                        let cap = (out.len() * 2).max(o + STREAM_STRIPE + OUT_MARGIN);
                        out.resize(cap, 0);
                    }
                    let lim = (o + STREAM_STRIPE + OUT_MARGIN).min(out.len());
                    match self.body_u8(&mut b, out, o, lim, true)? {
                        Body::End(n) => {
                            o = n;
                            while o - state.crc_at >= STREAM_STRIPE {
                                state.hasher.update(&out[state.crc_at..state.crc_at + STREAM_STRIPE]);
                                state.crc_at += STREAM_STRIPE;
                            }
                            break;
                        }
                        Body::Full(n) => {
                            o = n;
                            while o - state.crc_at >= STREAM_STRIPE {
                                state.hasher.update(&out[state.crc_at..state.crc_at + STREAM_STRIPE]);
                                state.crc_at += STREAM_STRIPE;
                            }
                        }
                    }
                }
            }
            if last {
                b.align();
                if o > state.crc_at {
                    state.hasher.update(&out[state.crc_at..o]);
                    state.crc_at = o;
                }
                out.truncate(o);
                state.end_bitpos = b.bitpos();
                state.finished = true;
                return Ok(());
            }
        }
    }
}

pub struct PrefixState {
    pub o: usize,
    pub emitted: usize,
    pub out_bytes: u64,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    pub hasher: Hasher,
}

impl Default for PrefixState {
    fn default() -> Self {
        Self {
            o: 0,
            emitted: 0,
            out_bytes: 0,
            end_bitpos: 0,
            finished: false,
            blocks: 0,
            hasher: Hasher::new(),
        }
    }
}

impl PrefixState {
    /// Extract the trailing `WINDOW` bytes into `win_out` and return `hist_len` (`<= WINDOW`).
    pub fn export_window(&self, ring: &[u8], win_out: &mut [u8; WINDOW]) -> usize {
        if self.o >= WINDOW {
            win_out.copy_from_slice(&ring[self.o - WINDOW..self.o]);
            WINDOW
        } else {
            win_out[WINDOW - self.o..].copy_from_slice(&ring[..self.o]);
            self.o
        }
    }
}

pub struct PrefixVecState {
    pub crc_at: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    pub hasher: Hasher,
}

impl Default for PrefixVecState {
    fn default() -> Self {
        Self {
            crc_at: 0,
            end_bitpos: 0,
            finished: false,
            blocks: 0,
            hasher: Hasher::new(),
        }
    }
}

/// Reusable bounded-memory scratch state for `direct_u8` streaming.
pub struct DirectStreamScratch {
    pub dec: DirectDecoder,
    pub ring: Vec<u8>,
}

impl Default for DirectStreamScratch {
    fn default() -> Self {
        Self {
            dec: DirectDecoder::default(),
            ring: vec![0u8; RING_CAP],
        }
    }
}

/// Safe `direct_u8` bounded-memory streaming decode (zero speculation, zero finder, zero `u16`).
pub fn decode_stream_padded(
    padded: &[u8],
    data_len: usize,
    mut sink: impl Write,
    scratch: &mut DirectStreamScratch,
) -> Result<DirectStats, Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    if scratch.ring.len() < RING_CAP {
        scratch.ring.resize(RING_CAP, 0);
    }
    let raw = &padded[..data_len];
    let mut stats = DirectStats::default();
    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let (end_byte, crc, out_bytes, blocks) =
            scratch
                .dec
                .decode_member_streaming(padded, body, &mut scratch.ring, &mut sink)?;
        if end_byte > data_len - 8 {
            return Err("truncated gzip trailer");
        }
        pos = verify_trailer(raw, end_byte, crc, out_bytes as u32)?;
        stats.members += 1;
        stats.out_bytes += out_bytes;
        stats.blocks += blocks;
        stats.crc32_last = crc;
    }
    Ok(stats)
}

/// Safe `direct_u8` fresh-output whole-member decode with bomb-safe exact `ISIZE` single allocation.
pub fn decode_fresh_padded(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, DirectStats), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..data_len];
    let mut dec = DirectDecoder::default();
    let mut stats = DirectStats::default();

    // Try single-member exact allocation via trailing RFC 1952 ISIZE hint (bomb-safe cap).
    let body0 = parse_header(raw, 0)?;
    if body0 + 8 > data_len {
        return Err("truncated gzip trailer");
    }
    let isize_hint = u32::from_le_bytes(raw[data_len - 4..data_len].try_into().unwrap()) as usize;
    let safe_cap = data_len.saturating_mul(32).max(65536).min(MAX_SAFE_HINT);
    if isize_hint <= safe_cap {
        let alloc_len = isize_hint;
        let mut out = vec![0u8; alloc_len];
        if let Some((written, end_byte, crc, blocks)) =
            dec.decode_member_exact_slice(padded, body0, &mut out)?
        {
            if end_byte > data_len - 8 {
                return Err("truncated gzip trailer");
            }
            if end_byte + 8 == data_len && written == alloc_len {
                let _ = verify_trailer(raw, end_byte, crc, written as u32)?;
                stats.members = 1;
                stats.out_bytes = written as u64;
                stats.blocks = blocks;
                stats.crc32_last = crc;
                stats.exact_hint_used = true;
                return Ok((out, stats));
            }
            // Either multi-member stream or ISIZE wraparound (>4 GiB) or bad trailer:
            // fall through to streaming exact multi-member decoder below.
            drop(out);
        }
    }

    // Exact multi-member / >32x-ratio / >4GiB fallback using bounded ring + Vec sink.
    let mut out = Vec::new();
    let mut scratch = DirectStreamScratch {
        dec,
        ring: vec![0u8; RING_CAP],
    };
    let mut pos = 0usize;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if body + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        let (end_byte, crc, out_bytes, blocks) =
            scratch
                .dec
                .decode_member_streaming(padded, body, &mut scratch.ring, &mut out)?;
        if end_byte > data_len - 8 {
            return Err("truncated gzip trailer");
        }
        pos = verify_trailer(raw, end_byte, crc, out_bytes as u32)?;
        stats.members += 1;
        stats.out_bytes += out_bytes;
        stats.blocks += blocks;
        stats.crc32_last = crc;
    }
    stats.fallback_used = true;
    Ok((out, stats))
}
