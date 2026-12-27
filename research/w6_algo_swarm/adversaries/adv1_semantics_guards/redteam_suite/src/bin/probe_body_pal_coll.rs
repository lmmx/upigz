#![forbid(unsafe_code)]
//! Isolated Cachegrind & disassembly micro-probe measuring the EXACT hot-loop cost
//! (Ir, Bcm, stack spills) of adding `PAL_COLL = 1 << 12` to W5's exact `body_direct_u8`
//! (all 4 EXC sites: fast root, fast sub, slow root, slow sub) on real calibration
//! `cg_wd-16.json.gz` Chunk 1!
//! Strictly calibration-only; zero validation leakage.

use std::env;
use std::fs;
use std::hint::black_box;

const WINDOW: usize = 32_768;
const LIN_OUT_MARGIN: usize = 322;
const COPY_WIN_U8: usize = 288;
const STRIPE: usize = 65_536;

const LB: u32 = 11;
const DB: u32 = 8;
const LIT_ENOUGH: usize = 2342;
const DIST_ENOUGH: usize = 402;

const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
const PAL_COLL: u32 = 1 << 12;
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
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

type Err = &'static str;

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

fn build_opt_inline<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    let mut min_len = 16usize;
    let mut first_nz_sym = 0usize;
    let mut nz = 0u32;
    for (sym, &l) in lens.iter().enumerate() {
        let lu = l as usize;
        if lu >= 16 { return Err("bad code length"); }
        count[lu] += 1;
        if lu != 0 {
            if nz == 0 { first_nz_sym = sym; }
            nz += 1;
            max_len = max_len.max(lu);
            min_len = min_len.min(lu);
        }
    }
    count[0] = 0;
    let main = 1usize << bits;
    if nz == 0 {
        table[..main].fill(INVALID);
        return Ok(());
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 { return Err("over-subscribed"); }
    }
    if left != 0 {
        if nz == 1 && count[1] == 1 {
            table[..main].fill(INVALID);
            let e = entry(first_nz_sym, 1);
            let mut i = 0;
            while i < main { table[i] = e; i += 2; }
            return Ok(());
        }
        return Err("incomplete");
    }
    let mut offs = [0u16; 16];
    let mut sum = 0u16;
    for l in min_len..=max_len { offs[l] = sum; sum += count[l]; }
    let mut sorted = [0u16; 288];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let idx = offs[l as usize] as usize;
            sorted[idx] = sym as u16;
            offs[l as usize] += 1;
        }
    }
    let mut len = min_len;
    let mut cw = 0usize;
    let mut i = 0usize;
    if min_len as u32 <= bits {
        let mut cur_end = 1usize << len;
        let main_max = max_len.min(bits as usize);
        while len <= main_max {
            for _ in 0..count[len] {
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
            if len as u32 > bits { break; }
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
        while cnt[len] == 0 { len += 1; cur_end_l <<= 1; }
        let p = cw & (main - 1);
        if p != prefix {
            prefix = p;
            sub_start = next_sub;
            sub_bits = len as u32 - bits;
            let mut used = cnt[len] as u32;
            while used < (1 << sub_bits) {
                sub_bits += 1;
                used = (used << 1) + cnt[(bits + sub_bits) as usize] as u32;
            }
            next_sub = sub_start + (1 << sub_bits);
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
        if cw == cur_end_l - 1 { return Ok(()); }
        let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
        cw &= bit - 1;
        cw |= bit;
    }
}

#[inline(never)]
fn copy_overlap_u8_l2(hist: &[u8], s: usize, dist: usize, dest: &mut [u8; COPY_WIN_U8], len: usize) {
    if dist == 1 {
        let pat = [hist[s]; 32];
        let mut off = 0usize;
        while off < len {
            if let Some(d) = dest.get_mut(off..).and_then(|x| x.first_chunk_mut::<32>()) { *d = pat; }
            off += 32;
        }
        return;
    }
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

#[inline(always)]
fn match_copy_u8_l2(out: &mut [u8], o: usize, dst: usize, len: usize) -> bool {
    let s = o - dst;
    let Some((hist, tail)) = out.split_at_mut_checked(o) else { return false; };
    let Some(dest) = tail.first_chunk_mut::<COPY_WIN_U8>() else { return false; };
    if dst >= 32 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 32 {
            if dst >= len {
                let (s_chunks, _) = hist[s + 32..s + len].as_chunks::<32>();
                let (d_chunks, _) = dest[32..len].as_chunks_mut::<32>();
                for (dc, sc) in d_chunks.iter_mut().zip(s_chunks.iter()) { *dc = *sc; }
                if (len - 32) & 31 != 0 {
                    let sc: &[u8; 32] = hist[s + len - 32..s + len].try_into().unwrap();
                    let dc: &mut [u8; 32] = (&mut dest[len - 32..len]).try_into().unwrap();
                    *dc = *sc;
                }
            } else {
                copy_overlap_u8_l2(hist, s, dst, dest, len);
            }
        }
    } else if dst >= 8 {
        if dst >= len {
            if len <= 8 {
                let sc: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                dest[..8].copy_from_slice(sc);
            } else if len <= 16 {
                let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                let s1: &[u8; 8] = hist[s + len - 8..s + len].try_into().unwrap();
                dest[..8].copy_from_slice(s0);
                dest[len - 8..len].copy_from_slice(s1);
            } else {
                let s0: &[u8; 16] = hist[s..s + 16].try_into().unwrap();
                let s1: &[u8; 16] = hist[s + len - 16..s + len].try_into().unwrap();
                dest[..16].copy_from_slice(s0);
                dest[len - 16..len].copy_from_slice(s1);
            }
        } else {
            copy_overlap_u8_l2(hist, s, dst, dest, len);
        }
    } else {
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
    true
}

#[inline(always)]
fn copy_match_u8_base(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len { out.copy_within(s..s + len, o); }
    else { for i in 0..len { out[o + i] = out[s + i]; } }
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Self {
        let pos = (bitpos / 8) as usize;
        let rem = (bitpos % 8) as u32;
        let mut b = Self { inp, pos, bb: 0, bc: 0 };
        b.refill();
        if rem > 0 { b.bb >>= rem; b.bc -= rem; }
        b
    }
    #[inline(always)] fn bitpos(&self) -> u64 { self.pos as u64 * 8 - self.bc as u64 }
    #[inline(always)] fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.inp.len() {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1; self.bc += 8;
        }
    }
    #[inline(always)] fn take(&mut self, n: u32) -> u64 {
        if self.bc < n { self.refill(); }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n; self.bc -= n; v
    }
    #[inline(always)] fn align(&mut self) {
        let drop = self.bc & 7; self.bb >>= drop; self.bc -= drop;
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
    if x == 0 { 0 } else { ((saved >> l) & ((1u64 << x) - 1)) as usize }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BodyExit {
    Eob,
    Collision(u8),
}

struct Dec {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Dec {
    fn new() -> Self { Self { lit: [INVALID; LIT_ENOUGH], dist: [INVALID; DIST_ENOUGH] } }
    fn load_tables(&mut self, b: &mut Bits<'_>, t: u64, is_pal: Option<&[bool; 256]>) -> Result<(), Err> {
        let make_lit = |sym: usize, l: u32| -> u32 {
            let e = lit_entry(sym, l);
            if let Some(pal) = is_pal {
                if sym < 256 && pal[sym] {
                    return (e & !LIT) | EXC | PAL_COLL;
                }
            }
            e
        };
        if t == 1 {
            let mut l = [0u8; 288];
            l[..144].fill(8); l[144..256].fill(9); l[256..280].fill(7); l[280..].fill(8);
            build_opt_inline(&mut self.lit, &l, LB, make_lit)?;
            build_opt_inline(&mut self.dist, &[5u8; 32], DB, dist_entry)?;
        } else {
            let hlit = b.take(5) as usize + 257;
            let hdist = b.take(5) as usize + 1;
            let hclen = b.take(4) as usize + 4;
            let mut pl = [0u8; 19];
            for i in 0..hclen { pl[CL_ORDER[i]] = b.take(3) as u8; }
            let mut pt = [INVALID; 128];
            build_opt_inline(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
            let total = hlit + hdist;
            let mut l = [0u8; 316];
            let mut i = 0;
            while i < total {
                b.refill();
                let e = pt[(b.bb & 127) as usize];
                let cl = e & 0xff;
                b.bb >>= cl; b.bc -= cl;
                let sym = (e >> 16) as usize;
                if sym < 16 { l[i] = sym as u8; i += 1; }
                else {
                    let (val, rep) = match sym {
                        16 => (l[i - 1], 3 + b.take(2) as usize),
                        17 => (0, 3 + b.take(3) as usize),
                        _ => (0, 11 + b.take(7) as usize),
                    };
                    l[i..i + rep].fill(val); i += rep;
                }
            }
            build_opt_inline(&mut self.lit, &l[..hlit], LB, make_lit)?;
            build_opt_inline(&mut self.dist, &l[hlit..total], DB, dist_entry)?;
        }
        Ok(())
    }

    /// Exact W5 `body_direct_u8` parameterized ONLY by `const PAL_TRAP: bool`!
    /// When `PAL_TRAP == false`, byte-identical control flow to W5 `body_direct_u8::<L2=true, L983_FIX=true, C0_GUARD=false>`.
    /// When `PAL_TRAP == true`, handles `PAL_COLL` in ALL 4 cold EXC sites (fast root, fast sub, slow root, slow sub).
    #[inline(never)]
    fn body_direct_u8<const PAL_TRAP: bool>(
        &self,
        b: &mut Bits<'_>,
        out_buf: &mut Vec<u8>,
        tail_len: &mut usize,
    ) -> Result<BodyExit, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let mut o = WINDOW + *tail_len;
        if out_buf.len() < o + STRIPE + LIN_OUT_MARGIN {
            out_buf.resize(o + STRIPE + LIN_OUT_MARGIN, 0);
        }
        let mut out_safe = out_buf.len() - LIN_OUT_MARGIN;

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

        let fast_exit: Option<BodyExit> = if pos > in_end {
            None
        } else {
            if (bc & 0xff) < 56 { refill!(); }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end { break None; }
                if o >= out_safe {
                    let next = (out_buf.len() * 2).max(o + STRIPE + LIN_OUT_MARGIN);
                    out_buf.resize(next, 0);
                    out_safe = out_buf.len() - LIN_OUT_MARGIN;
                }
                let out = &mut out_buf[..out_safe + LIN_OUT_MARGIN];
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
                        if PAL_TRAP && (e & PAL_COLL != 0) {
                            break Some(BodyExit::Collision((e >> 16) as u8));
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
                        if PAL_TRAP && (e & PAL_COLL != 0) {
                            break Some(BodyExit::Collision((e >> 16) as u8));
                        }
                        return Err("invalid literal/length code");
                    }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                refill!();
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 { return Err("invalid distance code"); }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 { return Err("invalid distance code"); }
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o { return Err("distance too far back"); }
                if !match_copy_u8_l2(out, o, dst, len) {
                    copy_match_u8_base(out, o, len, dst);
                }
                o += len;
                if pos > in_end { break None; }
                refill!();
                e = lit[(bb & LM) as usize];
                continue 'fast;
            }
        };

        bc &= 0xff;
        let exit = if let Some(ex) = fast_exit {
            ex
        } else {
            loop {
                if o >= out_safe {
                    let next = (out_buf.len() * 2).max(o + STRIPE + LIN_OUT_MARGIN);
                    out_buf.resize(next, 0);
                    out_safe = out_buf.len() - LIN_OUT_MARGIN;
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
                    out_buf[o] = (e >> 16) as u8;
                    o += 1;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        bb >>= e & 0x3f;
                        bc -= e & 0xff;
                        break BodyExit::Eob;
                    }
                    if PAL_TRAP && (e & PAL_COLL != 0) {
                        bb >>= e & 0x3f;
                        bc -= e & 0xff;
                        break BodyExit::Collision((e >> 16) as u8);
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
                if d & EXC != 0 { return Err("invalid distance code"); }
                let saved = bb;
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let dst = (d >> 16) as usize + extra(saved, d);
                if dst == 0 || dst > o { return Err("distance too far back"); }
                copy_match_u8_base(out_buf, o, len, dst);
                o += len;
            }
        };
        *tail_len = o - WINDOW;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(exit)
    }
}

fn find_chunk1_wd16(data: &[u8]) -> (u64, u64, [u8; WINDOW], Vec<u8>) {
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 { pos += 2 + u16::from_le_bytes([data[pos], data[pos + 1]]) as usize; }
    if flg & 8 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 16 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 2 != 0 { pos += 2; }
    let mut padded = data.to_vec();
    padded.extend_from_slice(&[0u8; 64]);
    let mut b = Bits::at(&padded, (pos * 8) as u64);
    let mut dec = Dec::new();
    let mut out = vec![0u8; WINDOW + 18 * 1024 * 1024];
    let mut tail_len = 0usize;
    let target1 = (pos * 8 + 1024 * 1024 * 8) as u64;
    let mut s1 = None;
    let mut s2 = None;
    let mut r1 = 0usize;
    let mut r2 = 0usize;
    loop {
        let bp = b.bitpos();
        if s1.is_none() && bp >= target1 { s1 = Some(bp); r1 = tail_len; }
        else if let Some(st1) = s1 {
            if s2.is_none() && bp >= st1 + (1024 * 1024 * 8) as u64 { s2 = Some(bp); r2 = tail_len; break; }
        }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize; let _ = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            out[WINDOW + tail_len..WINDOW + tail_len + len].copy_from_slice(&padded[st..st + len]);
            tail_len += len; b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            dec.load_tables(&mut b, t, None).unwrap();
            let ex = dec.body_direct_u8::<false>(&mut b, &mut out, &mut tail_len).unwrap();
            assert_eq!(ex, BodyExit::Eob);
        }
        if last { if s1.is_some() && s2.is_none() { s2 = Some(b.bitpos()); r2 = tail_len; } break; }
    }
    let mut win = [0u8; WINDOW];
    win.copy_from_slice(&out[WINDOW + r1 - WINDOW..WINDOW + r1]);
    (s1.unwrap(), s2.unwrap(), win, out[WINDOW + r1..WINDOW + r2].to_vec())
}

fn run_chunk<const PAL_TRAP: bool>(padded: &[u8], s1: u64, s2: u64, win: &[u8; WINDOW], out: &mut Vec<u8>) -> usize {
    out[..WINDOW].copy_from_slice(win);
    let mut tail_len = 0usize;
    let mut b = Bits::at(padded, s1);
    let mut dec = Dec::new();
    let mut is_pal = [false; 256];
    for c in 0x80..0xC0 { is_pal[c] = true; } // 64 high-bit palette traps active (0 collisions on ASCII wd-16)
    loop {
        if b.bitpos() >= s2 { break; }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize; let _ = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            out[WINDOW + tail_len..WINDOW + tail_len + len].copy_from_slice(&padded[st..st + len]);
            tail_len += len; b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            dec.load_tables(&mut b, t, if PAL_TRAP { Some(&is_pal) } else { None }).unwrap();
            let ex = dec.body_direct_u8::<PAL_TRAP>(&mut b, out, &mut tail_len).unwrap();
            assert_eq!(ex, BodyExit::Eob);
        }
        if last { break; }
    }
    tail_len
}

