//! M3: Split-lane token summary (Huffman-once + compact (lits, cmds) + direct u8 replay),
//! plus M1's 64 KiB u16 ring baseline and M3b's demand-driven backward Phi_k trace.

use crate::fast_bce::build_opt;
use crate::m1::fast::{
    dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH, SUB,
};

pub const WINDOW: usize = 32768;
const WIN_MASK: usize = WINDOW - 1;
const RING2: usize = 65536;
const RING2_MASK: usize = RING2 - 1;

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

const EMPTY_SLOT: u16 = 0xFFFF;

/// Split-lane compact token stream representing a DEFLATE chunk.
///
/// Encoding of each `u32` in `cmds`:
/// - `cmd >> 23 < 511`: emit `lit_run = cmd >> 23` literals from `lits`, then match
///   `len = ((cmd >> 15) & 0xFF) + 3` at distance `dist = (cmd & 0x7FFF) + 1`.
/// - `cmd >> 23 == 511`: emit `lit_run = cmd & 0x7FFFFF` literals from `lits` (no match).
#[derive(Default)]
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

/// Exact 64 KiB `u16` ring (32,768 entries) holding the current sliding window of symbols.
/// Values `0..=255` are concrete bytes; `256 + i` is marker `i` of the initial 32 KiB window.
pub struct Ring64k {
    buf: Box<[u16; WINDOW]>,
    pos: usize,
}

impl Default for Ring64k {
    fn default() -> Self {
        Self {
            buf: Box::new([0u16; WINDOW]),
            pos: 0,
        }
    }
}

impl Ring64k {
    pub fn reset(&mut self) {
        for (i, v) in self.buf.iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.pos = 0;
    }

    #[inline(always)]
    pub fn push_lit(&mut self, b: u8) {
        self.buf[self.pos & WIN_MASK] = b as u16;
        self.pos += 1;
    }

    pub fn push_stored(&mut self, src: &[u8]) {
        if src.len() >= WINDOW {
            let tail = &src[src.len() - WINDOW..];
            let start = (self.pos + src.len() - WINDOW) & WIN_MASK;
            let first = WINDOW - start;
            for (d, &x) in self.buf[start..WINDOW].iter_mut().zip(&tail[..first]) {
                *d = x as u16;
            }
            for (d, &x) in self.buf[..WINDOW - first].iter_mut().zip(&tail[first..]) {
                *d = x as u16;
            }
        } else {
            let start = self.pos & WIN_MASK;
            let first = (WINDOW - start).min(src.len());
            for (d, &x) in self.buf[start..start + first].iter_mut().zip(&src[..first]) {
                *d = x as u16;
            }
            if first < src.len() {
                for (d, &x) in self.buf[..src.len() - first].iter_mut().zip(&src[first..]) {
                    *d = x as u16;
                }
            }
        }
        self.pos += src.len();
    }

    #[inline(always)]
    pub fn push_match(&mut self, len: usize, dist: usize) -> Result<(), Err> {
        if dist == 0 || dist > self.pos + WINDOW {
            return Err("distance too far back");
        }
        let t = self.pos & WIN_MASK;
        let s = (self.pos + WINDOW - dist) & WIN_MASK;
        let buf = &mut *self.buf;
        if dist >= 4 && dist <= WINDOW - 4 && t + len <= WINDOW && s + len <= WINDOW {
            let mut k = 0;
            while k + 4 <= len {
                let w = [buf[s + k], buf[s + k + 1], buf[s + k + 2], buf[s + k + 3]];
                buf[t + k] = w[0];
                buf[t + k + 1] = w[1];
                buf[t + k + 2] = w[2];
                buf[t + k + 3] = w[3];
                k += 4;
            }
            while k < len {
                buf[t + k] = buf[s + k];
                k += 1;
            }
        } else if dist == 1 {
            let v = buf[s];
            if t + len <= WINDOW {
                buf[t..t + len].fill(v);
            } else {
                let first = WINDOW - t;
                buf[t..WINDOW].fill(v);
                buf[..len - first].fill(v);
            }
        } else if dist != WINDOW {
            for k in 0..len {
                buf[(t + k) & WIN_MASK] = buf[(s + k) & WIN_MASK];
            }
        }
        self.pos += len;
        Ok(())
    }

    /// Output length decoded so far (relative to chunk start).
    pub fn len(&self) -> usize {
        self.pos
    }

