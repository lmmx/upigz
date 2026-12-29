//! M3a-lin: Split-lane token summary + L2-resident linear-rewind `u16` ring (<= 192 KiB)
//! + safe unrolled `replay_u8_fast_direct` (zero window prefix copy) + stripe-fused CRC-32.
//!
//! Zero `unsafe` (`#![forbid(unsafe_code)]`).

use crate::m3a::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH, SUB,
};

pub const WINDOW: usize = 32768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322 u16 or u8 margin

/// `RingLinear` rewind capacity selector — BOTH strictly <= 192 KiB total allocation
/// (including `LIN_OUT_MARGIN`), sized to stay L2-resident alongside Huffman tables on
/// i9-10900K (256 KiB L2 per core).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewindSize {
    /// `WINDOW + 48 KiB - LIN_OUT_MARGIN` entries => exact 160 KiB (`163,840 B`) buffer.
    R160K,
    /// `WINDOW + 64 KiB - LIN_OUT_MARGIN` entries => exact 192 KiB (`196,608 B`) buffer.
    R192K,
}

impl Default for RewindSize {
    fn default() -> Self {
        // Default updated after 160K vs 192K benchmark in REPORT.md.
        RewindSize::R192K
    }
}

impl RewindSize {
    pub const fn rewind_at(self) -> usize {
        match self {
            RewindSize::R160K => WINDOW + 48 * 1024 - LIN_OUT_MARGIN,
            RewindSize::R192K => WINDOW + 64 * 1024 - LIN_OUT_MARGIN,
        }
    }

    pub const fn buf_bytes(self) -> usize {
        (self.rewind_at() + LIN_OUT_MARGIN) * std::mem::size_of::<u16>()
    }

    pub const fn label(self) -> &'static str {
        match self {
            RewindSize::R160K => "160k",
            RewindSize::R192K => "192k",
        }
    }
}

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

/// Split-lane compact token stream representing a DEFLATE chunk (or merged run of chunks).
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
    /// Pending literal run carried across continuation calls during FP recovery.
    pub pending_lit_run: u32,
}

impl TokenStream {
    pub fn clear(&mut self) {
        self.lits.clear();
        self.cmds.clear();
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.pending_lit_run = 0;
    }

    pub fn tok_bytes(&self) -> usize {
        self.lits.len() + self.cmds.len() * 4
    }

