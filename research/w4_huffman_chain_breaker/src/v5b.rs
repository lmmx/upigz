#![forbid(unsafe_code)]
//! Diagnostic implementation of Variant 5B:
//! Sign-bit dispatch (`(e as i32) < 0`) + **true single-refill fused length+distance path**
//! using a 2-step literal loop invariant (`bc >= 28` at loop entry).
//!
//! Proof of exact bit budget (`bc >= 28` at `'fast` top):
//! - 0 lits + len (<=11) + len_extra (<=5) = 16 <= 28
//! - 1 lit (<=11) + len (<=11) + len_extra (<=5) = 27 <= 28
//! - 2 lits (<=22) -> single `refill!()` -> `bc >= 56 >= 28`
//! - Rare `SUB` (0.2%): checks `if bc < 28 { refill!(); }` + `if pos > in_end { break }`
//! - Match path: ONE unconditional `refill!()` after `len_extra` -> `bc >= 56` ->
//!   consume `dist` (<=15 incl. subtable) + `dist_extra` (<=13) = 28 -> remaining `bc >= 28`!
//! - Completely eliminates `fast_bce.rs:983` (`else if (bc & 0xff) < 28 + 11`) AND the
//!   second match refill!

use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub type Err = &'static str;

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

pub const OUT_MARGIN: usize = 258 + 64;
const COPY_WIN: usize = 288;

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

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl Bits<'_> {
    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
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

// Re-export minimal `build_opt` copy? Wait — `build_opt` is pub(crate) in integration_candidate.
// Let's keep a tiny local helper calling the same algorithm without touching integration_candidate!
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
fn build_opt_local<F: Fn(usize, u32) -> u32 + Copy>(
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
            max_len = max_len.max(lu);
            min_len = min_len.min(lu);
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

// Keep unused import suppressed by simply removing it above in next edit if needed.
#[allow(dead_code)]
fn _touch_unused() {
    let _ = &build_opt_local::<fn(usize, u32) -> u32>;
}

pub struct DecoderV5b {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for DecoderV5b {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl DecoderV5b {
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
                0 => o = self.stored(&mut b, out, o, limit)?,
                t => {
                    self.tables(&mut b, t)?;
                    o = self.body(&mut b, out, o, limit)?;
                }
            }
            if last {
                b.align();
                return Ok((o, b.byte_pos()));
            }
        }
    }

    fn stored(&mut self, b: &mut Bits<'_>, out: &mut [u8], o: usize, limit: usize) -> Result<usize, Err> {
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

    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build_opt_local(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build_opt_local(&mut self.dist[..], &l[288..320], DB, dist_entry)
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
        build_opt_local(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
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
        build_opt_local(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build_opt_local(&mut self.dist[..], &l[hlit..total], DB, dist_entry)
    }

    #[inline(never)]
    fn body(&self, b: &mut Bits<'_>, out: &mut [u8], mut o: usize, limit: usize) -> Result<usize, Err> {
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
                if (e as i32) < 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        let d2: &mut [u8; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                        d2[0] = l0;
                        d2[1] = l1;
                        o += 2;
                        continue;
                    }
                    out[o] = l0;
                    o += 1;
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        return Err("invalid literal/length code");
                    }
                    if (bc & 0xff) < 28 {
                        if pos > in_end {
                            break false;
                        }
                        refill!();
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        if pos > in_end {
                            out[o] = l;
                            o += 1;
                            break false;
                        }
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
                    if pos > in_end {
                        break false;
                    }
                }
                // Guaranteed single-refill match path (zero `if bc < 39` branch!):
                // `len_extra` is already valid in `saved` (<= 27 <= 28 bits since loop top).
                // One unconditional `refill!()` restores `bc >= 56`, which covers
                // `dist` (<= 15 incl. subtable) + `dist_extra` (<= 13) = 28, leaving `bc >= 28`!
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                refill!();
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                }
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst > o || dst == 0 {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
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
                            let rounded_end = (len + 31) & !31;
                            if dst >= rounded_end {
                                for (sc, dc) in hist[s + 32..s + rounded_end]
                                    .chunks_exact(32)
                                    .zip(dest[32..rounded_end].chunks_exact_mut(32))
                                {
                                    let sa: &[u8; 32] = sc.try_into().unwrap();
                                    let da: &mut [u8; 32] = dc.try_into().unwrap();
                                    *da = *sa;
                                }
                            } else {
                                let mut filled = 32;
                                while filled < len {
                                    let step = 32.min(len - filled);
                                    if filled + 32 <= dst {
                                        dest[filled..filled + 32]
                                            .copy_from_slice(&hist[s + filled..s + filled + 32]);
                                    } else if filled >= dst {
                                        let (l, r) = dest.split_at_mut(filled);
                                        r[..32].copy_from_slice(&l[filled - dst..filled - dst + 32]);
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
                        dest[..8].copy_from_slice(&hist[s..s + 8]);
                        let mut filled = 8;
                        while filled < len {
                            let step = 8.min(len - filled);
                            if filled + 8 <= dst {
                                dest[filled..filled + 8]
                                    .copy_from_slice(&hist[s + filled..s + filled + 8]);
                            } else if filled >= dst {
                                let (l, r) = dest.split_at_mut(filled);
                                r[..8].copy_from_slice(&l[filled - dst..filled - dst + 8]);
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
                            let (left, right) = dest.split_at_mut(filled);
                            right[..step].copy_from_slice(&left[..step]);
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
            return Ok(o);
        }

        loop {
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
            if (e as i32) < 0 {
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
        Ok(o)
    }
}

pub fn decode_v5b_crc_prealloc_1t(
    padded: &[u8],
    data_len: usize,
    out: &mut [u8],
) -> Result<(usize, u32), Err> {
    if data_len == 0 {
        return Err("empty gzip stream");
    }
    let mut dec = DecoderV5b::default();
    let mut pos = 0usize;
    let mut last_crc = 0u32;
    let mut total = 0usize;
    let limit = out.len().saturating_sub(OUT_MARGIN + 16);
    while pos < data_len {
        let hdr_end = parse_header(&padded[..data_len], pos)?;
        let (n, end_pos) = dec.decode(padded, hdr_end, &mut out[total..], limit.saturating_sub(total))?;
        if end_pos + 8 > data_len {
            return Err("truncated trailer");
        }
        let crc = crc32fast::hash(&out[total..total + n]);
        last_crc = crc;
        pos = verify_trailer(&padded[..data_len], end_pos, crc, n as u32)?;
        total += n;
    }
    Ok((total, last_crc))
}
