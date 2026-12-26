//! Item 2 (continued): Safe-build BCE for `m3_ctor` (tokens-only) and `replay_u8_fast`.
//!
//! Compares verbatim Wave 1 safe `body_tokens_only` / `replay_u8_fast` against
//! BCE-restructured safe variants (and `#[cfg(feature = "unchecked")]` diagnostic
//! references). Zero `unsafe` in default (safe) mode.

use crate::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH, SUB,
};

pub const WINDOW: usize = 32768;
pub const OUT_MARGIN: usize = 258 + 64;
const COPY_WIN: usize = 288; // ceil(258/32)*32 = 288 <= OUT_MARGIN - 2

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

#[cfg(not(feature = "unchecked"))]
macro_rules! rd8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}
#[cfg(feature = "unchecked")]
macro_rules! rd8 {
    ($s:expr, $i:expr) => {
        unsafe { ($s.as_ptr().add($i) as *const [u8; 8]).read_unaligned() }
    };
}

#[derive(Default, Clone)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    pub cmds: Vec<u32>,
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
}

impl TokenStream {
    pub fn clear(&mut self) {
        self.lits.clear();
        self.cmds.clear();
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
    }

    pub fn tok_bytes(&self) -> usize {
        self.lits.len() + self.cmds.len() * 4
    }
}

#[inline(always)]
fn flush_lits(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | n);
        lit_run -= n;
    }
    lit_run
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

pub struct M3Decoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for M3Decoder {
    fn default() -> Self {
        M3Decoder {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl M3Decoder {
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

    fn read_stored<'a>(&self, b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
        b.align();
        let inp = b.inp;
        let p = b.byte_pos();
        let h = inp.get(p..p + 4).ok_or("input overrun")?;
        let len = u16::from_le_bytes([h[0], h[1]]) as usize;
        if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
            return Err("stored length mismatch");
        }
        let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
        *b = Bits {
            inp,
            pos: p + 4 + len,
            bb: 0,
            bc: 0,
        };
        Ok(src)
    }

    /// Run Wave 1 control tokens-only constructor (`m3_ctor_old`).
    pub fn run_tokens_only_old(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        tok: &mut TokenStream,
        stop_bitpos: u64,
    ) -> Result<(), Err> {
        tok.clear();
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run = 0u32;
        let mut out_len = 0usize;
        let mut blocks = 0usize;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    lit_run = flush_lits(&mut tok.cmds, lit_run);
                    if lit_run > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | lit_run);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = bp;
                tok.finished = false;
                tok.blocks = blocks;
                return Ok(());
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                lit_run += src.len() as u32;
                out_len += src.len();
            } else {
                self.tables(&mut b, t)?;
                let (lr, ol) = self.body_tokens_only_old(&mut b, tok, lit_run, out_len)?;
                lit_run = lr;
                out_len = ol;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    lit_run = flush_lits(&mut tok.cmds, lit_run);
                    if lit_run > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | lit_run);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                tok.blocks = blocks;
                return Ok(());
            }
        }
    }

    /// Run BCE-restructured tokens-only constructor (`m3_ctor_bce`).
    pub fn run_tokens_only_bce(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        tok: &mut TokenStream,
        stop_bitpos: u64,
    ) -> Result<(), Err> {
        tok.clear();
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run = 0u32;
        let mut out_len = 0usize;
        let mut blocks = 0usize;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    lit_run = flush_lits(&mut tok.cmds, lit_run);
                    if lit_run > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | lit_run);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = bp;
                tok.finished = false;
                tok.blocks = blocks;
                return Ok(());
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                lit_run += src.len() as u32;
                out_len += src.len();
            } else {
                self.tables(&mut b, t)?;
                let (lr, ol) = self.body_tokens_only_bce(&mut b, tok, lit_run, out_len)?;
                lit_run = lr;
                out_len = ol;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    lit_run = flush_lits(&mut tok.cmds, lit_run);
                    if lit_run > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | lit_run);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                tok.blocks = blocks;
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_tokens_only_old(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        mut lit_run: u32,
        mut out_len: usize,
    ) -> Result<(u32, usize), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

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
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lits.push(l);
                lit_run += 1;
                out_len += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        lit_run += 1;
                        out_len += 1;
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    return Err("invalid literal/length code");
                }
            }
            let len = (e >> 16) as usize + extra_fast(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    return Err("invalid distance code");
                }
                if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                consume!(DB);
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst == 0 || dst > out_len + WINDOW {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            out_len += len;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, out_len));
        }
        self.body_tokens_only_slow(b, pos, bb, bc, lits, cmds, lit_run, out_len)
    }

    #[inline(never)]
    fn body_tokens_only_bce(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        mut lit_run: u32,
        mut out_len: usize,
    ) -> Result<(u32, usize), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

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
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lits.push(l);
                lit_run += 1;
                out_len += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        lit_run += 1;
                        out_len += 1;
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
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                #[cfg(feature = "unchecked")]
                {
                    e = unsafe { *lit.get_unchecked(sub_idx) };
                }
                #[cfg(not(feature = "unchecked"))]
                {
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                }
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    lits.push(l);
                    lit_run += 1;
                    out_len += 1;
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
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                #[cfg(feature = "unchecked")]
                {
                    d = unsafe { *dist.get_unchecked(sub_idx) };
                }
                #[cfg(not(feature = "unchecked"))]
                {
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                }
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst == 0 || dst > out_len + WINDOW {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            out_len += len;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, out_len));
        }
        self.body_tokens_only_slow(b, pos, bb, bc, lits, cmds, lit_run, out_len)
    }

    #[allow(clippy::too_many_arguments)]
    fn body_tokens_only_slow(
        &self,
        b: &mut Bits<'_>,
        mut pos: usize,
        mut bb: u64,
        mut bc: u32,
        lits: &mut Vec<u8>,
        cmds: &mut Vec<u32>,
        mut lit_run: u32,
        mut out_len: usize,
    ) -> Result<(u32, usize), Err> {
        let lit = &self.lit;
        let dist = &self.dist;
        let inp = b.inp;
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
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
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                lits.push((e >> 16) as u8);
                lit_run += 1;
                out_len += 1;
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
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst == 0 || dst > out_len + WINDOW {
                return Err("distance too far back");
            }
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            out_len += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lit_run, out_len))
    }
}