    /// Extract the ordered final 32 KiB summary `Φ_k[0..WINDOW]`.
    pub fn finish(&self, phi: &mut [u16; WINDOW]) {
        let split = self.pos & WIN_MASK;
        let tail = WINDOW - split;
        phi[..tail].copy_from_slice(&self.buf[split..]);
        phi[tail..].copy_from_slice(&self.buf[..split]);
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

pub struct RingOut {
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
}

/// Shared Huffman table builder and libdeflate-style block decoders for M1, M3a, and M3b.
pub struct TokenDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for TokenDecoder {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl TokenDecoder {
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

    /// M1 pass 1: decode into a 64 KiB `u16` ring and emit final 32 KiB `Φ_k`.
    pub fn run_ring(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        ring: &mut Ring64k,
        phi: &mut [u16; WINDOW],
    ) -> Result<RingOut, Err> {
        ring.reset();
        let mut b = Bits::at(inp, bitpos)?;
        let mut blocks = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                ring.finish(phi);
                return Ok(RingOut {
                    out_len: ring.len(),
                    end_bitpos: bp,
                    finished: false,
                    blocks,
                });
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                ring.push_stored(src);
            } else {
                self.tables(&mut b, t)?;
                self.body_ring(&mut b, ring)?;
            }
            if last {
                b.align();
                ring.finish(phi);
                return Ok(RingOut {
                    out_len: ring.len(),
                    end_bitpos: b.bitpos(),
                    finished: true,
                    blocks,
                });
            }
        }
    }

    /// M3a pass 1: decode into compact split-lane `(lits, cmds)` AND simultaneous 64 KiB `u16` ring.
    pub fn run_tokens_fused(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut Ring64k,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        tok.clear();
        ring.reset();
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = ring.len();
                tok.end_bitpos = bp;
                tok.finished = false;
                ring.finish(phi);
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                ring.push_stored(src);
                lit_run = lit_run.saturating_add(src.len() as u32);
                // Keep lit_run bounded below u32 overflow across chained stored blocks.
                while lit_run > MAX_LIT_ONLY {
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    lit_run -= MAX_LIT_ONLY;
                }
            } else {
                self.tables(&mut b, t)?;
                lit_run = self.body_tokens_fused(&mut b, tok, ring, lit_run)?;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = ring.len();
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                ring.finish(phi);
                return Ok(());
            }
        }
    }

    /// M3b pass 1: decode into compact split-lane `(lits, cmds)` ONLY (zero `u16` ring).
    pub fn run_tokens_only(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
    ) -> Result<(), Err> {
        tok.clear();
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = 0;
        let mut out_len: usize = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                out_len += src.len();
                lit_run = lit_run.saturating_add(src.len() as u32);
                while lit_run > MAX_LIT_ONLY {
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    lit_run -= MAX_LIT_ONLY;
                }
            } else {
                self.tables(&mut b, t)?;
                let (lr, ol) = self.body_tokens_only(&mut b, tok, lit_run, out_len)?;
                lit_run = lr;
                out_len = ol;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = out_len;
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_ring(&self, b: &mut Bits<'_>, ring: &mut Ring64k) -> Result<(), Err> {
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
                ring.push_lit(l);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    ring.push_lit(l);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        ring.push_lit(l);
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
                    ring.push_lit(l);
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
            e = lit[(bb & LM) as usize];
            refill!();
            ring.push_match(len, dst)?;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(());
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                ring.push_lit((e >> 16) as u8);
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            ring.push_match(len, dst)?;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(())
    }

    #[inline(never)]
    fn body_tokens_fused(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut Ring64k,
        mut lit_run: u32,
    ) -> Result<u32, Err> {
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
                ring.push_lit(l);
                lit_run += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    ring.push_lit(l);
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        ring.push_lit(l);
                        lit_run += 1;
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
                    ring.push_lit(l);
                    lit_run += 1;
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
            e = lit[(bb & LM) as usize];
            refill!();
            ring.push_match(len, dst)?;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(lit_run);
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let l = (e >> 16) as u8;
                lits.push(l);
                ring.push_lit(l);
                lit_run += 1;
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            ring.push_match(len, dst)?;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(lit_run)
    }

    #[inline(never)]
    fn body_tokens_only(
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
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

/// Reusable scratch buffers for M3b's backward demand-driven `Φ_k` trace.
/// All occupied positions satisfy `pos ∈ [cur_out - 32768 - 258, cur_out)`, fitting in a
/// 65,536-slot ring with zero hash collisions and O(1) linked-list splicing.
pub struct DemandScratch {
    head: Box<[u16; RING2]>,
    tail: Box<[u16; RING2]>,
    next: Box<[u16; WINDOW]>,
    occ: Box<[u64; RING2 / 64]>,
}

impl Default for DemandScratch {
    fn default() -> Self {
        Self {
            head: Box::new([EMPTY_SLOT; RING2]),
            tail: Box::new([EMPTY_SLOT; RING2]),
            next: Box::new([EMPTY_SLOT; WINDOW]),
            occ: Box::new([0u64; RING2 / 64]),
        }
    }
}

pub struct DemandStats {
    pub cmds_total: usize,
    pub cmds_visited: usize,
    pub early_exit: bool,
}

#[inline(always)]
fn resolve_list(
    head: &mut [u16; RING2],
    next: &[u16; WINDOW],
    phi: &mut [u16; WINDOW],
    idx: usize,
    val: u16,
) -> usize {
    let mut s = head[idx];
    head[idx] = EMPTY_SLOT;
    let mut count = 0usize;
    while s != EMPTY_SLOT {
        phi[s as usize] = val;
        s = next[s as usize];
        count += 1;
    }
    count
}

#[inline(always)]
fn push_list(
    head: &mut [u16; RING2],
    tail: &mut [u16; RING2],
    next: &mut [u16; WINDOW],
    occ: &mut [u64; RING2 / 64],
    s_idx: usize,
    h: u16,
    t: u16,
) {
    let prev_h = head[s_idx];
    if prev_h == EMPTY_SLOT {
        head[s_idx] = h;
        tail[s_idx] = t;
        occ[s_idx >> 6] |= 1u64 << (s_idx & 63);
    } else {
        next[t as usize] = prev_h;
        head[s_idx] = h;
    }
}

#[inline(always)]
fn word_mask(lo: usize, hi: usize) -> u64 {
    // Mask bits [lo..=hi] within a 64-bit word (0 <= lo <= hi < 64).
    let bits = hi - lo + 1;
    if bits == 64 {
        u64::MAX
    } else {
        ((1u64 << bits) - 1) << lo
    }
}

/// M3b `Φ_k` constructor: demand-driven backward trace over `(tok.lits, tok.cmds)`.
/// Leaves `scratch.occ` and `scratch.head` completely clean upon return (even on early exit).
pub fn compute_phi_demand(
    tok: &TokenStream,
    phi: &mut [u16; WINDOW],
    sc: &mut DemandScratch,
) -> Result<DemandStats, Err> {
    let n = tok.out_len;
    let win_shift = WINDOW.saturating_sub(n);
    for slot in 0..win_shift {
        phi[slot] = (256 + n + slot) as u16;
    }
    let m = n.min(WINDOW);
    let mut remaining = m;
    for i in 0..m {
        let slot = (win_shift + i) as u16;
        let pos = WINDOW + (n - m) + i;
        let idx = pos & RING2_MASK;
        sc.head[idx] = slot;
        sc.tail[idx] = slot;
        sc.next[slot as usize] = EMPTY_SLOT;
        sc.occ[idx >> 6] |= 1u64 << (idx & 63);
    }

    let mut cur_out = WINDOW + n;
    let mut cur_lit = tok.lits.len();
    let cmds_total = tok.cmds.len();
    let mut cmds_visited = 0usize;
    let lits = &tok.lits;

    // Helper closure-style macro for resolving all set bits in [start, end).
    macro_rules! resolve_lits_range {
        ($start:expr, $end:expr) => {{
            let start = $start;
            let end = $end;
            let span = end - start;
            if span >= RING2 {
                for wi in 0..sc.occ.len() {
                    let mut word = sc.occ[wi];
                    if word == 0 {
                        continue;
                    }
                    sc.occ[wi] = 0;
                    let base = wi << 6;
                    while word != 0 {
                        let bit = word.trailing_zeros() as usize;
                        word &= word - 1;
                        let idx = base | bit;
                        let delta = (end - 1).wrapping_sub(idx) & RING2_MASK;
                        let pos = (end - 1) - delta;
                        let val = lits[cur_lit + (pos - start)] as u16;
                        remaining -= resolve_list(&mut sc.head, &sc.next, phi, idx, val);
                    }
                    if remaining == 0 {
                        break;
                    }
                }
            } else if span > 0 {
                let s_idx = start & RING2_MASK;
                let e_idx = (end - 1) & RING2_MASK;
                let w_start = s_idx >> 6;
                let w_end = e_idx >> 6;
                let lo0 = s_idx & 63;
                let hi_last = e_idx & 63;
                if w_start == w_end && s_idx <= e_idx {
                    let mask = word_mask(lo0, hi_last);
                    let mut hits = sc.occ[w_start] & mask;
                    if hits != 0 {
                        sc.occ[w_start] &= !hits;
                        let base = w_start << 6;
                        while hits != 0 {
                            let bit = hits.trailing_zeros() as usize;
                            hits &= hits - 1;
                            let idx = base | bit;
                            let delta = (end - 1).wrapping_sub(idx) & RING2_MASK;
                            let pos = (end - 1) - delta;
                            let val = lits[cur_lit + (pos - start)] as u16;
                            remaining -= resolve_list(&mut sc.head, &sc.next, phi, idx, val);
                        }
                    }
                } else {
                    let mut wi = w_start;
                    let mut first = true;
                    loop {
                        let lo = if first { lo0 } else { 0 };
                        let hi = if wi == w_end { hi_last } else { 63 };
                        first = false;
                        let mask = word_mask(lo, hi);
                        let mut hits = sc.occ[wi] & mask;
                        if hits != 0 {
                            sc.occ[wi] &= !hits;
                            let base = wi << 6;
                            while hits != 0 {
                                let bit = hits.trailing_zeros() as usize;
                                hits &= hits - 1;
                                let idx = base | bit;
                                let delta = (end - 1).wrapping_sub(idx) & RING2_MASK;
                                let pos = (end - 1) - delta;
                                let val = lits[cur_lit + (pos - start)] as u16;
                                remaining -= resolve_list(&mut sc.head, &sc.next, phi, idx, val);
                            }
                        }
                        if wi == w_end || remaining == 0 {
                            break;
                        }
                        wi = (wi + 1) & (sc.occ.len() - 1);
                    }
                }
            }
        }};
    }

    for &cmd in tok.cmds.iter().rev() {
        if remaining == 0 {
            break;
        }
        cmds_visited += 1;
        if cmd >= LIT_ONLY_TAG {
            let lit_len = (cmd & MAX_LIT_ONLY) as usize;
            let lit_start = cur_out - lit_len;
            cur_lit -= lit_len;
            resolve_lits_range!(lit_start, cur_out);
            cur_out = lit_start;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            let match_end = cur_out;
            let match_start = match_end - len;
            if dist > match_start {
                return Err("distance too far back");
            }

            // Phase A: map any demanded positions inside [match_start, match_end) backward.
            let s_idx = match_start & RING2_MASK;
            let e_idx = (match_end - 1) & RING2_MASK;
            let w_start = s_idx >> 6;
            let w_end = e_idx >> 6;
            let lo0 = s_idx & 63;
            let hi_last = e_idx & 63;

            let mut wi = w_start;
            let mut first = true;
            loop {
                let lo = if first { lo0 } else { 0 };
                let hi = if wi == w_end { hi_last } else { 63 };
                first = false;
                let mask = word_mask(lo, hi);
                let mut hits = sc.occ[wi] & mask;
                if hits != 0 {
                    sc.occ[wi] &= !hits;
                    let base = wi << 6;
                    while hits != 0 {
                        let bit = hits.trailing_zeros() as usize;
                        hits &= hits - 1;
                        let idx = base | bit;
                        let delta = (match_end - 1).wrapping_sub(idx) & RING2_MASK;
                        let pos = (match_end - 1) - delta;
                        let src = if dist >= len {
                            pos - dist
                        } else if dist == 1 {
                            match_start - 1
                        } else {
                            match_start - dist + ((pos - match_start) % dist)
                        };
                        if src < WINDOW {
                            remaining -= resolve_list(
                                &mut sc.head,
                                &sc.next,
                                phi,
                                idx,
                                (256 + src) as u16,
                            );
                        } else {
                            let h = sc.head[idx];
                            let t = sc.tail[idx];
                            sc.head[idx] = EMPTY_SLOT;
                            push_list(
                                &mut sc.head,
                                &mut sc.tail,
                                &mut sc.next,
                                &mut sc.occ,
                                src & RING2_MASK,
                                h,
                                t,
                            );
                        }
                    }
                }
                if wi == w_end {
                    break;
                }
                wi = (wi + 1) & (sc.occ.len() - 1);
            }

            // Phase B: resolve any demanded positions inside preceding literal run.
            if lit_run > 0 && remaining > 0 {
                let lit_start = match_start - lit_run;
                cur_lit -= lit_run;
                resolve_lits_range!(lit_start, match_start);
                cur_out = lit_start;
            } else {
                cur_lit -= lit_run;
                cur_out = match_start;
            }
        }
    }

    let early_exit = remaining == 0 && cmds_visited < cmds_total;
    if remaining != 0 {
        return Err("demand trace left unresolved slots");
    }
    Ok(DemandStats {
        cmds_total,
        cmds_visited,
        early_exit,
    })
}

/// Copy a match `(len, dist)` inside `out` starting at offset `o`.
/// Handles overlapping LZ77 copies (`dist = 1..12`, including `len = 258`) identically to `resolveLZ77`.
#[inline(always)]
fn copy_match_u8(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= 8 {
        let mut k = 0;
        while k + 8 <= len {
            let w: [u8; 8] = out[s + k..s + k + 8].try_into().unwrap();
            out[o + k..o + k + 8].copy_from_slice(&w);
            k += 8;
        }
        while k < len {
            out[o + k] = out[s + k];
            k += 1;
        }
    } else if dist == 1 {
        let v = out[s];
        out[o..o + len].fill(v);
    } else {
        for k in 0..len {
            out[o + k] = out[s + k];
        }
    }
}

/// Replay split-lane tokens directly into `out` (`out[..WINDOW]` must hold the known window `W`).
/// Writes chunk bytes into `out[WINDOW..WINDOW + tok.out_len]`.
pub fn replay_u8(tok: &TokenStream, window: &[u8; WINDOW], out: &mut [u8]) -> Result<(), Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    for &cmd in &tok.cmds {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o {
                return Err("distance too far back");
            }
            copy_match_u8(out, o, len, dist);
            o += len;
        }
    }
    if lp != lits.len() || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(())
}

