//! Standalone `#![forbid(unsafe_code)]` repaired Huffman table builder and 3-step-preserving
//! fast DEFLATE decoder fixing Defect 3:
//! 1. Single-pass inline subtable builder (`build_opt_inline`) handling ALL valid complete
//!    Huffman trees (including `max_len > bits` AND hypothetical `min_len > bits`) with zero
//!    `build_slow` delegation, while keeping strict Kraft completeness checks intact.
//! 2. `L983` match-path single-refill cleanup preserving `fast_bce`'s 3-step literal unroll
//!    (does NOT regress to 2-step as in W4 `5B`).
//!    Provides const-generic `RefillMode` (`Base`, `Hoisted`, `Uncond`) so CP3 measures exact
//!    Cachegrind `Ir`/`Bcm`/`objdump` deltas on all 6 normal dynamic `cg_*` slices.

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
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Match-path refill cleanup selector (all variants preserve the 3-step literal unroll).
pub const REFILL_BASE: u8 = 0; // Original fast_bce duplicate `(bc & 0xff) < 28 + 11` checks
pub const REFILL_HOISTED: u8 = 1; // Single hoisted `if (bc & 0xff) < 28 + 11 { refill!(); }`
pub const REFILL_UNCOND: u8 = 2; // Unconditional post-len refill + `in_end = inp.len() - 15`

macro_rules! rd8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}