#[inline(always)]
fn copy_match_u8_scalar(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let mut s = o - dist;
    let mut t = o;
    let end = o + len;
    if dist >= len {
        out.copy_within(s..s + len, t);
    } else if dist == 1 {
        let v = out[s];
        out[t..end].fill(v);
    } else {
        while t < end {
            out[t] = out[s];
            s += 1;
            t += 1;
        }
    }
}

/// Control `replay_u8_fast` (reproduced verbatim from Wave 1 `token_summary`).
#[inline(never)]
pub fn replay_u8_fast_old(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<(), Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let out_safe = out.len().saturating_sub(OUT_MARGIN);

    macro_rules! w5_u8 {
        ($s:expr, $t:expr) => {{
            let v: [u8; 8] = out[$s..$s + 8].try_into().unwrap();
            out[$t..$t + 8].copy_from_slice(&v);
            let v: [u8; 8] = out[$s + 8..$s + 16].try_into().unwrap();
            out[$t + 8..$t + 16].copy_from_slice(&v);
            let v: [u8; 8] = out[$s + 16..$s + 24].try_into().unwrap();
            out[$t + 16..$t + 24].copy_from_slice(&v);
            let v: [u8; 8] = out[$s + 24..$s + 32].try_into().unwrap();
            out[$t + 24..$t + 32].copy_from_slice(&v);
            let v: [u8; 8] = out[$s + 32..$s + 40].try_into().unwrap();
            out[$t + 32..$t + 40].copy_from_slice(&v);
            $s += 40;
            $t += 40;
        }};
    }

    let mut ci = 0usize;
    let cmds = &tok.cmds;
    while ci < cmds.len() {
        let cmd = cmds[ci];
        if out.len() <= OUT_MARGIN || o > out_safe || lp + 8 > lits_len {
            break;
        }
        ci += 1;
        if cmd < LIT_ONLY_TAG {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run <= 8 {
                let lw: [u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                out[o..o + 8].copy_from_slice(&lw);
            } else {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                if o + lit_run > out_safe {
                    lp += lit_run;
                    o += lit_run;
                    if dist > o {
                        return Err("distance too far back");
                    }
                    copy_match_u8_scalar(out, o, len, dist);
                    o += len;
                    continue;
                }
            }
            lp += lit_run;
            o += lit_run;
            if dist > o {
                return Err("distance too far back");
            }
            let end = o + len;
            let mut s = o - dist;
            let mut t = o;
            if dist >= 8 {
                w5_u8!(s, t);
                while t < end {
                    w5_u8!(s, t);
                }
            } else if dist == 1 {
                let v = [out[s]; 8];
                out[t..t + 8].copy_from_slice(&v);
                out[t + 8..t + 16].copy_from_slice(&v);
                out[t + 16..t + 24].copy_from_slice(&v);
                out[t + 24..t + 32].copy_from_slice(&v);
                t += 32;
                while t < end {
                    out[t..t + 8].copy_from_slice(&v);
                    t += 8;
                }
            } else {
                while t < end {
                    out[t] = out[s];
                    s += 1;
                    t += 1;
                }
            }
            o = end;
        } else {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        }
    }
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if o + n > out.len() || lp + n > lits_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if o + lit_run > out.len() || lp + lit_run > lits_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o || o + len > out.len() {
                return Err("distance too far back");
            }
            copy_match_u8_scalar(out, o, len, dist);
            o += len;
        }
    }
    if lp != lits_len || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(())
}

