//! Pass 1: a chunk's DEFLATE blocks to tokens, before the 32 KiB in front of it are known. A ring of
//! 16-bit symbols follows the output, so that the chunk's last window can be resolved later.

use super::replay::{
    flush_lits, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW,
};
use super::tables::{
    build_opt, dist_entry, lit_entry, Allow, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT,
    LIT_ENOUGH, SUB,
};
use super::{try_alloc_box_u32, Err, OOM};

/// The ring goes back to its start here, which makes it 192 KiB: it stays in a 256 KiB L2.
const REWIND_AT: usize = WINDOW + 64 * 1024 - LIN_OUT_MARGIN;

/// Worst-case literals and commands emitted between two `o >= REWIND_AT` checks (`64 KiB` output):
/// - At most `64 KiB + 512` literals;
/// - At most `64 KiB / 3` matches + `64 KiB / 510` `LIT_ONLY_TAG` flushes < `22,528` commands.
const STRIPE_LITS_RESERVE: usize = 65_536 + 512;
const STRIPE_CMDS_RESERVE: usize = 22_528;

/// L2-resident linear-rewind `u16` ring (<= 192 KiB total including `LIN_OUT_MARGIN`).
/// Values `0..=255` are concrete bytes; `256 + i` is marker `i` of the prior 32 KiB window.
pub struct RingLinear {
    buf: Vec<u16>,
    rewind_at: usize,
    o: usize,
    total_out: usize,
}

impl RingLinear {
    pub fn try_new() -> Result<Self, Err> {
        let rewind_at = REWIND_AT;
        let buf = bytemuck::allocation::try_zeroed_vec::<u16>(rewind_at + LIN_OUT_MARGIN)
            .map_err(|_| OOM)?;
        Ok(Self {
            buf,
            rewind_at,
            o: WINDOW,
            total_out: 0,
        })
    }

    #[cfg(test)]
    pub fn new() -> Self {
        Self::try_new().expect("test RingLinear allocation")
    }

    pub fn reset(&mut self) {
        for (i, v) in self.buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
    }

