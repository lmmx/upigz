//! Safe-Rust `direct_u8` DEFLATE decoder with exact block-boundary split hook
//! and L2-hot striped CRC-32 (for both contiguous `fresh` and bounded rolling `stream` modes).
//!
//! Zero `unsafe`. Incorporates every Wave 2/3 safety & BCE fix:
//! - `limit <= OUT_MARGIN (322)` guard (zero panic/overflow on small buffers)
//! - `hlit > 286 || hdist > 30` check
//! - Kraft-completeness validation on precode, lit/len, and dist tables
//! - Fixed-size array reborrows (`split_at_mut`, `[u8; 32]`, `[u8; 288]`) for BCE

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use upigz_integration_candidate::m3a::fast::Err;

pub const WINDOW: usize = 32768;
pub const OUT_MARGIN: usize = 258 + 64; // 322 bytes
pub const STREAM_STRIPE: usize = 256 * 1024;
const CRC_STRIPE: usize = 64 * 1024;
const COPY_WIN: usize = 288;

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
    for &c in &count[1..] {
        left = (left << 1) - c as i32;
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

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let l = (e >> 8) & 0x3f;
    let t = e & 0x3f;
    let x = t - l;
    ((saved >> l) & ((1u64 << x) - 1)) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    let l = (e >> 8) & 0x3f;
    let t = e & 0x3f;
    let x = t - l;
    if x == 0 {
        0
    } else {
        ((saved >> l) & ((1u64 << x) - 1)) as usize
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Self, Err> {
        let pos = (bitpos / 8) as usize;
        if pos >= inp.len() {
            return Err("input overrun");
        }
        let mut b = Self {
            inp,
            pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        let skip = (bitpos % 8) as u32;
        if skip > 0 {
            b.bb >>= skip;
            b.bc -= skip;
        }
        Ok(b)
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }

    #[inline(always)]
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize / 8)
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
        let r = self.bc & 7;
        if r > 0 {
            self.bb >>= r;
            self.bc -= r;
        }
    }
}

enum Body {
    End(usize),
    Full(usize),
}

/// Sentinel meaning Core 1 has not yet published a validated candidate `s_1`.
pub const S1_PENDING: u64 = u64::MAX;
/// Sentinel meaning Core 1 gave up (no valid `s_1` or exhausted retries).
pub const S1_NONE: u64 = u64::MAX - 1;

/// Optional cooperative split target checked after every completed DEFLATE block.
pub struct SplitHook<'a> {
    /// Target candidate bit position `s_1` published by Core 1 (`S1_PENDING` until ready).
    pub target_bp: &'a std::sync::atomic::AtomicU64,
    /// Shared flag set by Core 0 when it crosses `s_1` (false positive!) or finishes early.
    pub abort_c1: &'a AtomicBool,
    /// Optional flag set by Core 1 if speculative Pass 1 failed/exhausted retries.
    pub c1_failed: &'a AtomicBool,
}

/// Outcome of `DirectDecoder::decode_*`.
#[derive(Clone, Debug)]
pub enum DirectOutcome {
    /// Reached `BFINAL=1` EOF cleanly.
    Eof {
        out_len: usize,
        end_bp: u64,
        crc32: u32,
        fp_crossed: bool,
    },
    /// Landed EXACTLY on `target_bp` (`s_1`) at a block boundary.
    HitSplit {
        out_len: usize,
        end_bp: u64,
        prefix_crc: crc32fast::Hasher,
        bfinal: bool,
    },
    /// Reached a requested super-chunk boundary (`bp >= stop_bp`) cleanly.
    Stopped {
        out_len: usize,
        end_bp: u64,
        crc32: u32,
    },
}

/// Safe-Rust reusable `direct_u8` decoder.
pub struct DirectDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for DirectDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectDecoder {
    pub fn new() -> Self {
        Self {
            lit: vec![INVALID; LIT_ENOUGH].into_boxed_slice().try_into().unwrap(),
            dist: vec![INVALID; DIST_ENOUGH].into_boxed_slice().try_into().unwrap(),
        }
    }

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

