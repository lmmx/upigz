//! Pass 1: a chunk's DEFLATE blocks to tokens, before the 32 KiB in front of it are known. A ring of
//! 16-bit symbols follows the output, so that the chunk's last window can be resolved later.

use super::replay::{
    flush_lits, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW,
};
use super::tables::{
    build_opt, dist_entry, lit_entry, Allow, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT_ENOUGH,
    SUB,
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
    o: usize,
    total_out: usize,
}

impl RingLinear {
    pub fn try_new() -> Result<Self, Err> {
        let buf = bytemuck::allocation::try_zeroed_vec::<u16>(REWIND_AT + LIN_OUT_MARGIN)
            .map_err(|_| OOM)?;
        Ok(Self {
            buf,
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
            if self.o + len > REWIND_AT {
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

// Parallel literal entry from low byte to high byte:
//   shift | LIT | PAIR, a, a, b
// The high half is ready for the byte tape. Extracting alternating bytes
// gives two zero-extended history symbols. b is zero for a single literal.
// Even a 15-bit code with 13 extras uses fewer than 32 bits. No standard
// length, pointer, EOB or invalid entry sets either of the two flag bits.
// A literal may overlap EXC or SUB, so test LIT before interpreting those.
const LIT: u32 = 128;
const PAIR: u32 = 64;

fn token_entry(sym: usize, bits: u32) -> u32 {
    if sym < 256 {
        LIT | ((sym as u32) * 0x10100) | bits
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
        std::array::from_fn(|j| 0u32.wrapping_sub(((prefix[j] & 255) == (LIT | d)) as u32));
    for (row, &second) in root.chunks_exact_mut(N).zip(prefix) {
        if second & LIT != 0 && second & 63 <= LB - d {
            let inc = PAIR | ((second & 0xff00) << 16) | (second & 63);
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

// Only root lengths are expanded. A root whose extras extend
// past the lookup is marked as an exceptional length, preserving
// the ordinary base and width in the other bits.
const LONG: u32 = EXC | PAIR;
#[inline(never)]
fn complete_lengths(lit: &mut [u32; LIT_ENOUGH]) {
    for (i, slot) in lit[..1 << LB].iter_mut().enumerate() {
        let e = *slot;
        let total = e & 31;
        let code = (e >> 8) & 15;
        let mask = 1u32.wrapping_shl(total).wrapping_sub(1);
        let extra = ((i as u32) & mask) >> code;
        let full = (e & 0xffff_0000).wrapping_add(extra << 16) | (total * 257);
        let length = if total > LB { e | LONG } else { full };
        *slot = if e & (EXC | LIT) == 0 { length } else { e };
    }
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
                tok.lits.try_reserve(src.len()).map_err(|_| OOM)?;
                tok.lits.extend_from_slice(src);
                ring.push_stored(src);
                lit_run = lit_run.saturating_add(src.len() as u32);
                while lit_run > MAX_LIT_ONLY {
                    tok.cmds.try_reserve(1).map_err(|_| OOM)?;
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    lit_run -= MAX_LIT_ONLY;
                }
            } else {
                self.tables_opt(&mut b, t)?;
                complete_lengths(&mut self.lit);
                // The first 32 prefixes give the exact code space of
                // literals up to five bits. Only build pairs for trees
                // where those literals cover at least one quarter.
                let short = self.lit[..32]
                    .iter()
                    .filter(|&&e| e & LIT != 0 && e & 63 <= 5)
                    .count();
                lit_run = if short >= 8 {
                    join_literals(&mut self.lit);
                    self.body::<true>(&mut b, tok, ring, lit_run)?
                } else {
                    self.body::<false>(&mut b, tok, ring, lit_run)?
                };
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
}

#[cold]
#[inline(never)]
fn reserve_stripe(lits: &mut Vec<u8>, cmds: &mut Vec<u32>) -> Result<(), Err> {
    if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE {
        lits.try_reserve(STRIPE_LITS_RESERVE).map_err(|_| OOM)?;
    }
    if cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE {
        cmds.try_reserve(STRIPE_CMDS_RESERVE).map_err(|_| OOM)?;
    }
    Ok(())
}

impl TokenDecoder {
    #[inline(never)]
    fn body<const PAIRED: bool>(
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
        // A reload advances up to seven bytes before reading eight.
        // Allow both a mid-turn rebase and the final lookahead.
        let in_end = inp.len().saturating_sub(7 + 7 + 8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let mut o = ring.o;
        // At a reset or reload, o == WINDOW. Between rewinds o - WINDOW
        // counts exactly the symbols added since that point. The rest of
        // total_out is fixed until the next rewind, even across blocks.
        let mut retired = ring.total_out - (o - WINDOW);
        let buf: &mut [u16; REWIND_AT + LIN_OUT_MARGIN] =
            ring.buf.as_mut_slice().try_into().unwrap();
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

        // Pre-reserve headroom for one 64 KiB output stripe before entering the symbol loop so
        // `lits.push` / `cmds.push` can never trigger an infallible OOM abort mid-stripe.
        if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
            || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
        {
            reserve_stripe(lits, cmds)?;
        }

        // Give the hot loop initialized storage, without pre-touching the
        // entire 64 KiB stripe. Truncate at a rewind or before the tail.
        // Both writes start at the next uncommitted position. Surplus
        // cannot alias the live prefix. Even after six literal symbols,
        // the rounded match fits the existing 322-symbol margin.
        let mut lp = lits.len();
        macro_rules! prepare {
            () => {{
                if PAIRED && lp + 6 > lits.len() {
                    // The existing fallible stripe reserve covers at least
                    // 512 bytes beyond a full stripe. Never grow capacity.
                    let end = (lp + 4096).min(lits.capacity());
                    lits.resize(end, 0);
                }
            }};
        }
        macro_rules! emit {
            ($word:expr) => {{
                let w = $word;
                if PAIRED {
                    let n = 1 + ((w >> 6) & 1) as usize;
                    lits[lp..lp + 2].copy_from_slice(&((w >> 16) as u16).to_le_bytes());
                    let symbols = (w >> 8) & 0x00ff_00ff;
                    #[cfg(target_endian = "big")]
                    let symbols = symbols.rotate_left(16);
                    let pair: [u16; 2] = bytemuck::cast(symbols);
                    buf[o..o + 2].copy_from_slice(&pair);
                    lp += n;
                    o += n;
                    lit_run += n as u32;
                } else {
                    let l = (w >> 16) as u8;
                    lits.push(l);
                    buf[o] = l as u16;
                    o += 1;
                    lit_run += 1;
                }
            }};
        }

        macro_rules! reload {
            () => {{
                pos += ((bc >> 3) & 7) as usize;
                bc &= 7;
                bb = u64::from_le_bytes(inp[pos..pos + 8].try_into().unwrap()) >> bc;
            }};
        }
        // From the first reload until leaving the fast loop, pos is
        // the beginning of the word. Only the low six bits of bc matter:
        // they count the positions already consumed in that word.
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_add($x);
            }};
        }
        let fast = pos <= in_end;
        let ended = if !fast {
            false
        } else {
            let start = b.bitpos();
            pos = (start / 8) as usize;
            bc = (start & 7) as u32;
            reload!();
            let mut e = lit[(bb & LM) as usize];
            'stripe: loop {
                'fast: loop {
                    if pos > in_end {
                        break 'stripe false;
                    }
                    if o >= REWIND_AT {
                        break 'fast;
                    }
                    consume!(e);
                    if e & LIT != 0 {
                        prepare!();
                        let l = e;
                        e = lit[(bb & LM) as usize];
                        consume!(e);
                        emit!(l);
                        if e & LIT != 0 {
                            let l = e;
                            e = lit[(bb & LM) as usize];
                            consume!(e);
                            emit!(l);
                            if e & LIT != 0 {
                                let l = e;
                                e = lit[(bb & LM) as usize];
                                reload!();
                                emit!(l);
                                continue;
                            }
                        }
                    }
                    if e & EXC != 0 {
                        if e & PAIR != 0 {
                            e &= !LONG;
                            let used = bc.wrapping_sub(e) & 63;
                            let original =
                                u64::from_le_bytes(inp[pos..pos + 8].try_into().unwrap()) >> used;
                            let actual = (e >> 16) as usize + extra_fast(original, e);
                            e = (actual as u32) << 16;
                        } else {
                            if e & SUB == 0 {
                                if e & EOB != 0 {
                                    break 'stripe true;
                                }
                                return Err("invalid literal/length code");
                            }
                            let sub_idx = ((e >> 16) & 0x7fff) as usize
                                + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                            e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                            let saved = bb;
                            consume!(e);
                            if e & LIT != 0 {
                                prepare!();
                                let l = e;
                                e = lit[(bb & LM) as usize];
                                reload!();
                                emit!(l);
                                continue;
                            }
                            if e & EXC != 0 {
                                if e & EOB != 0 {
                                    break 'stripe true;
                                }
                                return Err("invalid literal/length code");
                            }
                            let actual = (e >> 16) as usize + extra_fast(saved, e);
                            e = (actual as u32) << 16;
                        }
                    }
                    // lit_entry admits only codes 257..=285 here. The largest
                    // length including extra bits is 227 + 31 or 258 + 0.
                    let len = (e >> 16) as usize;
                    let mut d = dist[(bb & DM) as usize];
                    if d & EXC != 0 {
                        if d & SUB == 0 {
                            return Err("invalid distance code");
                        }
                        if (bc & 63) > 64 - (28 + 11) {
                            reload!();
                        }
                        consume!(DB);
                        let sub_idx = ((d >> 16) & 0x7fff) as usize
                            + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                        if d & EXC != 0 {
                            return Err("invalid distance code");
                        }
                    } else if (bc & 63) > 64 - (DB + 13 + LB) {
                        // The root consumes at most DB code bits and 13
                        // extras. The next lookup needs LB before refill.
                        // Only a subtable can need 15 code bits above.
                        reload!();
                    }
                    let saved = bb;
                    consume!(d);
                    let dst = (d >> 16) as usize + extra_fast(saved, d);
                    if dst == 0 || dst > WINDOW {
                        return Err("distance too far back");
                    }
                    e = lit[(bb & LM) as usize];
                    reload!();
                    if lit_run > MAX_LIT_RUN {
                        lit_run = flush_lits(cmds, lit_run);
                    }
                    cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                    lit_run = 0;
                    super::replay::copy_groups::<u16, 16>(buf, o, len, dst);
                    o += len;
                    continue 'fast;
                }
                if PAIRED {
                    lits.truncate(lp);
                }
                retired += o - WINDOW;
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe(lits, cmds)?;
                }
            }
        };
        if PAIRED {
            lits.truncate(lp);
        }
        if fast {
            // After a reload bc <= 7. An end code takes at most 15
            // bits after at most two 11-bit actions. Drop the high
            // overlap byte to resume the ordinary reader convention.
            pos += 7;
            bc = 56 - (bc & 63);
        }
        if ended {
            ring.o = o;
            ring.total_out = retired + (o - WINDOW);
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(lit_run);
        }
        loop {
            if o >= REWIND_AT {
                retired += o - WINDOW;
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe(lits, cmds)?;
                }
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            if e & LIT == 0 && e & LONG == LONG {
                e &= !LONG;
            }
            if e & LIT == 0 && e & SUB != 0 {
                bb >>= e & 0x3f;
                bc -= e & 63;
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 63;
                let pair = ((e >> 16) as u16).to_le_bytes();
                let n = 1 + ((e >> 6) & 1) as usize;
                for &x in &pair[..n] {
                    lits.push(x);
                    buf[o] = u16::from(x);
                    o += 1;
                    lit_run += 1;
                }
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 63;
                    break;
                }
                return Err("invalid literal/length code");
            }
            let saved = bb;
            bb >>= e & 0x3f;
            bc -= e & 63;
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
        Ok(lit_run)
    }
}

#[cfg(test)]
mod tests;