fn main() {
    let mode = env::args().nth(1).unwrap_or_else(|| "verify".to_string());
    let data = fs::read("/home/antigravity/upigz-perf-corpora/cg_wd-16.json.gz").expect("read calibration cg_wd-16");
    let (s1, s2, win, expected) = find_chunk1_wd16(&data);
    let mut padded = data;
    padded.extend_from_slice(&[0u8; 64]);
    let mut out = vec![0u8; WINDOW + expected.len() + STRIPE + LIN_OUT_MARGIN];
    match mode.as_str() {
        "noop" => { black_box(&out); black_box(&padded); }
        "base" => {
            let n = run_chunk::<false>(&padded, s1, s2, &win, &mut out);
            assert_eq!(n, expected.len());
            black_box(&out[WINDOW..WINDOW + n]);
        }
        "pal_trap" => {
            let n = run_chunk::<true>(&padded, s1, s2, &win, &mut out);
            assert_eq!(n, expected.len());
            black_box(&out[WINDOW..WINDOW + n]);
        }
        _ => {
            let n0 = run_chunk::<false>(&padded, s1, s2, &win, &mut out);
            assert_eq!(&out[WINDOW..WINDOW + n0], expected.as_slice());
            let n1 = run_chunk::<true>(&padded, s1, s2, &win, &mut out);
            assert_eq!(&out[WINDOW..WINDOW + n1], expected.as_slice());
            println!("VERIFIED byte-exact on cg_wd-16 Chunk 1 ({} B) for both base and pal_trap!", n1);
        }
    }
}
