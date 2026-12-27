//! Safe-build Bounds-Check Elimination (F5) + `build_opt` (1-lit only) for `upigz_integration_candidate`.
//!
//! 100% safe Rust (`#![forbid(unsafe_code)]`, zero `unsafe`).
//!
//! Key fixes & BCE restructurings vs control `src/fast.rs`:
//! 1. Fixes `limit <= OUT_MARGIN (322)` bug (prevents safe panic & overflow on small buffers).
//! 2. Checks `hlit > 286 || hdist > 30` in `dynamic_header`.
//! 3. Uses fixed-size array refs (`&inp[pos..pos + 8]`, `split_at_mut(o)`,
//!    `&mut dest[..COPY_WIN]`, `[T; 4 * PW]` = 32-byte inline copies) and `len.min(258)`
//!    so LLVM proves bounds statically and eliminates panic branches inside the copy loop.
//! 4. Uses `lit.get(...)` / `dist.get(...)` on subtable lookups so no panic call is emitted.
//! 5. Uses `build_opt` (1-lit only, `split_at_mut` AVX2 doubling; 2-lit was stopped in Wave 2).

pub type Err = &'static str;

macro_rules! rd8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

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

pub const OUT_MARGIN: usize = 258 + 64;
pub const SLACK: usize = 16;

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

#[inline(always)]
pub(crate) fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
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
fn build<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
    build_opt(table, lens, bits, entry)
}

const COPY_WIN: usize = 288; // ceil(258/32)*32 = 288 <= OUT_MARGIN - 2 (320)

/// Output symbol trait with safe 32-byte non-overlapping copy primitives so LLVM
/// emits single AVX2 `vmovdqu` / `movq` ops without per-word bounds-check branches.
pub trait SymBce: Copy + Default + Send + Sync + 'static {
    const PW: usize; // symbols per 8-byte word
    const P32: usize; // symbols per 32-byte AVX2 word (4 * PW)
    fn lit(b: u8) -> Self;
    fn copy_match_w4_nonoverlap(
        hist: &[Self],
        s: usize,
        dest: &mut [Self; COPY_WIN],
        len: usize,
    );
    fn copy_match_dist1(v: Self, dest: &mut [Self; COPY_WIN], len: usize);
    fn copy_match_overlap(
        hist: &[Self],
        s: usize,
        dist: usize,
        dest: &mut [Self; COPY_WIN],
        len: usize,
    );
}

#[inline(always)]
fn copy_overlap_small<T: Copy>(
    hist: &[T],
    s: usize,
    dist: usize,
    dest: &mut [T; COPY_WIN],
    len: usize,
) {
    // Seed the first `dist` symbols from history, then double inside `dest` (safe, no overlap).
    let d_init = dist.min(len);
    dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
    let mut filled = d_init;
    while filled < len {
        let step = filled.min(len - filled);
        let (left, right) = dest.split_at_mut(filled);
        right[..step].copy_from_slice(&left[..step]);
        filled += step;
    }
}

impl SymBce for u8 {
    const PW: usize = 8;
    const P32: usize = 32;

    #[inline(always)]
    fn lit(b: u8) -> u8 {
        b
    }

    #[inline(always)]
    fn copy_match_w4_nonoverlap(hist: &[u8], s: usize, dest: &mut [u8; COPY_WIN], len: usize) {
        if len <= 32 {
            let src: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
            let dst: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *dst = *src;
            return;
        }
        let rounded = (len + 31) & !31;
        let src_sl = &hist[s..s + rounded];
        let dst_sl = &mut dest[..rounded];
        for (sc, dc) in src_sl.chunks_exact(32).zip(dst_sl.chunks_exact_mut(32)) {
            let sa: &[u8; 32] = sc.try_into().unwrap();
            let da: &mut [u8; 32] = dc.try_into().unwrap();
            *da = *sa;
        }
    }

    #[inline(always)]
    fn copy_match_dist1(v: u8, dest: &mut [u8; COPY_WIN], len: usize) {
        let pat = [v; 32];
        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
        *d0 = pat;
        if len > 32 {
            let rounded = (len + 31) & !31;
            for dc in dest[32..rounded].chunks_exact_mut(32) {
                let da: &mut [u8; 32] = dc.try_into().unwrap();
                *da = pat;
            }
        }
    }

    #[inline(always)]
    fn copy_match_overlap(
        hist: &[u8],
        s: usize,
        dist: usize,
        dest: &mut [u8; COPY_WIN],
        len: usize,
    ) {
        copy_overlap_small(hist, s, dist, dest, len);
    }
}

impl SymBce for u16 {
    const PW: usize = 4;
    const P32: usize = 16;

    #[inline(always)]
    fn lit(b: u8) -> u16 {
        b as u16
    }

    #[inline(always)]
    fn copy_match_w4_nonoverlap(hist: &[u16], s: usize, dest: &mut [u16; COPY_WIN], len: usize) {
        if len <= 16 {
            let src: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
            let dst: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
            *dst = *src;
            return;
        }
        let rounded = (len + 15) & !15;
        let src_sl = &hist[s..s + rounded];
        let dst_sl = &mut dest[..rounded];
        for (sc, dc) in src_sl.chunks_exact(16).zip(dst_sl.chunks_exact_mut(16)) {
            let sa: &[u16; 16] = sc.try_into().unwrap();
            let da: &mut [u16; 16] = dc.try_into().unwrap();
            *da = *sa;
        }
    }