    /// Flush any pending literal run into `cmds` before replay.
    /// Called once Pass 1 (including any FP-recovery continuations) is complete.
    pub fn finalize_cmds(&mut self) {
        if self.pending_lit_run > 0 {
            let rem = flush_lits(&mut self.cmds, self.pending_lit_run);
            if rem > 0 {
                self.cmds.push(LIT_ONLY_TAG | rem);
            }
            self.pending_lit_run = 0;
        }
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

/// L2-resident linear-rewind `u16` ring (<= 192 KiB total including `LIN_OUT_MARGIN`).
/// Values `0..=255` are concrete bytes; `256 + i` is marker `i` of the prior 32 KiB window.
pub struct RingLinear {
    buf: Vec<u16>,
    rewind_at: usize,
    o: usize,
    total_out: usize,
}

impl RingLinear {
    pub fn new(rewind: RewindSize) -> Self {
        let rewind_at = rewind.rewind_at();
        Self {
            buf: vec![0u16; rewind_at + LIN_OUT_MARGIN],
            rewind_at,
            o: WINDOW,
            total_out: 0,
        }
    }

    pub fn rewind_size_bytes(&self) -> usize {
        self.buf.len() * std::mem::size_of::<u16>()
    }

    pub fn reset(&mut self) {
        for (i, v) in self.buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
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
            if self.o + len > self.rewind_at {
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

    pub fn is_empty(&self) -> bool {
        self.total_out == 0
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

/// Bit reader mirroring `fast::Bits` (safe Rust).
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

/// Fused Huffman-once decoder emitting split-lane `(lits, cmds)` and `Φ_k` via `RingLinear`.
pub struct TokenDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for TokenDecoder {
    fn default() -> Self {
        Self {
            lit: vec![INVALID; LIT_ENOUGH].try_into().unwrap(),
            dist: vec![INVALID; DIST_ENOUGH].try_into().unwrap(),
        }
    }
}

impl TokenDecoder {
    fn read_stored<'a>(&self, b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
        b.align();
        let len = b.take(16)? as u16;
        let nlen = b.take(16)? as u16;
        if len != !nlen {
            return Err("stored length mismatch");
        }
        let n = len as usize;
        let start = (b.bitpos() / 8) as usize;
        let end = start.checked_add(n).ok_or("input overrun")?;
        if end > b.inp.len() {
            return Err("input overrun");
        }
        let src = &b.inp[start..end];
        b.pos = end;
        b.bb = 0;
        b.bc = 0;
        Ok(src)
    }

    fn tables(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                for i in 0..=143 {
                    l[i] = 8;
                }
                for i in 144..=255 {
                    l[i] = 9;
                }
                for i in 256..=279 {
                    l[i] = 7;
                }
                for i in 280..=287 {
                    l[i] = 8;
                }
                let d = [5u8; 32];
                build(&mut self.lit[..], &l, LB, lit_entry)?;
                build(&mut self.dist[..], &d, DB, dist_entry)?;
                Ok(())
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
            return Err("too many symbols");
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
        let mut i = 0usize;
        while i < total {
            let e = pt[(b.take_peek7()?) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let sl = e & 0xff;
            b.bb >>= sl;
            b.bc -= sl;
            let sym = (e >> 16) as u8;
            if sym < 16 {
                l[i] = sym;
                i += 1;
            } else {
                let (val, rep) = match sym {
                    16 => {
                        if i == 0 {
                            return Err("repeat before first length");
                        }
                        (l[i - 1], 3 + b.take(2)? as usize)
                    }
                    17 => (0u8, 3 + b.take(3)? as usize),
                    18 => (0u8, 11 + b.take(7)? as usize),
                    _ => unreachable!(),
                };
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                for _ in 0..rep {
                    l[i] = val;
                    i += 1;
                }
            }
        }
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    /// Pass 1 start: reset `tok` and `ring`, decode from `bitpos` until `bp >= stop_bitpos`
    /// or `BFINAL=1`. Note: leaves `tok.pending_lit_run` un-flushed so false-positive recovery
    /// can call `run_tokens_fused_lin_continue` seamlessly; call `tok.finalize_cmds()` once
    /// the chunk is finalized (committed)!
    pub fn run_tokens_fused_lin_start(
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
        self.run_tokens_fused_lin_inner(inp, bitpos, stop_bitpos, tok, ring, phi)
    }

    /// Pass 1 continuation for exact false-positive recovery: continues decoding from
    /// `tok.end_bitpos` up to `stop_bitpos` without resetting `tok`, `ring`, or `pending_lit_run`.
    pub fn run_tokens_fused_lin_continue(
        &mut self,
        inp: &[u8],
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_tokens_fused_lin_inner(inp, bp, stop_bitpos, tok, ring, phi)
    }

    fn run_tokens_fused_lin_inner(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.pending_lit_run = lit_run;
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
                tok.pending_lit_run = lit_run;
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
        let rewind_at = ring.rewind_at;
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
                if o >= rewind_at {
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
                    e = lit[((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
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
                    d = dist[((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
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
            }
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
            if o >= rewind_at {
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
                e = lit[((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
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
                d = dist[((d >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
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

    // ---- Composed Wave 3 BCE Pass 1 (`build_opt` 1-lit + 4-sym header + safe 32B AVX2 copies) ----

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        use crate::fast_bce::build_opt;
        match t {
            1 => {
                let mut l = [0u8; 288];
                for i in 0..=143 {
                    l[i] = 8;
                }
                for i in 144..=255 {
                    l[i] = 9;
                }
                for i in 256..=279 {
                    l[i] = 7;
                }
                for i in 280..=287 {
                    l[i] = 8;
                }
                let d = [5u8; 32];
                build_opt(&mut self.lit[..], &l, LB, lit_entry)?;
                build_opt(&mut self.dist[..], &d, DB, dist_entry)?;
                Ok(())
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        use crate::fast_bce::build_opt;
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
        let mut i = 0usize;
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

    pub fn run_tokens_fused_lin_start_bce(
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
        self.run_tokens_fused_lin_inner_bce(inp, bitpos, stop_bitpos, tok, ring, phi)
    }

    pub fn run_tokens_fused_lin_continue_bce(
        &mut self,
        inp: &[u8],
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_tokens_fused_lin_inner_bce(inp, bp, stop_bitpos, tok, ring, phi)
    }

    fn run_tokens_fused_lin_inner_bce(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.pending_lit_run = lit_run;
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
                self.tables_opt(&mut b, t)?;
                lit_run = self.body_tokens_fused_lin_bce(&mut b, tok, ring, lit_run)?;
            }
            if last {
                b.align();
                tok.pending_lit_run = lit_run;
                tok.out_len = ring.len();
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                ring.finish(phi);
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_tokens_fused_lin_bce(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
    ) -> Result<u32, Err> {
        const COPY_WIN: usize = 288;
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let rewind_at = ring.rewind_at;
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
                if o >= rewind_at {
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
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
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
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                let s = o - dst;
                let (hist, tail) = buf.split_at_mut(o);
                if let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u16; COPY_WIN]>::try_from(sl).ok())
                {
                    if dst >= 16 {
                        if len <= 16 {
                            let sa: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
                            let da: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let rounded = (len + 15) & !15;
                            if dst >= rounded {
                                for (sc, dc) in hist[s..s + rounded]
                                    .chunks_exact(16)
                                    .zip(dest[..rounded].chunks_exact_mut(16))
                                {
                                    let sa: &[u16; 16] = sc.try_into().unwrap();
                                    let da: &mut [u16; 16] = dc.try_into().unwrap();
                                    *da = *sa;
                                }
                            } else {
                                let sa0: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
                                let da0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
                                *da0 = *sa0;
                                let mut filled = 16usize;
                                while filled < len {
                                    let step = 16.min(len - filled);
                                    if filled + 16 <= dst {
                                        let sa: &[u16; 16] =
                                            hist[s + filled..s + filled + 16].try_into().unwrap();
                                        let da: &mut [u16; 16] =
                                            (&mut dest[filled..filled + 16]).try_into().unwrap();
                                        *da = *sa;
                                    } else if filled >= dst {
                                        let (l, r) = dest.split_at_mut(filled);
                                        let sa: &[u16; 16] =
                                            l[filled - dst..filled - dst + 16].try_into().unwrap();
                                        let da: &mut [u16; 16] = (&mut r[..16]).try_into().unwrap();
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
                                    filled += 16;
                                }
                            }
                        }
                    } else if dst == 1 {
                        let pat = [hist[s]; 16];
                        let d0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
                        *d0 = pat;
                        if len > 16 {
                            let rounded = (len + 15) & !15;
                            for dc in dest[16..rounded].chunks_exact_mut(16) {
                                let da: &mut [u16; 16] = dc.try_into().unwrap();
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
                } else {
                    copy_match_u16_w5(buf, o, len, dst);
                }
                o += len;
                written += len;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits(cmds, lit_run);
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                continue 'fast;
            }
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
            if o >= rewind_at {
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
                let sub_idx = ((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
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

impl<'a> Bits<'a> {
    #[inline(always)]
    fn take_peek7(&mut self) -> Result<u64, Err> {
        if self.bc < 7 {
            self.refill()?;
        }
        Ok(self.bb & 127)
    }
}

/// Resolve window summary `phi` through `prev` (with valid suffix `prev[WINDOW - hist_len ..]`).
/// Returns the new valid history length `(hist_len + chunk_out_len).min(WINDOW)`.
/// Dead slots `< WINDOW - new_hist_len` are never read because `replay_u8_fast_direct*`
/// rejects any match with `dist > o + hist_len`.
pub fn resolve_phi_valid(
    phi: &[u16; WINDOW],
    prev: &[u8; WINDOW],
    hist_len: usize,
    chunk_out_len: usize,
    next: &mut [u8; WINDOW],
) -> usize {
    let new_hist = (hist_len + chunk_out_len).min(WINDOW);
    let start = WINDOW - new_hist;
    for i in start..WINDOW {
        let v = phi[i];
        next[i] = if v < 256 {
            v as u8
        } else {
            prev[(v - 256) as usize]
        };
    }
    new_hist
}

#[inline(always)]
fn copy_match_u8(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
}

/// Copy a match at offset `o` inside `out` where `dist > o` (source starts in `window`).
/// Enforces exact `BOT` check: `dist > o + hist_len` returns `Err("distance too far back")`.
#[inline(never)]
fn copy_match_with_window(
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
    o: usize,
    len: usize,
    dist: usize,
) -> Result<(), Err> {
    if dist == 0 || dist > o + hist_len {
        return Err("distance too far back");
    }
    if dist <= o {
        copy_match_u8(out, o, len, dist);
        return Ok(());
    }
    let from_win = (dist - o).min(len);
    let win_start = WINDOW - (dist - o);
    out[o..o + from_win].copy_from_slice(&window[win_start..win_start + from_win]);
    if from_win < len {
        // Remainder overlaps into `out[0..]`
        let rem = len - from_win;
        for i in 0..rem {
            out[o + from_win + i] = out[i];
        }
    }
    Ok(())
}

/// Direct safe-Rust `u8` replay with stripe-fused CRC-32 directly into exact-sized `out[0..tok.out_len]`.
/// ZERO 32 KiB window prefix copy into `out`! Supports chunks `< 32 KiB` and short histories
/// with exact `BOT` rejection (`dist > o + hist_len`).
pub fn replay_u8_fast_direct_crc_stripe(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < tok.out_len {
        return Err("output overrun");
    }
    let out = &mut out[..tok.out_len];
    let out_len = tok.out_len;
    const STRIPE: usize = 65536;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let cmds = &tok.cmds;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: early chunk prefix where `o < WINDOW` (matches may straddle `window`).
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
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
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            copy_match_with_window(window, hist_len, out, o, len, dist)?;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    // Phase 2: fast unrolled 5x8-byte loop (`o >= WINDOW`, so every match `dist <= 32768 <= o`
    // stays 100% inside `out` with zero window access and zero BOT possibility!).
    let can_fast = out_len > LIN_OUT_MARGIN;
    let out_safe = out_len.saturating_sub(LIN_OUT_MARGIN);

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

    if can_fast {
        while ci < cmds.len() {
            let cmd = cmds[ci];
            if o >= out_safe || lp + 8 > lits_len {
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
                    if lp + lit_run > lits_len || o + lit_run > out_len {
                        return Err("token stream length mismatch");
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                    if o + lit_run >= out_safe {
                        lp += lit_run;
                        o += lit_run;
                        if o + len > out_len {
                            return Err("token stream length mismatch");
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
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
            if o - hashed >= STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
            }
        }
    }

    // Phase 3: exact tail loop (zero overshoot, handles buffers <= LIN_OUT_MARGIN).
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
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
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            if dist <= o {
                copy_match_u8(out, o, len, dist);
            } else {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
            }
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    Ok(h.finalize())
}

/// Composed Wave 3 direct safe-Rust `u8` replay combining `replay_u8_fast_bce`
/// (`split_at_mut`, `[u8; 288]`, 32-byte AVX2 `vmovdqu`, `dist >= 8`, `dist == 1` broadcast)
/// with stripe-fused CRC-32 directly into exact-sized `out[0..tok.out_len]` (zero 32 KiB
/// window prefix copy). Handles `< 32 KiB` chunks and exact `BOT` rejection (`dist > o + hist_len`).
#[inline(never)]
pub fn replay_u8_fast_bce_direct_crc_stripe(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < tok.out_len {
        return Err("output overrun");
    }
    let out = &mut out[..tok.out_len];
    let out_len = tok.out_len;
    const STRIPE: usize = 65536;
    const COPY_WIN: usize = 288;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
    let cmds = &tok.cmds;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: early chunk prefix where `o < WINDOW` (matches may straddle `window`).
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            copy_match_with_window(window, hist_len, out, o, len, dist)?;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    // Phase 2: BCE fast loop (`o >= WINDOW`, `out_len > LIN_OUT_MARGIN`, zero window access,
    // zero BOT possibility, safe 32-byte AVX2 `vmovdqu` copies).
    if out_len > LIN_OUT_MARGIN && lits_len >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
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
                        ci -= 1;
                        break;
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                }
                lp += lit_run;
                o += lit_run;
                let s = o - dist;
                let (hist, tail) = out.split_at_mut(o);
                let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                else {
                    copy_match_u8(out, o, len, dist);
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
                                    let sa: &[u8; 32] =
                                        hist[s + filled..s + filled + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] =
                                        (&mut dest[filled..filled + 32]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dist {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 32] =
                                        l[filled - dist..filled - dist + 32].try_into().unwrap();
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
                            let sa: &[u8; 8] =
                                hist[s + filled..s + filled + 8].try_into().unwrap();
                            let da: &mut [u8; 8] =
                                (&mut dest[filled..filled + 8]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dist {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 8] =
                                l[filled - dist..filled - dist + 8].try_into().unwrap();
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
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
            if o - hashed >= STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
            }
        }
    }

    // Phase 3: exact tail loop (zero overshoot, handles buffers <= LIN_OUT_MARGIN).
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            if dist <= o {
                copy_match_u8(out, o, len, dist);
            } else {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
            }
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    Ok(h.finalize())
}