/// Replay tokens to `out`, then compute CRC-32 over the chunk in a separate trailing pass.
pub fn replay_u8_crc_trail(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<u32, Err> {
    replay_u8(tok, window, out)?;
    let mut h = crc32fast::Hasher::new();
    h.update(&out[WINDOW..WINDOW + tok.out_len]);
    Ok(h.finalize())
}

/// Replay tokens to `out`, hashing completed 64 KiB stripes while they are still cache-hot.
pub fn replay_u8_crc_stripe(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    const STRIPE: usize = 65536;
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut hashed = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let mut h = crc32fast::Hasher::new();
    for &cmd in &tok.cmds {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o {
                return Err("distance too far back");
            }
            copy_match_u8(out, o, len, dist);
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    if lp != lits.len() || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(h.finalize())
}

/// Apply window `prev` to a chunk summary `phi` to produce `next`.
pub fn resolve_phi(phi: &[u16; WINDOW], prev: &[u8; WINDOW], next: &mut [u8; WINDOW]) {
    for (d, &v) in next.iter_mut().zip(phi.iter()) {
        *d = if v < 256 {
            v as u8
        } else {
            prev[(v - 256) as usize]
        };
    }
}

// =========================================================================================
// V2: Fast linear-rewind u16 ring (fair M1 / M3a) + unrolled-word safe-Rust token replay
// =========================================================================================

const LIN_OUT_MARGIN: usize = 258 + 64;
const LIN_BUF_LEN: usize = WINDOW + (1 << 16); // 98,304 u16 = 192.0 KiB exact (fits i9-10900K 256 KiB L2)
pub const LIN_REWIND_AT: usize = LIN_BUF_LEN - LIN_OUT_MARGIN; // 97,982 u16 (~32 KiB + 63.7 KiB)

/// Linear-rewind `u16` ring (avoids modulo masking & wrap checks; 192 KiB exact L2-resident).
pub struct RingLinear {
    buf: Vec<u16>,
    o: usize,
    total_out: usize,
}

impl Default for RingLinear {
    fn default() -> Self {
        Self {
            buf: vec![0u16; LIN_BUF_LEN],
            o: WINDOW,
            total_out: 0,
        }
    }
}

impl RingLinear {
    pub fn reset(&mut self) {
        for (i, v) in self.buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
    }

    #[inline(always)]
    fn maybe_rewind(&mut self) {
        if self.o >= LIN_REWIND_AT {
            self.buf.copy_within(self.o - WINDOW..self.o, 0);
            self.o = WINDOW;
        }
    }

    pub fn push_stored(&mut self, src: &[u8]) {
        let len = src.len();
        if len >= WINDOW {
            let tail = &src[len - WINDOW..];
            for (d, &x) in self.buf[..WINDOW].iter_mut().zip(tail) {
                *d = x as u16;
            }
            self.o = WINDOW;
        } else {
            if self.o + len > LIN_REWIND_AT {
                self.buf.copy_within(self.o - WINDOW..self.o, 0);
                self.o = WINDOW;
            }
            for (d, &x) in self.buf[self.o..self.o + len].iter_mut().zip(src) {
                *d = x as u16;
            }
            self.o += len;
        }
        self.total_out += len;
    }

    pub fn len(&self) -> usize {
        self.total_out
    }

    pub fn finish(&self, phi: &mut [u16; WINDOW]) {
        phi.copy_from_slice(&self.buf[self.o - WINDOW..self.o]);
    }
}

#[inline(always)]
fn copy_match_u16_w5(buf: &mut [u16], o: usize, len: usize, dist: usize) {
    let mut s = o - dist;
    let mut t = o;
    let end = o + len;
    if dist >= 4 {
        macro_rules! w5 {
            () => {
                let w: [u16; 4] = buf[s..s + 4].try_into().unwrap();
                buf[t..t + 4].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 4..s + 8].try_into().unwrap();
                buf[t + 4..t + 8].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 8..s + 12].try_into().unwrap();
                buf[t + 8..t + 12].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 12..s + 16].try_into().unwrap();
                buf[t + 12..t + 16].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 16..s + 20].try_into().unwrap();
                buf[t + 16..t + 20].copy_from_slice(&w);
                s += 20;
                t += 20;
            };
        }
        w5!();
        while t < end {
            w5!();
        }
    } else if dist == 1 {
        let v = [buf[s]; 4];
        buf[t..t + 4].copy_from_slice(&v);
        buf[t + 4..t + 8].copy_from_slice(&v);
        buf[t + 8..t + 12].copy_from_slice(&v);
        buf[t + 12..t + 16].copy_from_slice(&v);
        t += 16;
        while t < end {
            buf[t..t + 4].copy_from_slice(&v);
            t += 4;
        }
    } else {
        while t < end {
            buf[t] = buf[s];
            s += 1;
            t += 1;
        }
    }
}

