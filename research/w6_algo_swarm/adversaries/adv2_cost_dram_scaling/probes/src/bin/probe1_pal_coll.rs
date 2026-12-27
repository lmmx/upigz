#![forbid(unsafe_code)]
//! Probe 1: Exact integrated register-pressure & Cachegrind probe of W5's real
//! `body_direct_u8` hot loop with vs without `PAL_COLL = 1 << 12` in the cold `EXC` arm,
//! vs `GhostU8` dynamic-header pre-remap (zero hot-loop change), vs clean `direct_1t::body_u8`
//! slice loop. Runs on real calibration streams (`cg_wd-16.json.gz`, `cg_binary-8.tar.gz`).

use std::env;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

pub type Err = &'static str;

pub const WINDOW: usize = 32768;
pub const LIN_OUT_MARGIN: usize = 322;
pub const STRIPE: usize = 65536;
pub const COPY_WIN_U8: usize = 288;

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const PAL_COLL: u32 = 1 << 12;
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

// Exact W5 `repaired_tables::build_opt_inline_rfc`
#[inline(always)]
fn build_opt_inline_rfc<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    allow_empty: bool,
) -> Result<(), Err> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    let mut first_nz_sym = 0usize;
    let mut nz = 0u32;
    for (sym, &l) in lens.iter().enumerate() {
        let lu = l as usize;
        if lu >= 16 {
            return Err("bad code length");
        }
        count[lu] += 1;
        if lu != 0 {
            if nz == 0 {
                first_nz_sym = sym;
            }
            nz += 1;
            if lu > max_len {
                max_len = lu;
            }
            if lu < min_len {
                min_len = lu;
            }
        }
    }
    count[0] = 0;
    let main = 1usize << bits;
    if main > table.len() {
        return Err("table overflow");
    }
    if nz == 0 {
        if !allow_empty {
            return Err("incomplete code");
        }
        table[..main].fill(INVALID);
        return Ok(());
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 {
        if nz == 1 && count[1] == 1 {
            table[..main].fill(INVALID);
            let e = entry(first_nz_sym, 1);
            let mut i = 0usize;
            while i < main {
                table[i] = e;
                i += 2;
            }
            return Ok(());
        }
        return Err("incomplete code");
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

// Exact W5 `l2_copy`
#[inline(never)]
pub fn copy_overlap_u8_l2(
    hist: &[u8],
    s: usize,
    dist: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
    if dist == 1 {
        let Some(&v) = hist.get(s) else { return };
        let pat = [v; 32];
        let mut off = 0usize;
        while off < len {
            if let Some(d) = dest.get_mut(off..).and_then(|x| x.first_chunk_mut::<32>()) {
                *d = pat;
            }
            off += 32;
        }
        return;
    }
    let d_init = dist.min(len);
    if let (Some(src), Some(dst)) = (hist.get(s..s + d_init), dest.get_mut(..d_init)) {
        dst.copy_from_slice(src);
    } else {
        return;
    }
    let mut filled = d_init;
    while filled < len {
        let step = filled.min(len - filled);
        if let Some((left, right)) = dest.split_at_mut_checked(filled) {
            if let (Some(src), Some(dst)) = (left.get(..step), right.get_mut(..step)) {
                dst.copy_from_slice(src);
            } else {
                break;
            }
        } else {
            break;
        }
        filled += step;
    }
}

#[inline(always)]
fn copy_tier2_ge8_u8_l2(
    hist: &[u8],
    s: usize,
    dst: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
    if dst >= len {
        if len <= 8 {
            if let (Some(sc), Some(dc)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                dest.first_chunk_mut::<8>(),
            ) {
                *dc = *sc;
            }
        } else if len <= 16 {
            if let (Some(s0), Some(s1)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                hist.get(s + len - 8..).and_then(|h| h.first_chunk::<8>()),
            ) {
                dest[..8].copy_from_slice(s0);
                if let Some(d1) = dest.get_mut(len - 8..).and_then(|d| d.first_chunk_mut::<8>()) {
                    *d1 = *s1;
                }
            }
        } else if let (Some(s0), Some(s1)) = (
            hist.get(s..).and_then(|h| h.first_chunk::<16>()),
            hist.get(s + len - 16..).and_then(|h| h.first_chunk::<16>()),
        ) {
            dest[..16].copy_from_slice(s0);
            if let Some(d1) = dest.get_mut(len - 16..).and_then(|d| d.first_chunk_mut::<16>()) {
                *d1 = *s1;
            }
        }
    } else {
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
}

#[inline(always)]
fn copy_long_ge32_u8_l2(
    hist: &[u8],
    s: usize,
    dst: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
    if dst >= len {
        if let (Some(src), Some(dst_sl)) = (hist.get(s..s + len), dest.get_mut(..len)) {
            let (s_chunks, _) = src[32..].as_chunks::<32>();
            let (d_chunks, _) = dst_sl[32..].as_chunks_mut::<32>();
            for (dc, sc) in d_chunks.iter_mut().zip(s_chunks.iter()) {
                *dc = *sc;
            }
            if (len - 32) & 31 != 0 {
                if let (Some(sc), Some(dc)) = (src.last_chunk::<32>(), dst_sl.last_chunk_mut::<32>()) {
                    *dc = *sc;
                }
            }
        }
    } else {
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
}

#[inline(always)]
fn match_copy_u8_l2(out: &mut [u8], o: usize, dst: usize, len: usize) -> bool {
    let s = o - dst;
    let Some((hist, tail)) = out.split_at_mut_checked(o) else {
        return false;
    };
    let Some(dest) = tail.first_chunk_mut::<COPY_WIN_U8>() else {
        return false;
    };
    if dst >= 32 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 32 {
            copy_long_ge32_u8_l2(hist, s, dst, dest, len);
        }
    } else if dst >= 8 {
        copy_tier2_ge8_u8_l2(hist, s, dst, dest, len);
    } else {
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
    true
}

#[inline(always)]
fn copy_match_u8_base(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
}

#[inline(always)]
fn ensure_tail_cap(buf: &mut Vec<u8>, need: usize) {
    if buf.len() < need {
        let next = (buf.len().saturating_mul(2)).max(need).max(262_144);
        buf.resize(next, 0);
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], byte_pos: usize) -> Self {
        let mut b = Bits { inp, pos: byte_pos, bb: 0, bc: 0 };
        b.refill();
        b
    }
    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }
    #[inline(always)]
    fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.inp.len() {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }
    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, Err> {
        if self.bc < n {
            self.refill();
            if self.bc < n {
                return Err("input overrun");
            }
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    #[inline(always)]
    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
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

struct TokState {
    tail_buf: Vec<u8>,
    tail_len: usize,
    tail_hashed: usize,
    tail_crc: crc32fast::Hasher,
    coll_count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyExit {
    Eob,
    PalColl(u8),
}

struct Decoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Decoder {
    fn new() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
        }
    }

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let d = [5u8; 32];
                build_opt_inline_rfc(&mut self.lit, &l, LB, lit_entry, false)?;
                build_opt_inline_rfc(&mut self.dist, &d, DB, dist_entry, true)?;
                Ok(())
            }
            2 => {
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let hlit = b.take(5)? as usize + 257;
                let hdist = b.take(5)? as usize + 1;
                let hclen = b.take(4)? as usize + 4;
                let mut pl = [0u8; 19];
                for i in 0..hclen {
                    pl[ORDER[i]] = b.take(3)? as u8;
                }
                let mut pt = [INVALID; 128];
                build_opt_inline_rfc(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l, false)?;
                let total = hlit + hdist;
                let mut l = [0u8; 316];
                let mut i = 0usize;
                while i < total {
                    b.refill();
                    let e = pt[(b.bb & 127) as usize];
                    let cl = e & 0xff;
                    b.bb >>= cl;
                    b.bc -= cl;
                    let sym = (e >> 16) as usize;
                    if sym < 16 {
                        l[i] = sym as u8;
                        i += 1;
                    } else {
                        let (val, rep) = match sym {
                            16 => (l[i - 1], 3 + b.take(2)? as usize),
                            17 => (0u8, 3 + b.take(3)? as usize),
                            18 => (0u8, 11 + b.take(7)? as usize),
                            _ => return Err("invalid precode"),
                        };
                        l[i..i + rep].fill(val);
                        i += rep;
                    }
                }
                build_opt_inline_rfc(&mut self.lit, &l[..hlit], LB, lit_entry, false)?;
                build_opt_inline_rfc(&mut self.dist, &l[hlit..total], DB, dist_entry, true)?;
                Ok(())
            }
            _ => Err("invalid btype"),
        }
    }

    #[cold]
    #[inline(never)]
    fn cold_handle_pal_coll(&mut self, sym: u8, o: usize, tok: &mut TokState) {
        // Simulates a realistic cold handler that touches `self.lit`, `tok.tail_buf`, `tok.coll_count`
        tok.coll_count += 1;
        tok.tail_buf[o] = sym;
        // Patch one entry to prevent dead-code elimination
        self.lit[0] |= 0;
        black_box(tok.coll_count);
    }

    /// Variant 1: EXACT unmodified W5 `body_direct_u8::<L2=true, L983_FIX=false, C0_GUARD=false>`
    #[inline(never)]
    fn body_w5_base<const WITH_CRC: bool, const L983_FIX: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokState,
    ) -> Result<(), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let mut o = WINDOW + tok.tail_len;
        ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
        let mut out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
        let mut tail_hashed = tok.tail_hashed;
        let tail_crc = &mut tok.tail_crc;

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

        let ended = if pos > in_end {
            false
        } else {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end {
                    break false;
                }
                if o >= out_safe {
                    if WITH_CRC {
                        let cur_tail = o - WINDOW;
                        if cur_tail - tail_hashed >= STRIPE {
                            tail_crc.update(&tok.tail_buf[WINDOW + tail_hashed..o]);
                            tail_hashed = cur_tail;
                        }
                    }
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                }
                let out = &mut tok.tail_buf[..out_safe + LIN_OUT_MARGIN];
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = l;
                        o += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            out[o] = l;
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
                if L983_FIX {
                    refill!();
                }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if !L983_FIX && (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if !L983_FIX && (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                if !match_copy_u8_l2(out, o, dst, len) {
                    copy_match_u8_base(out, o, len, dst);
                }
                o += len;
                if WITH_CRC {
                    let cur_tail = o - WINDOW;
                    if cur_tail - tail_hashed >= STRIPE {
                        tail_crc.update(&out[WINDOW + tail_hashed..o]);
                        tail_hashed = cur_tail;
                    }
                }
                if pos > in_end {
                    break false;
                }
                if L983_FIX {
                    refill!();
                    e = lit[(bb & LM) as usize];
                } else {
                    e = lit[(bb & LM) as usize];
                    refill!();
                }
                continue 'fast;
            }
        };
        bc &= 0xff;
        if !ended {
            loop {
                if o >= out_safe {
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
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
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    tok.tail_buf[o] = (e >> 16) as u8;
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
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                copy_match_u8_base(&mut tok.tail_buf, o, len, dst);
                o += len;
            }
        }
        tok.tail_len = o - WINDOW;
        tok.tail_hashed = tail_hashed;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(())
    }

    /// Variant 2: W5 `body_direct_u8` with `PAL_COLL = 1 << 12` returning `BodyExit::PalColl(sym)`
    #[inline(never)]
    fn body_w5_pal_exit<const WITH_CRC: bool, const L983_FIX: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokState,
    ) -> Result<BodyExit, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let mut o = WINDOW + tok.tail_len;
        ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
        let mut out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
        let mut tail_hashed = tok.tail_hashed;
        let tail_crc = &mut tok.tail_crc;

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

        let exit_opt: Option<BodyExit> = if pos > in_end {
            None
        } else {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end {
                    break None;
                }
                if o >= out_safe {
                    if WITH_CRC {
                        let cur_tail = o - WINDOW;
                        if cur_tail - tail_hashed >= STRIPE {
                            tail_crc.update(&tok.tail_buf[WINDOW + tail_hashed..o]);
                            tail_hashed = cur_tail;
                        }
                    }
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                }
                let out = &mut tok.tail_buf[..out_safe + LIN_OUT_MARGIN];
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = l;
                        o += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            out[o] = l;
                            o += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break Some(BodyExit::Eob);
                        }
                        if e & PAL_COLL != 0 {
                            break Some(BodyExit::PalColl((e >> 16) as u8));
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
                            break Some(BodyExit::Eob);
                        }
                        if e & PAL_COLL != 0 {
                            break Some(BodyExit::PalColl((e >> 16) as u8));
                        }
                        return Err("invalid literal/length code");
                    }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                if L983_FIX {
                    refill!();
                }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if !L983_FIX && (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if !L983_FIX && (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                if !match_copy_u8_l2(out, o, dst, len) {
                    copy_match_u8_base(out, o, len, dst);
                }
                o += len;
                if WITH_CRC {
                    let cur_tail = o - WINDOW;
                    if cur_tail - tail_hashed >= STRIPE {
                        tail_crc.update(&out[WINDOW + tail_hashed..o]);
                        tail_hashed = cur_tail;
                    }
                }
                if pos > in_end {
                    break None;
                }
                if L983_FIX {
                    refill!();
                    e = lit[(bb & LM) as usize];
                } else {
                    e = lit[(bb & LM) as usize];
                    refill!();
                }
                continue 'fast;
            }
        };
        bc &= 0xff;
        if let Some(ex) = exit_opt {
            tok.tail_len = o - WINDOW;
            tok.tail_hashed = tail_hashed;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(ex);
        }
        loop {
            if o >= out_safe {
                ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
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
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                tok.tail_buf[o] = (e >> 16) as u8;
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    break;
                }
                if e & PAL_COLL != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    tok.tail_len = o - WINDOW;
                    tok.tail_hashed = tail_hashed;
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    return Ok(BodyExit::PalColl((e >> 16) as u8));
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            copy_match_u8_base(&mut tok.tail_buf, o, len, dst);
            o += len;
        }
        tok.tail_len = o - WINDOW;
        tok.tail_hashed = tail_hashed;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(BodyExit::Eob)
    }

    /// Variant 3: Naive in-loop cold handler call (`&mut self` + `cold_handle_pal_coll` inside `'fast`)
    #[inline(never)]
    fn body_w5_pal_inline_call(
        &mut self,
        b: &mut Bits<'_>,
        tok: &mut TokState,
    ) -> Result<(), Err> {
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let mut o = WINDOW + tok.tail_len;
        ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
        let mut out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;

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

        let ended = if pos > in_end {
            false
        } else {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = self.lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end {
                    break false;
                }
                if o >= out_safe {
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                }
                let out = &mut tok.tail_buf[..out_safe + LIN_OUT_MARGIN];
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = self.lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = self.lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = l;
                        o += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = self.lit[(bb & LM) as usize];
                            refill!();
                            out[o] = l;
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
                        if e & PAL_COLL != 0 {
                            let sym = (e >> 16) as u8;
                            self.cold_handle_pal_coll(sym, o, tok);
                            o += 1;
                            out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                            if pos > in_end {
                                break false;
                            }
                            refill!();
                            e = self.lit[(bb & LM) as usize];
                            continue;
                        }
                        return Err("invalid literal/length code");
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *self.lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = self.lit[(bb & LM) as usize];
                        refill!();
                        out[o] = l;
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        if e & PAL_COLL != 0 {
                            let sym = (e >> 16) as u8;
                            self.cold_handle_pal_coll(sym, o, tok);
                            o += 1;
                            out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                            if pos > in_end {
                                break false;
                            }
                            refill!();
                            e = self.lit[(bb & LM) as usize];
                            continue;
                        }
                        return Err("invalid literal/length code");
                    }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                let mut d = self.dist[(bb & DM) as usize];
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
                    d = *self.dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                if !match_copy_u8_l2(out, o, dst, len) {
                    copy_match_u8_base(out, o, len, dst);
                }
                o += len;
                if pos > in_end {
                    break false;
                }
                e = self.lit[(bb & LM) as usize];
                refill!();
                continue 'fast;
            }
        };
        bc &= 0xff;
        if !ended {
            // reuse scalar tail via exit
            tok.tail_len = o - WINDOW;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return self.body_w5_base::<false, false>(b, tok);
        }
        tok.tail_len = o - WINDOW;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(())
    }

    /// Variant 4: Clean `direct_1t::body_u8`-style slice loop (`&mut [u8]` slice, batched 3-lit,
    /// no Vec resize or CRC inside `'fast`), parameterized on `PAL_TRAP`!
    #[inline(never)]
    fn body_clean_slice<const PAL_TRAP: bool>(
        &self,
        b: &mut Bits<'_>,
        out_slice: &mut [u8],
        mut o: usize,
    ) -> Result<(usize, BodyExit), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(32);
        let out_end = out_slice.len().saturating_sub(LIN_OUT_MARGIN);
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

        let exit_opt: Option<BodyExit> = if pos > in_end || o > out_end {
            None
        } else {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end || o > out_end {
                    break None;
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
                        saved = bb;
                        consume!(e);
                        if (e as i32) < 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            if let Some(d3) =
                                out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<3>())
                            {
                                *d3 = [l0, l1, l2];
                            } else {
                                break None;
                            }
                            o += 3;
                            continue;
                        }
                        if let Some(d2) =
                            out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<2>())
                        {
                            *d2 = [l0, l1];
                        } else {
                            break None;
                        }
                        o += 2;
                    } else {
                        if let Some(slot) = out_slice.get_mut(o) {
                            *slot = l0;
                        } else {
                            break None;
                        }
                        o += 1;
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break Some(BodyExit::Eob);
                        }
                        if PAL_TRAP && (e & PAL_COLL != 0) {
                            break Some(BodyExit::PalColl((e >> 16) as u8));
                        }
                        return Err("invalid literal/length code");
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        if let Some(slot) = out_slice.get_mut(o) {
                            *slot = l;
                        } else {
                            break None;
                        }
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            break Some(BodyExit::Eob);
                        }
                        if PAL_TRAP && (e & PAL_COLL != 0) {
                            break Some(BodyExit::PalColl((e >> 16) as u8));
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
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                if !match_copy_u8_l2(out_slice, o, dst, len) {
                    break None;
                }
                o += len;
                continue 'fast;
            }
        };
        bc &= 0xff;
        if let Some(ex) = exit_opt {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((o, ex));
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
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out_slice[o] = (e >> 16) as u8;
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    break;
                }
                if PAL_TRAP && (e & PAL_COLL != 0) {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    return Ok((o, BodyExit::PalColl((e >> 16) as u8)));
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            copy_match_u8_base(out_slice, o, len, dst);
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((o, BodyExit::Eob))
    }
}