    #[inline(never)]
    fn body_u8(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        hist_base: usize,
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
                if dst == 0 || dst > o - hist_base {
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
                        let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                        *d0 = *s0;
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
                        let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                        let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                        *d0 = *s0;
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

        // Exact checked tail loop (handles `limit <= OUT_MARGIN` and rolling buffer flush).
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
            if e & LIT != 0 {
                if o >= limit {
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
            if dst == 0 || dst > o - hist_base {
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

    /// Decode directly into a contiguous `Vec<u8>` (`out`), resizing as needed.
    /// Computes L2-hot striped CRC-32 inline and checks optional `split_hook` at every
    /// block boundary. If `split_hook.target_bp` is crossed (false positive!), sets
    /// `abort_c1` and seamlessly finishes decoding directly to EOF.
    pub fn decode_fresh_direct(
        &mut self,
        padded: &[u8],
        start_bp: u64,
        out: &mut Vec<u8>,
        mut split_hook: Option<SplitHook<'_>>,
    ) -> Result<DirectOutcome, Err> {
        let mut b = Bits::at(padded, start_bp)?;
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut h = crc32fast::Hasher::new();
        let mut fp_crossed = false;

        if out.len() < OUT_MARGIN + 4096 {
            out.resize(OUT_MARGIN + 4096, 0);
        }

        loop {
            let bfinal = b.take(1)? != 0;
            let btype = b.take(2)?;
            if btype == 0 {
                b.align();
                let p = b.byte_pos();
                let hdr = padded.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
                if (len ^ nlen) != 0xffff {
                    return Err("stored length mismatch");
                }
                let src = padded.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                if o + len + OUT_MARGIN > out.len() {
                    let new_len = (out.len() * 2).max(o + len + OUT_MARGIN);
                    out.resize(new_len, 0);
                }
                out[o..o + len].copy_from_slice(src);
                o += len;
                b = Bits {
                    inp: padded,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, btype)?;
                loop {
                    let lim = out.len();
                    match self.body_u8(&mut b, out, o, 0, lim, true)? {
                        Body::End(no) => {
                            o = no;
                            break;
                        }
                        Body::Full(no) => {
                            o = no;
                            let new_len = (out.len().saturating_mul(2)).max(o + 65536 + OUT_MARGIN);
                            out.resize(new_len, 0);
                        }
                    }
                }
            }

            if o - hashed >= CRC_STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
            }

            let cur_bp = b.bitpos();
            if bfinal {
                if hashed < o {
                    h.update(&out[hashed..o]);
                }
                if let Some(hook) = split_hook.take() {
                    let tbp = hook.target_bp.load(Ordering::Acquire);
                    if tbp < S1_NONE && cur_bp > tbp {
                        fp_crossed = true;
                    }
                    hook.abort_c1.store(true, Ordering::Release);
                }
                return Ok(DirectOutcome::Eof {
                    out_len: o,
                    end_bp: cur_bp,
                    crc32: h.finalize(),
                    fp_crossed,
                });
            }

            if let Some(hook) = split_hook.as_ref() {
                if hook.c1_failed.load(Ordering::Acquire) {
                    split_hook = None;
                } else {
                    let tbp = hook.target_bp.load(Ordering::Acquire);
                    if tbp == S1_NONE {
                        split_hook = None;
                    } else if tbp != S1_PENDING {
                        if cur_bp == tbp {
                            if hashed < o {
                                h.update(&out[hashed..o]);
                            }
                            return Ok(DirectOutcome::HitSplit {
                                out_len: o,
                                end_bp: cur_bp,
                                prefix_crc: h,
                                bfinal: false,
                            });
                        } else if cur_bp > tbp {
                            hook.abort_c1.store(true, Ordering::Release);
                            fp_crossed = true;
                            split_hook = None;
                        }
                    }
                }
            }
        }
    }

    /// Decode into a bounded L2-hot rolling buffer (`WINDOW + STREAM_STRIPE + OUT_MARGIN`),
    /// flushing stripes straight to `writer` while retaining the exact trailing 32 KiB window.
    #[allow(clippy::too_many_arguments)]
    pub fn decode_stream_direct<W: Write>(
        &mut self,
        padded: &[u8],
        start_bp: u64,
        stop_bp: Option<u64>,
        roll: &mut Vec<u8>,
        win_in: &[u8; WINDOW],
        hist_in: usize,
        win_out: &mut [u8; WINDOW],
        hist_out: &mut usize,
        writer: &mut W,
        mut split_hook: Option<SplitHook<'_>>,
    ) -> Result<DirectOutcome, Err> {
        let need_roll = WINDOW + STREAM_STRIPE + OUT_MARGIN;
        if roll.len() < need_roll {
            roll.resize(need_roll, 0);
        }
        // Place trailing valid history in `roll[WINDOW - hist_in .. WINDOW]`.
        let hist_in = hist_in.min(WINDOW);
        if hist_in > 0 {
            roll[WINDOW - hist_in..WINDOW].copy_from_slice(&win_in[WINDOW - hist_in..WINDOW]);
        }
        let mut hist_base = WINDOW - hist_in;
        let mut o = WINDOW;
        let mut total_out = 0usize;
        let mut h = crc32fast::Hasher::new();
        let mut fp_crossed = false;
        let mut b = Bits::at(padded, start_bp)?;
        let flush_at = WINDOW + STREAM_STRIPE;

        let flush_buf = |roll: &mut [u8],
                         o: &mut usize,
                         hist_base: &mut usize,
                         h: &mut crc32fast::Hasher,
                         writer: &mut W|
         -> Result<(), Err> {
            if *o > WINDOW {
                h.update(&roll[WINDOW..*o]);
                writer.write_all(&roll[WINDOW..*o]).map_err(|_| "write failed")?;
                let avail = *o - *hist_base;
                let keep = avail.min(WINDOW);
                let src_start = *o - keep;
                let dst_start = WINDOW - keep;
                roll.copy_within(src_start..*o, dst_start);
                *hist_base = dst_start;
                *o = WINDOW;
            }
            Ok(())
        };

        loop {
            let bfinal = b.take(1)? != 0;
            let btype = b.take(2)?;
            if btype == 0 {
                b.align();
                let p = b.byte_pos();
                let hdr = padded.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
                if (len ^ nlen) != 0xffff {
                    return Err("stored length mismatch");
                }
                let src = padded.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                let mut rem = src;
                while !rem.is_empty() {
                    if o >= flush_at {
                        flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
                    }
                    let space = flush_at - o;
                    let take = space.min(rem.len());
                    roll[o..o + take].copy_from_slice(&rem[..take]);
                    o += take;
                    total_out += take;
                    rem = &rem[take..];
                }
                b = Bits {
                    inp: padded,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, btype)?;
                let lim = flush_at + OUT_MARGIN;
                loop {
                    let prev_o = o;
                    match self.body_u8(&mut b, roll, o, hist_base, lim, true)? {
                        Body::End(no) => {
                            total_out += no - prev_o;
                            o = no;
                            break;
                        }
                        Body::Full(no) => {
                            total_out += no - prev_o;
                            o = no;
                            flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
                        }
                    }
                }
            }

            if o >= flush_at {
                flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
            }

            let cur_bp = b.bitpos();
            if bfinal {
                flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
                let keep = (o - hist_base).min(WINDOW);
                win_out[WINDOW - keep..WINDOW].copy_from_slice(&roll[o - keep..o]);
                *hist_out = keep;
                if let Some(hook) = split_hook.take() {
                    let tbp = hook.target_bp.load(Ordering::Acquire);
                    if tbp < S1_NONE && cur_bp > tbp {
                        fp_crossed = true;
                    }
                    hook.abort_c1.store(true, Ordering::Release);
                }
                return Ok(DirectOutcome::Eof {
                    out_len: total_out,
                    end_bp: cur_bp,
                    crc32: h.finalize(),
                    fp_crossed,
                });
            }

            if let Some(hook) = split_hook.as_ref() {
                if hook.c1_failed.load(Ordering::Acquire) {
                    split_hook = None;
                } else {
                    let tbp = hook.target_bp.load(Ordering::Acquire);
                    if tbp == S1_NONE {
                        split_hook = None;
                    } else if tbp != S1_PENDING {
                        if cur_bp == tbp {
                            flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
                            let keep = (o - hist_base).min(WINDOW);
                            win_out[WINDOW - keep..WINDOW].copy_from_slice(&roll[o - keep..o]);
                            *hist_out = keep;
                            return Ok(DirectOutcome::HitSplit {
                                out_len: total_out,
                                end_bp: cur_bp,
                                prefix_crc: h,
                                bfinal: false,
                            });
                        } else if cur_bp > tbp {
                            hook.abort_c1.store(true, Ordering::Release);
                            fp_crossed = true;
                            split_hook = None;
                        }
                    }
                }
            }

            if let Some(stop) = stop_bp {
                if cur_bp >= stop {
                    flush_buf(roll, &mut o, &mut hist_base, &mut h, writer)?;
                    let keep = (o - hist_base).min(WINDOW);
                    win_out[WINDOW - keep..WINDOW].copy_from_slice(&roll[o - keep..o]);
                    *hist_out = keep;
                    return Ok(DirectOutcome::Stopped {
                        out_len: total_out,
                        end_bp: cur_bp,
                        crc32: h.finalize(),
                    });
                }
            }
        }
    }
}