#[inline(always)]
pub fn lit_entry(sym: usize, l: u32) -> u32 {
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
pub fn dist_entry(sym: usize, l: u32) -> u32 {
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
        if l as usize >= 16 {
            return Err("bad code length");
        }
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    let mut nz = 0u32;
    for c in &count[1..] {
        nz += *c as u32;
        left = (left << 1) - *c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left > 0 && !(nz == 0 || (nz == 1 && count[1] == 1)) {
        return Err("incomplete code");
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let main = 1usize << bits;
    if main > table.len() {
        return Err("table overflow");
    }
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

/// Single-pass inline subtable builder handling ALL valid complete Huffman trees
/// (`max_len > bits` AND even hypothetical `min_len > bits`) with zero `build_slow` hits.
/// Keeps strict Kraft completeness checks (`left < 0` -> `Err("over-subscribed code")`;
/// incomplete `left != 0` or empty tree -> `build_slow` filling `INVALID`).
#[inline(always)]
pub fn build_opt_inline<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
    build_opt_inline_inner(table, lens, bits, entry, None)
}

/// Same as `build_opt_inline`, additionally incrementing `slow_hits` whenever `build_slow` runs.
#[inline]
pub fn build_opt_inline_counted<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    slow_hits: &mut u64,
) -> Result<(), Err> {
    build_opt_inline_inner(table, lens, bits, entry, Some(slow_hits))
}

#[inline(always)]
fn build_opt_inline_inner<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    slow_hits: Option<&mut u64>,
) -> Result<(), Err> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    for &l in lens {
        let lu = l as usize;
        if lu >= 16 {
            return Err("bad code length");
        }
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
        if let Some(h) = slow_hits {
            *h += 1;
        }
        return build_slow(table, lens, bits, entry);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 {
        if let Some(h) = slow_hits {
            *h += 1;
        }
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
    let mut cw = 0usize;
    let mut i = 0usize;

    if min_len as u32 <= bits {
        let mut cur_end = 1usize << len;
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
    }

    // Single-pass inline subtable builder for all remaining codes with length > bits
    // (also handles hypothetical valid complete trees with min_len > bits!).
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

fn codes_complete(lens: &[u8]) -> bool {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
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
    fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let lo = ((e >> 8) & 0xf) as u32;
    let hi = e & 0x3f;
    ((saved >> lo) & ((1u64 << hi.wrapping_sub(lo)) - 1)) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    let lo = (e >> 8) & 0xf;
    let n = (e & 0x3f) - lo;
    if n == 0 {
        0
    } else {
        ((saved >> lo) & ((1u64 << n) - 1)) as usize
    }
}

#[inline(always)]
fn copy_match_tail(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let mut s = o - dist;
    let mut t = o;
    let end = o + len;
    if dist == 1 {
        let v = out[s];
        out[o..end].fill(v);
    } else if dist >= 8 {
        while t + 8 <= end {
            let w: [u8; 8] = out[s..s + 8].try_into().unwrap();
            out[t..t + 8].copy_from_slice(&w);
            s += 8;
            t += 8;
        }
        while t < end {
            out[t] = out[s];
            s += 1;
            t += 1;
        }
    } else {
        while t < end {
            out[t] = out[s];
            s += 1;
            t += 1;
        }
    }
}

/// Repaired direct `u8` DEFLATE decoder using `build_opt_inline` and configurable 3-step-safe
/// match-path refill cleanup (`REFILL_BASE` / `REFILL_HOISTED` / `REFILL_UNCOND`).
pub struct DirectDecoderRepaired<const REFILL_MODE: u8 = REFILL_UNCOND> {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
    fixed_ready: bool,
    pub build_slow_hits: u64,
}

impl<const REFILL_MODE: u8> Default for DirectDecoderRepaired<REFILL_MODE> {
    fn default() -> Self {
        Self {
            lit: [0; LIT_ENOUGH],
            dist: [0; DIST_ENOUGH],
            fixed_ready: false,
            build_slow_hits: 0,
        }
    }
}

impl<const REFILL_MODE: u8> DirectDecoderRepaired<REFILL_MODE> {
    fn tables(&mut self, b: &mut Bits<'_>, btype: u64) -> Result<(), Err> {
        match btype {
            1 => {
                if !self.fixed_ready {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    let d = [5u8; 32];
                    build_opt_inline_counted(
                        &mut self.lit,
                        &l,
                        LB,
                        lit_entry,
                        &mut self.build_slow_hits,
                    )?;
                    build_opt_inline_counted(
                        &mut self.dist,
                        &d,
                        DB,
                        dist_entry,
                        &mut self.build_slow_hits,
                    )?;
                    self.fixed_ready = true;
                }
                Ok(())
            }
            2 => {
                self.fixed_ready = false;
                self.dynamic_header(b)
            }
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("bad dynamic header counts");
        }
        let mut pl = [0u8; 19];
        for i in 0..hclen {
            pl[CL_ORDER[i]] = b.take(3)? as u8;
        }
        if !codes_complete(&pl) {
            return Err("incomplete code length code");
        }
        let mut pt = [0u32; 128];
        build_opt_inline_counted(
            &mut pt,
            &pl,
            7,
            |s, l| ((s as u32) << 16) | l,
            &mut self.build_slow_hits,
        )?;
        let total = hlit + hdist;
        let mut l = [0u8; 320];
        let mut i = 0usize;
        while i < total {
            if b.bc < 14 {
                b.refill()?;
            }
            let e = pt[(b.bb & 127) as usize];
            let sym = (e >> 16) as usize;
            let len = e & 0x3f;
            if len == 0 {
                return Err("bad code length symbol");
            }
            b.bb >>= len;
            b.bc -= len;
            if sym < 16 {
                l[i] = sym as u8;
                i += 1;
            } else if sym == 16 {
                if i == 0 {
                    return Err("repeat at start");
                }
                let rep = b.take(2)? as usize + 3;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                let v = l[i - 1];
                l[i..i + rep].fill(v);
                i += rep;
            } else if sym == 17 {
                let rep = b.take(3)? as usize + 3;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                i += rep;
            } else {
                let rep = b.take(7)? as usize + 11;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                i += rep;
            }
        }
        if i > total {
            return Err("code lengths overflow");
        }
        if l[256] == 0 {
            return Err("no end-of-block code");
        }
        build_opt_inline_counted(
            &mut self.lit,
            &l[..hlit],
            LB,
            lit_entry,
            &mut self.build_slow_hits,
        )?;
        build_opt_inline_counted(
            &mut self.dist,
            &l[hlit..total],
            DB,
            dist_entry,
            &mut self.build_slow_hits,
        )?;
        Ok(())
    }

    fn read_stored<'a>(&self, b: &mut Bits<'a>, body_end: usize) -> Result<&'a [u8], Err> {
        b.align();
        let len = b.take(16)? as usize;
        let nlen = b.take(16)? as usize;
        if (len ^ nlen) != 0xffff {
            return Err("stored block length mismatch");
        }
        let start = (b.bitpos() / 8) as usize;
        let end = start.checked_add(len).ok_or("stored block overrun")?;
        if end > body_end || end > b.inp.len() {
            return Err("stored block overrun");
        }
        *b = Bits::at(b.inp, end as u64 * 8)?;
        Ok(&b.inp[start..end])
    }

    /// Decode one DEFLATE member starting at byte `body` inside `padded` (with strict
    /// `data_len` bound so trailing `IN_PAD` bytes cannot satisfy stored/body EOF).
    /// Returns `(out_len, end_bitpos)`.
    pub fn decode_bounded(
        &mut self,
        padded: &[u8],
        body: usize,
        data_len: usize,
        out: &mut [u8],
        limit: usize,
    ) -> Result<(usize, u64), Err> {
        let body_end = data_len.checked_sub(8).ok_or("truncated gzip trailer")?;
        if body > body_end || data_len > padded.len() {
            return Err("input overrun");
        }
        let mut b = Bits::at(padded, body as u64 * 8)?;
        let mut o = 0usize;
        let safe_limit = limit.min(out.len());
        loop {
            let last = b.take(1)? == 1;
            let btype = b.take(2)?;
            if btype == 0 {
                let src = self.read_stored(&mut b, body_end)?;
                if o + src.len() > safe_limit {
                    return Err("output overrun");
                }
                out[o..o + src.len()].copy_from_slice(src);
                o += src.len();
            } else {
                self.tables(&mut b, btype)?;
                o = self.body_u8(&mut b, out, o, safe_limit)?;
            }
            if last {
                b.align();
                return Ok((o, b.bitpos()));
            }
        }
    }

    /// Decode into a growable `Vec<u8>` (pre-sized safely), never reading past `body_end`.
    pub fn decode_vec_bounded(
        &mut self,
        padded: &[u8],
        body: usize,
        data_len: usize,
        out: &mut Vec<u8>,
    ) -> Result<u64, Err> {
        let body_end = data_len.checked_sub(8).ok_or("truncated gzip trailer")?;
        if body > body_end || data_len > padded.len() {
            return Err("input overrun");
        }
        let mut b = Bits::at(padded, body as u64 * 8)?;
        let mut o = out.len();
        loop {
            let last = b.take(1)? == 1;
            let btype = b.take(2)?;
            if btype == 0 {
                let src = self.read_stored(&mut b, body_end)?;
                if out.len() < o + src.len() + OUT_MARGIN + 16 {
                    let need = (o + src.len() + OUT_MARGIN + 1024).max(out.len() + (out.len() / 2).max(65536));
                    out.resize(need, 0);
                }
                out[o..o + src.len()].copy_from_slice(src);
                o += src.len();
            } else {
                self.tables(&mut b, btype)?;
                loop {
                    if out.len() < o + OUT_MARGIN + 1024 {
                        let grow = (out.len() / 2).max(65536);
                        out.resize(out.len() + grow, 0);
                    }
                    let lim = out.len() - 16;
                    let (no, ended) = self.body_u8_inner(&mut b, out, o, lim, true)?;
                    o = no;
                    if ended {
                        break;
                    }
                }
            }
            if last {
                b.align();
                out.truncate(o);
                return Ok(b.bitpos());
            }
        }
    }

    #[inline(never)]
    fn body_u8(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        o: usize,
        limit: usize,
    ) -> Result<usize, Err> {
        let (no, ended) = self.body_u8_inner(b, out, o, limit, false)?;
        if !ended {
            return Err("output overrun");
        }
        Ok(no)
    }

    #[inline(never)]
    fn body_u8_inner(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        grow: bool,
    ) -> Result<(usize, bool), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        // For REFILL_UNCOND, each fast iteration performs at most 2 refills (each advancing `pos`
        // by <= 7 bytes), so `in_end = inp.len() - 15` guarantees both `rd8!(inp, pos)` loads
        // stay strictly in bounds without per-refill bounds checks.
        let in_end = if REFILL_MODE == REFILL_UNCOND {
            inp.len().saturating_sub(15)
        } else {
            inp.len().saturating_sub(8)
        };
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
                // Preserves fast_bce's 3-step literal unroll!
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
                let mut d;
                if REFILL_MODE == REFILL_UNCOND {
                    // Single unconditional refill after len: guarantees `bc >= 56` before dist
                    // lookup+subtable+extra (max 28b), leaving >= 28b for the next lit peek!
                    refill!();
                    d = dist[(bb & DM) as usize];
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
                } else if REFILL_MODE == REFILL_HOISTED {
                    if (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    d = dist[(bb & DM) as usize];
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
                } else {
                    d = dist[(bb & DM) as usize];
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
                                    l[filled - dist_len_safe(dst)..filled - dist_len_safe(dst) + 8]
                                        .try_into()
                                        .unwrap();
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
                } else {
                    copy_match_tail(out, o, len, dst);
                    o += len;
                    break 'fast false;
                }
            }
        };

        b.pos = pos;
        b.bb = bb;
        b.bc = bc & 0xff;
        if ended {
            return Ok((o, true));
        }

        // Exact safe slow tail (handles short buffers, `limit <= OUT_MARGIN`, and EOF).
        loop {
            if grow && o + OUT_MARGIN > safe_limit {
                return Ok((o, false));
            }
            if b.bc < 15 && b.pos + 8 <= inp.len() {
                b.refill()?;
            }
            if b.bc < 15 {
                while b.bc < 15 && b.pos < inp.len() {
                    b.bb |= (inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
            }
            let mut e = lit[(b.bb & LM) as usize];
            if e & SUB != 0 && e & EXC != 0 {
                let first = LB;
                if b.bc < first {
                    return Err("input overrun");
                }
                b.bb >>= first;
                b.bc -= first;
                let sb = (e >> 8) & 0xf;
                while b.bc < sb && b.pos < inp.len() {
                    b.bb |= (inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
                let sub_idx = ((e >> 16) & 0x7fff) as usize + (b.bb & ((1 << sb) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            let lbits = (e >> 8) & 0xf;
            let total_bits = e & 0x3f;
            if b.bc < total_bits {
                while b.bc < total_bits && b.pos < inp.len() {
                    b.bb |= (inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
                if b.bc < total_bits {
                    return Err("input overrun");
                }
            }
            let saved = b.bb;
            b.bb >>= total_bits;
            b.bc -= total_bits;
            if e & LIT != 0 {
                if o >= safe_limit {
                    if grow {
                        return Ok((o, false));
                    }
                    return Err("output overrun");
                }
                out[o] = (e >> 16) as u8;
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    // Undo excess? lbits == total_bits for EOB!
                    let _ = lbits;
                    return Ok((o, true));
                }
                return Err("invalid literal/length code");
            }
            let len = ((e >> 16) as usize + extra(saved, e)).min(258);
            while b.bc < 15 && b.pos < inp.len() {
                b.bb |= (inp[b.pos] as u64) << b.bc;
                b.pos += 1;
                b.bc += 8;
            }
            let mut d = dist[(b.bb & DM) as usize];
            if d & SUB != 0 && d & EXC != 0 {
                if b.bc < DB {
                    return Err("input overrun");
                }
                b.bb >>= DB;
                b.bc -= DB;
                let sb = (d >> 8) & 0xf;
                while b.bc < sb && b.pos < inp.len() {
                    b.bb |= (inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
                let sub_idx = ((d >> 16) & 0x7fff) as usize + (b.bb & ((1 << sb) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let dtot = d & 0x3f;
            if b.bc < dtot {
                while b.bc < dtot && b.pos < inp.len() {
                    b.bb |= (inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
                if b.bc < dtot {
                    return Err("input overrun");
                }
            }
            let saved = b.bb;
            b.bb >>= dtot;
            b.bc -= dtot;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            if o + len > safe_limit {
                return Err("output overrun");
            }
            copy_match_tail(out, o, len, dst);
            o += len;
        }
    }
}

#[inline(always)]
fn dist_len_safe(dst: usize) -> usize {
    dst
}