    /// Reload live 32 KiB symbolic history from a saved `phi` window for `GoOn` FP continuation
    /// when `RingLinear` is owned by the worker rather than pinned to an idle chunk slot.
    pub fn reload_from_phi(&mut self, phi: &[u16; WINDOW], out_len: usize) {
        self.buf[..WINDOW].copy_from_slice(phi);
        self.o = WINDOW;
        self.total_out = out_len;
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
    debug_assert!((e & 0x3f) < 32 && ((e >> 8) & 0x3f) <= 15 && ((e >> 8) & 0x3f) <= (e & 31));
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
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

// A literal entry has 10 (singleton) or 11 (pair) in its high bits,
// two little-endian payload bytes at bits 8..24 and the shift in its
// low byte. Only non-literals use the exception and extra-bit fields.
fn token_entry(sym: usize, bits: u32) -> u32 {
    if sym < 256 {
        LIT | ((sym as u32) << 8) | bits
    } else {
        lit_entry(sym, bits)
    }
}

// Within a row the low log2(N) bits select the first code. The row
// number selects the second, so every eligible column receives the
// same increment. Read both codes from the original root prefix.
#[inline(always)]
fn join_rows<const N: usize>(root: &mut [u32], prefix: &[u32; 128]) {
    let d = N.trailing_zeros();
    let mask: [u32; N] =
        std::array::from_fn(|j| 0u32.wrapping_sub(((prefix[j] & (LIT | 255)) == (LIT | d)) as u32));
    for (row, &second) in root.chunks_exact_mut(N).zip(prefix) {
        if second & LIT != 0 && second & 255 <= LB - d {
            let inc = (1 << 30) | ((second & 0xff00) << 8) | (second & 255);
            for (x, m) in row.iter_mut().zip(mask.iter()) {
                *x = x.wrapping_add(inc & m);
            }
        }
    }
}

#[inline(never)]
fn join_literals(lit: &mut [u32; LIT_ENOUGH]) {
    let root = &mut lit[..1 << LB];
    let prefix: [u32; 128] = root[..128].try_into().unwrap();
    join_rows::<16>(root, &prefix);
    join_rows::<32>(root, &prefix);
    join_rows::<64>(root, &prefix);
}

/// Fused Huffman-once decoder emitting split-lane `(lits, cmds)` and `Φ_k` via `RingLinear`.
pub struct TokenDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl TokenDecoder {
    pub fn try_new() -> Result<Self, Err> {
        Ok(Self {
            lit: try_alloc_box_u32::<LIT_ENOUGH>(INVALID)?,
            dist: try_alloc_box_u32::<DIST_ENOUGH>(INVALID)?,
        })
    }

    #[cfg(test)]
    pub fn new() -> Self {
        Self::try_new().expect("test TokenDecoder allocation")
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

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let d = [5u8; 32];
                build_opt(&mut self.lit[..], &l, LB, token_entry, Allow::Incomplete)?;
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
            Allow::Complete,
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
            token_entry,
            Allow::OneBit,
        )?;
        build_opt(
            &mut self.dist[..],
            &l[hlit..total],
            DB,
            dist_entry,
            Allow::OneBitOrNone,
        )?;
        Ok(())
    }

    pub fn start(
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
        self.run(inp, bitpos, stop_bitpos, tok, ring, phi)
    }

    pub fn go_on(
        &mut self,
        inp: &[u8],
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run(inp, bp, stop_bitpos, tok, ring, phi)
    }

    fn run(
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
        // Until either successful return, only this prefix is live. The
        // initialized tail can be shared by successive blocks in a chunk.
        let mut lp = tok.lits.len();
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.lits.truncate(lp);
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
                ensure_literals(&mut tok.lits, lp, src.len())?;
                tok.lits[lp..lp + src.len()].copy_from_slice(src);
                lp += src.len();
                ring.push_stored(src);
                lit_run = lit_run.saturating_add(src.len() as u32);
                while lit_run > MAX_LIT_ONLY {
                    tok.cmds.try_reserve(1).map_err(|_| OOM)?;
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    lit_run -= MAX_LIT_ONLY;
                }
            } else {
                self.tables_opt(&mut b, t)?;
                join_literals(&mut self.lit);
                lit_run = self.body(&mut b, tok, ring, lit_run, &mut lp)?;
            }
            if last {
                b.align();
                tok.lits.truncate(lp);
                tok.pending_lit_run = lit_run;
                tok.out_len = ring.len();
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                ring.finish(phi);
                return Ok(());
            }
        }
    }
}

// Initialize only the extent not already covered by the previous stripe.
fn ensure_literals(lits: &mut Vec<u8>, lp: usize, need: usize) -> Result<(), Err> {
    let spare = lits.len() - lp;
    if spare < need {
        lits.try_reserve(need - spare).map_err(|_| OOM)?;
        lits.resize(lp + need, 0);
    }
    Ok(())
}

#[inline(never)]
fn reserve_stripe(lits: &mut Vec<u8>, lp: usize, cmds: &mut Vec<u32>) -> Result<(), Err> {
    ensure_literals(lits, lp, STRIPE_LITS_RESERVE)?;
    if cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE {
        cmds.try_reserve(STRIPE_CMDS_RESERVE).map_err(|_| OOM)?;
    }
    Ok(())
}