    #[inline(always)]
    fn copy_match_dist1(v: u16, dest: &mut [u16; COPY_WIN], len: usize) {
        let pat = [v; 16];
        let d0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
        *d0 = pat;
        if len > 16 {
            let rounded = (len + 15) & !15;
            for dc in dest[16..rounded].chunks_exact_mut(16) {
                let da: &mut [u16; 16] = dc.try_into().unwrap();
                *da = pat;
            }
        }
    }

    #[inline(always)]
    fn copy_match_overlap(
        hist: &[u16],
        s: usize,
        dist: usize,
        dest: &mut [u16; COPY_WIN],
        len: usize,
    ) {
        copy_overlap_small(hist, s, dist, dest, len);
    }
}

pub struct Decoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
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

enum Body {
    End(usize),
    Full(usize),
}

pub struct Out {
    pub o: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
}

impl Decoder {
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
                o = self.stored(&mut b, out, o, lim)?;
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

    pub fn header_ok(&mut self, inp: &[u8], bitpos: u64) -> bool {
        let Ok(mut b) = Bits::at(inp, bitpos) else {
            return false;
        };
        let (Ok(0), Ok(2)) = (b.take(1), b.take(2)) else {
            return false;
        };
        self.dynamic_header_strict(&mut b).is_ok()
    }

    fn dynamic_header_strict(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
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
        if !codes_complete(&pl) {
            return Err("incomplete precode");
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
        if !codes_complete(&l[..hlit]) || !codes_complete(&l[hlit..total]) {
            return Err("incomplete code");
        }
        build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build_opt(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    fn stored<T: SymBce>(
        &mut self,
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

    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build(&mut self.dist[..], &l[288..320], DB, dist_entry)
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
        build(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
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
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    #[inline(never)]
    fn body<T: SymBce>(
        &self,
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

        // Fixed bug from control `src/fast.rs`: guard `limit <= OUT_MARGIN` explicitly
        // and verify `out.len() >= limit` (plus ensure `o + OUT_MARGIN < limit`).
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
                            let d3: &mut [T; 3] = (&mut out[o..o + 3]).try_into().unwrap();
                            d3[0] = T::lit(l0);
                            d3[1] = T::lit(l1);
                            d3[2] = T::lit(l2);
                            o += 3;
                            continue;
                        }
                        let d2: &mut [T; 2] = (&mut out[o..o + 2]).try_into().unwrap();
                        d2[0] = T::lit(l0);
                        d2[1] = T::lit(l1);
                        o += 2;
                    } else {
                        out[o] = T::lit(l0);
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

                // Single split_at_mut proves non-aliasing between `hist` and `dest`;
                // single fixed-array reborrow proves `dest.len() == COPY_WIN` (288 <= 320).
                let (hist, tail) = out.split_at_mut(o);
                if let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|s| <&mut [T; COPY_WIN]>::try_from(s).ok())
                {
                    if dst >= T::P32 {
                        let s0: &[T] = &hist[s..s + T::P32];
                        dest[..T::P32].copy_from_slice(s0);
                        if len > T::P32 {
                            let rounded_end = (len + (T::P32 - 1)) & !(T::P32 - 1);
                            if dst >= rounded_end {
                                for (sc, dc) in hist[s + T::P32..s + rounded_end]
                                    .chunks_exact(T::P32)
                                    .zip(dest[T::P32..rounded_end].chunks_exact_mut(T::P32))
                                {
                                    dc.copy_from_slice(sc);
                                }
                            } else {
                                let mut filled = T::P32;
                                while filled < len {
                                    let step = T::P32.min(len - filled);
                                    if filled + T::P32 <= dst {
                                        dest[filled..filled + T::P32]
                                            .copy_from_slice(&hist[s + filled..s + filled + T::P32]);
                                    } else if filled >= dst {
                                        let (l, r) = dest.split_at_mut(filled);
                                        r[..T::P32]
                                            .copy_from_slice(&l[filled - dst..filled - dst + T::P32]);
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
                                    filled += T::P32;
                                }
                            }
                        }
                    } else if dst >= T::PW {
                        dest[..T::PW].copy_from_slice(&hist[s..s + T::PW]);
                        let mut filled = T::PW;
                        while filled < len {
                            let step = T::PW.min(len - filled);
                            if filled + T::PW <= dst {
                                dest[filled..filled + T::PW]
                                    .copy_from_slice(&hist[s + filled..s + filled + T::PW]);
                            } else if filled >= dst {
                                let (l, r) = dest.split_at_mut(filled);
                                r[..T::PW]
                                    .copy_from_slice(&l[filled - dst..filled - dst + T::PW]);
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
                            filled += T::PW;
                        }
                    } else if dst == 1 {
                        T::copy_match_dist1(hist[s], dest, len);
                    } else {
                        T::copy_match_overlap(hist, s, dst, dest, len);
                    }
                    o += len;
                    continue 'fast;
                } else {
                    // Unreachable under invariant `o <= safe_limit - OUT_MARGIN`.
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

        // ---- checked loop: one symbol at a time, exact bounds ----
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