/// BCE-restructured safe `replay_u8_fast` using `limit <= OUT_MARGIN` guard,
/// `split_at_mut(o)`, fixed `[u8; COPY_WIN]` (288), 32-byte AVX2 copies, and `len.min(258)`.
#[inline(never)]
pub fn replay_u8_fast_bce(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<(), Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let cmds = &tok.cmds;
    let mut ci = 0usize;

    if out.len() > OUT_MARGIN && lits_len >= 8 {
        let out_safe = out.len() - OUT_MARGIN;
        let lits_safe = lits_len - 8;
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 {
                    let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                    *dw = *lw;
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits_len {
                        // Drop to exact tail starting from this command.
                        ci -= 1;
                        break;
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                }
                lp += lit_run;
                o += lit_run;
                if dist > o {
                    return Err("distance too far back");
                }
                let s = o - dist;
                let (hist, tail) = out.split_at_mut(o);
                let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                else {
                    // Fallback exact copy inside safe region.
                    copy_match_u8_scalar(out, o, len, dist);
                    o += len;
                    continue;
                };
                if dist >= 32 {
                    let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                    let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                    *d0 = *s0;
                    if len > 32 {
                        let rounded = (len + 31) & !31;
                        if dist >= rounded {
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
                                if filled + 32 <= dist {
                                    let sa: &[u8; 32] = hist[s + filled..s + filled + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] = (&mut dest[filled..filled + 32]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dist {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 32] = l[filled - dist..filled - dist + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                    *da = *sa;
                                } else {
                                    let h_n = (dist - filled).min(step);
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
                } else if dist >= 8 {
                    let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                    let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                    *d0 = *s0;
                    let mut filled = 8usize;
                    while filled < len {
                        let step = 8.min(len - filled);
                        if filled + 8 <= dist {
                            let sa: &[u8; 8] = hist[s + filled..s + filled + 8].try_into().unwrap();
                            let da: &mut [u8; 8] = (&mut dest[filled..filled + 8]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dist {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 8] = l[filled - dist..filled - dist + 8].try_into().unwrap();
                            let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let h_n = (dist - filled).min(step);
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
                } else if dist == 1 {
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
                    let d_init = dist.min(len);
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
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if o + n > out.len() || lp + n > lits_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
        }
    }

    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if o + n > out.len() || lp + n > lits_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if o + lit_run > out.len() || lp + lit_run > lits_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o || o + len > out.len() {
                return Err("distance too far back");
            }
            copy_match_u8_scalar(out, o, len, dist);
            o += len;
        }
    }
    if lp != lits_len || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(())
}