impl TokenDecoder {
    #[inline(never)]
    fn body(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
        cursor: &mut usize,
    ) -> Result<u32, Err> {
        let mut lp = *cursor;
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        // One turn of the fast loop refills up to twice: before the distance and after it. Each refill
        // reads 8 bytes and moves on by at most 7, so the second is in bounds only if the turn began
        // 8 + 7 bytes before the end.
        let in_end = inp.len().saturating_sub(8 + 7);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let rewind_at = ring.rewind_at;
        let mut o = ring.o;
        // At a reset or reload, o == WINDOW. Between rewinds o - WINDOW
        // counts exactly the symbols added since that point. The rest of
        // total_out is fixed until the next rewind, even across blocks.
        let mut retired = ring.total_out - (o - WINDOW);
        let buf = &mut ring.buf;
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

        // Back all literal stores and reserve command capacity before
        // entering the stripe. No allocation in the symbol loop.
        if lits.len() - lp < STRIPE_LITS_RESERVE
            || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
        {
            reserve_stripe(lits, lp, cmds)?;
        }

        // Accumulate up to three actions (six bytes) before advancing
        // either lane. A singleton has a zero high payload byte, so OR
        // concatenates exactly. Surplus stores never become history.
        // Even a subtable literal after two actions fits (4 + 8), as
        // does a match (4 + 288 <= LIN_OUT_MARGIN).
        macro_rules! emit {
            ($data:expr, $n:expr) => {{
                let bytes = ($data as u64).to_le_bytes();
                let n = $n as usize;
                lits[lp..lp + 8].copy_from_slice(&bytes);
                buf[o..o + 8].copy_from_slice(&bytes.map(u16::from));
                lp += n;
                o += n;
                lit_run += n as u32;
            }};
        }
        macro_rules! one {
            ($word:expr) => {{
                emit!(($word >> 8) as u16, ($word >> 30) - 1);
            }};
        }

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
            'stripe: loop {
                'fast: loop {
                    if pos > in_end {
                        break 'stripe false;
                    }
                    if o >= rewind_at {
                        break 'fast;
                    }
                    let mut saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let mut data = (e >> 8) as u16 as u64;
                        let mut n = (e >> 30) - 1;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            data |= ((e >> 8) as u16 as u64) << (8 * n);
                            n += (e >> 30) - 1;
                            e = lit[(bb & LM) as usize];
                            saved = bb;
                            consume!(e);
                            if e & LIT != 0 {
                                data |= ((e >> 8) as u16 as u64) << (8 * n);
                                n += (e >> 30) - 1;
                                e = lit[(bb & LM) as usize];
                                refill!();
                                emit!(data, n);
                                continue;
                            }
                        }
                        emit!(data, n);
                    }
                    if e & EXC != 0 {
                        if e & SUB == 0 {
                            if e & EOB != 0 {
                                break 'stripe true;
                            }
                            return Err("invalid literal/length code");
                        }
                        let sub_idx = ((e >> 16) & 0x7fff) as usize
                            + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                        e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let l = e;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            one!(l);
                            continue;
                        }
                        if e & EXC != 0 {
                            if e & EOB != 0 {
                                break 'stripe true;
                            }
                            return Err("invalid literal/length code");
                        }
                    }
                    // lit_entry admits only codes 257..=285 here. The largest
                    // length including extra bits is 227 + 31 or 258 + 0.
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
                    if dst == 0 || dst > WINDOW {
                        return Err("distance too far back");
                    }
                    e = lit[(bb & LM) as usize];
                    refill!();
                    super::replay::copy_groups::<u16, 16>(buf, o, len, dst);
                    o += len;
                    if lit_run > MAX_LIT_RUN {
                        lit_run = flush_lits(cmds, lit_run);
                    }
                    cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                    lit_run = 0;
                    continue 'fast;
                }
                retired += o - WINDOW;
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                if lits.len() - lp < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe(lits, lp, cmds)?;
                }
            }
        };
        bc &= 0xff;
        if ended {
            ring.o = o;
            ring.total_out = retired + (o - WINDOW);
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            *cursor = lp;
            return Ok(lit_run);
        }
        loop {
            if o >= rewind_at {
                retired += o - WINDOW;
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                if lits.len() - lp < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe(lits, lp, cmds)?;
                }
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            if e & LIT == 0 && e & SUB != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                one!(e);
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
            if dst == 0 || dst > WINDOW {
                return Err("distance too far back");
            }
            for t in o..o + len {
                buf[t] = buf[t - dst];
            }
            o += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        ring.o = o;
        ring.total_out = retired + (o - WINDOW);
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        *cursor = lp;
        Ok(lit_run)
    }
}