impl TokenDecoder {
    /// M1 v2 pass 1: decode into a fast linear-rewind `u16` ring (320 KiB L2-resident) -> `Φ_k`.
    pub fn run_linring(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<RingOut, Err> {
        ring.reset();
        let mut b = Bits::at(inp, bitpos)?;
        let mut blocks = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                ring.finish(phi);
                return Ok(RingOut {
                    out_len: ring.len(),
                    end_bitpos: bp,
                    finished: false,
                    blocks,
                });
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                ring.push_stored(src);
            } else {
                self.tables(&mut b, t)?;
                self.body_linring(&mut b, ring)?;
            }
            if last {
                b.align();
                ring.finish(phi);
                return Ok(RingOut {
                    out_len: ring.len(),
                    end_bitpos: b.bitpos(),
                    finished: true,
                    blocks,
                });
            }
        }
    }

    #[inline(never)]
    fn body_linring(&self, b: &mut Bits<'_>, ring: &mut RingLinear) -> Result<(), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let mut o = ring.o;
        let base_total = ring.total_out;
        let mut written = 0usize;
        let buf = &mut ring.buf;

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
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            if o >= LIN_REWIND_AT {
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                buf[o] = l as u16;
                o += 1;
                written += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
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
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            copy_match_u16_w5(buf, o, len, dst);
            o += len;
            written += len;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            ring.o = o;
            ring.total_out = base_total + written;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(());
        }
        loop {
            if o >= LIN_REWIND_AT {
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                buf[o] = (e >> 16) as u16;
                o += 1;
                written += 1;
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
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
            for t in o..o + len {
                buf[t] = buf[t - dst];
            }
            o += len;
            written += len;
        }
        ring.o = o;
        ring.total_out = base_total + written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(())
    }

    /// M3a v2 pass 1: decode into split-lane `(lits, cmds)` AND simultaneous `RingLinear` -> `Φ_k`.
    pub fn run_tokens_fused_lin(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        tok.clear();
        ring.reset();
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = ring.len();
                tok.end_bitpos = bp;
                tok.finished = false;
                ring.finish(phi);
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                ring.push_stored(src);
                lit_run = lit_run.saturating_add(src.len() as u32);
                while lit_run > MAX_LIT_ONLY {
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    lit_run -= MAX_LIT_ONLY;
                }
            } else {
                self.tables(&mut b, t)?;
                lit_run = self.body_tokens_fused_lin(&mut b, tok, ring, lit_run)?;
            }
            if last {
                b.align();
                if lit_run > 0 {
                    let rem = flush_lits(&mut tok.cmds, lit_run);
                    if rem > 0 {
                        tok.cmds.push(LIT_ONLY_TAG | rem);
                    }
                }
                tok.out_len = ring.len();
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                ring.finish(phi);
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_tokens_fused_lin(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
    ) -> Result<u32, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let mut o = ring.o;
        let base_total = ring.total_out;
        let mut written = 0usize;
        let buf = &mut ring.buf;
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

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
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            if o >= LIN_REWIND_AT {
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lits.push(l);
                buf[o] = l as u16;
                o += 1;
                written += 1;
                lit_run += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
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
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    lit_run += 1;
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            copy_match_u16_w5(buf, o, len, dst);
            o += len;
            written += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            ring.o = o;
            ring.total_out = base_total + written;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(lit_run);
        }
        loop {
            if o >= LIN_REWIND_AT {
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let l = (e >> 16) as u8;
                lits.push(l);
                buf[o] = l as u16;
                o += 1;
                written += 1;
                lit_run += 1;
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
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
            for t in o..o + len {
                buf[t] = buf[t - dst];
            }
            o += len;
            written += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        ring.o = o;
        ring.total_out = base_total + written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(lit_run)
    }
}

/// Fast safe-Rust `u8` replay using libdeflate-style unrolled 5x8-byte word copies into `OUT_MARGIN`
/// slack and inline 8-byte literal writes for `lit_run <= 8` (no `memcpy` call per match).
pub fn replay_u8_fast(tok: &TokenStream, window: &[u8; WINDOW], out: &mut [u8]) -> Result<(), Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let out_safe = out.len().saturating_sub(LIN_OUT_MARGIN);
    let _lits_safe = lits_len.saturating_sub(8);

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
        if o > out_safe || lp + 8 > lits_len {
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
                    copy_match_u8(out, o, len, dist);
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
    // Exact tail loop (no overshoot).
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o {
                return Err("distance too far back");
            }
            copy_match_u8(out, o, len, dist);
            o += len;
        }
    }
    if lp != lits_len || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(())
}

/// Fast safe-Rust `u8` replay with stripe-fused CRC-32 (64 KiB cache-hot stripes).
pub fn replay_u8_fast_crc_stripe(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < WINDOW + tok.out_len {
        return Err("output overrun");
    }
    const STRIPE: usize = 65536;
    out[..WINDOW].copy_from_slice(window);
    let mut o = WINDOW;
    let mut hashed = WINDOW;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let out_safe = out.len().saturating_sub(LIN_OUT_MARGIN);
    let _lits_safe = lits_len.saturating_sub(8);
    let mut h = crc32fast::Hasher::new();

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
        if o > out_safe || lp + 8 > lits_len {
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
                    copy_match_u8(out, o, len, dist);
                    o += len;
                    if o - hashed >= STRIPE {
                        h.update(&out[hashed..o]);
                        hashed = o;
                    }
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
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if dist > o {
                return Err("distance too far back");
            }
            copy_match_u8(out, o, len, dist);
            o += len;
        }
    }
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    if lp != lits_len || o != WINDOW + tok.out_len {
        return Err("token stream length mismatch");
    }
    Ok(h.finalize())
}