fn parse_gzip_header(raw: &[u8]) -> usize {
    assert!(raw.len() >= 18 && raw[0] == 0x1f && raw[1] == 0x8b && raw[2] == 8);
    let flg = raw[3];
    let mut p = 10usize;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([raw[p], raw[p + 1]]) as usize;
        p += 2 + xlen;
    }
    if flg & 8 != 0 {
        while raw[p] != 0 { p += 1; }
        p += 1;
    }
    if flg & 16 != 0 {
        while raw[p] != 0 { p += 1; }
        p += 1;
    }
    if flg & 2 != 0 {
        p += 2;
    }
    p
}

fn run_variant(variant: &str, padded: &[u8], body_start: usize, expected_len: usize) -> (usize, u32) {
    let mut dec = Decoder::new();
    let mut tok = TokState {
        tail_buf: vec![0u8; WINDOW + expected_len + STRIPE + LIN_OUT_MARGIN + 4096],
        tail_len: 0,
        tail_hashed: 0,
        tail_crc: crc32fast::Hasher::new(),
        coll_count: 0,
    };
    let mut b = Bits::at(padded, body_start);
    let mut o_slice = WINDOW;
    loop {
        let last = b.take(1).unwrap() == 1;
        let t = b.take(2).unwrap();
        if t == 0 {
            b.align();
            let len = b.take(16).unwrap() as usize;
            let _nlen = b.take(16).unwrap();
            let start = (b.bitpos() / 8) as usize;
            let src = &padded[start..start + len];
            let dst = if variant.starts_with("clean_") { o_slice } else { WINDOW + tok.tail_len };
            tok.tail_buf[dst..dst + len].copy_from_slice(src);
            if variant.starts_with("clean_") {
                o_slice += len;
            } else {
                tok.tail_len += len;
            }
            b.pos = start + len;
            b.bb = 0;
            b.bc = 0;
        } else {
            dec.tables_opt(&mut b, t).unwrap();
            match variant {
                "w5_crc_base" => dec.body_w5_base::<true, false>(&mut b, &mut tok).unwrap(),
                "w5_crc_pal_exit" => {
                    let ex = dec.body_w5_pal_exit::<true, false>(&mut b, &mut tok).unwrap();
                    if let BodyExit::PalColl(sym) = ex {
                        dec.cold_handle_pal_coll(sym, WINDOW + tok.tail_len, &mut tok);
                    }
                }
                "w5_nocrc_base" => dec.body_w5_base::<false, false>(&mut b, &mut tok).unwrap(),
                "w5_nocrc_l983_base" => dec.body_w5_base::<false, true>(&mut b, &mut tok).unwrap(),
                "w5_nocrc_pal_exit" => {
                    let ex = dec.body_w5_pal_exit::<false, false>(&mut b, &mut tok).unwrap();
                    if let BodyExit::PalColl(sym) = ex {
                        dec.cold_handle_pal_coll(sym, WINDOW + tok.tail_len, &mut tok);
                    }
                }
                "w5_nocrc_pal_inline" => {
                    dec.body_w5_pal_inline_call(&mut b, &mut tok).unwrap();
                }
                "clean_slice_base" => {
                    let (no, _) = dec.body_clean_slice::<false>(&mut b, &mut tok.tail_buf, o_slice).unwrap();
                    o_slice = no;
                }
                "clean_slice_pal_exit" => {
                    let (no, ex) = dec.body_clean_slice::<true>(&mut b, &mut tok.tail_buf, o_slice).unwrap();
                    o_slice = no;
                    if let BodyExit::PalColl(sym) = ex {
                        dec.cold_handle_pal_coll(sym, o_slice, &mut tok);
                    }
                }
                other => panic!("unknown variant: {other}"),
            }
        }
        if last {
            break;
        }
    }
    let out_len = if variant.starts_with("clean_") { o_slice - WINDOW } else { tok.tail_len };
    let crc = if variant.starts_with("w5_crc_") {
        if tok.tail_hashed < tok.tail_len {
            tok.tail_crc.update(&tok.tail_buf[WINDOW + tok.tail_hashed..WINDOW + tok.tail_len]);
        }
        tok.tail_crc.finalize()
    } else {
        // lightweight checksum to prevent DCE without polluting CRC measurement
        let mut s = 0u32;
        for chunk in tok.tail_buf[WINDOW..WINDOW + out_len].chunks(4096) {
            s = s.wrapping_add(chunk[0] as u32);
        }
        s
    };
    (out_len, crc)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: probe1_pal_coll <variant|bench> <gz_path> [rounds]");
        std::process::exit(2);
    }
    let mode = &args[1];
    let path = &args[2];
    let raw = fs::read(path).expect("read gz");
    let expected_len = u32::from_le_bytes(raw[raw.len() - 4..].try_into().unwrap()) as usize;
    let body_start = parse_gzip_header(&raw);
    let mut padded = Vec::with_capacity(raw.len() + 64);
    padded.extend_from_slice(&raw);
    padded.resize(raw.len() + 64, 0);

    if mode == "noop" {
        black_box(&padded);
        println!("noop len={expected_len}");
        return;
    }
    if mode == "bench" {
        let rounds: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(15);
        let variants = [
            "w5_crc_base",
            "w5_crc_pal_exit",
            "w5_nocrc_base",
            "w5_nocrc_l983_base",
            "w5_nocrc_pal_exit",
            "w5_nocrc_pal_inline",
            "clean_slice_base",
            "clean_slice_pal_exit",
        ];
        for v in variants {
            let mut times = Vec::with_capacity(rounds);
            let mut last_out = (0, 0);
            for _ in 0..rounds {
                let t0 = Instant::now();
                last_out = run_variant(v, &padded, body_start, expected_len);
                times.push(t0.elapsed().as_secs_f64());
            }
            times.sort_by(|a, b| a.total_cmp(b));
            let med = times[rounds / 2];
            println!(
                "{v:<22} len={} crc={:#010x} med_ms={:.3} gbs={:.3}",
                last_out.0,
                last_out.1,
                med * 1e3,
                (last_out.0 as f64) / (med * 1e9)
            );
        }
        return;
    }

    let (len, crc) = run_variant(mode, &padded, body_start, expected_len);
    assert_eq!(len, expected_len);
    println!("{mode} len={len} crc={crc:#010x}");
}
