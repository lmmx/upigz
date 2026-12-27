//! M3a's pass 1, copied from `research/integration_candidate/src/m3a/tokens.rs` (the composed route only).
//! Two changes: the Huffman tables are built by [`build_opt`] in `tables.rs`, told which incomplete
//! codes to allow, and the fast loop stops where both of its refills are still in bounds. The tokens and their replay are the qualified crate's own, imported.

use crate::tables::{
    build_opt, dist_entry, lit_entry, Allow, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT,
    LIT_ENOUGH, SUB,
};
use upigz_integration_candidate::m3a::tokens::{
    RewindSize, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW,
};
use upigz_integration_candidate::m3a::Err;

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
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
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
    /// Refuse the incomplete Huffman codes that gzip and zlib refuse.
    strict: bool,
}

impl TokenDecoder {
    pub fn new(strict: bool) -> Self {
        Self {
            strict,
            lit: vec![INVALID; LIT_ENOUGH].try_into().unwrap(),
            dist: vec![INVALID; DIST_ENOUGH].try_into().unwrap(),
        }
    }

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

    // ---- Composed Wave 3 BCE Pass 1 (`build_opt` 1-lit + 4-sym header + safe 32B AVX2 copies) ----

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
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
                build_opt(&mut self.lit[..], &l, LB, lit_entry, Allow::Incomplete)?;
                build_opt(&mut self.dist[..], &d, DB, dist_entry, Allow::Incomplete)?;
                Ok(())
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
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
        build_opt(
            &mut pt,
            &pl,
            7,
            |s, l| ((s as u32) << 16) | l,
            Allow::Complete.if_strict(self.strict),
        )?;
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
        build_opt(
            &mut self.lit[..],
            &l[..hlit],
            LB,
            lit_entry,
            Allow::OneBit.if_strict(self.strict),
        )?;
        build_opt(
            &mut self.dist[..],
            &l[hlit..total],
            DB,
            dist_entry,
            Allow::OneBitOrNone.if_strict(self.strict),
        )?;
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
        // One turn of the fast loop refills up to twice: before the distance and after it. Each refill
        // reads 8 bytes and moves on by at most 7, so the second is in bounds only if the turn began
        // 8 + 7 bytes before the end. M3a leaves 8, and panics on some damaged files.
        let in_end = inp.len().saturating_sub(8 + 7);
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
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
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
