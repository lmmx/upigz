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

// A primary length with the following distance code in the same 11 bits.
// Only valid on the batch path. The normal table still handles the tail.
const JOIN: u32 = 1 << 30;

/// Decide from header widths before doing any work proportional to table size.
/// Count the 11-bit length slots that can also supply a short, far distance code.
/// For each remaining bit budget, distance mass is in 256ths of the root.
fn dense_prefixes(lens: &[u8], distances: &[u8]) -> bool {
    let mut mass = [0u32; LB as usize + 1];
    // Codes 8..29 have base >= 17. Only 28 and 29 take 13 extra bits.
    // Those need one more bit of slack to stay within 23 in total.
    for (sym, &width) in distances.iter().enumerate().skip(8) {
        if width != 0 && width as u32 <= DB {
            mass[width as usize + usize::from(sym >= 28)] += (1 << DB) >> width;
        }
    }
    for i in 1..mass.len() {
        mass[i] += mass[i - 1];
    }
    let mut length_slots = 0;
    let mut hits = 0;
    for (sym, &width) in lens.iter().enumerate().skip(257) {
        let width = width as u32;
        if width == 0 || width > LB {
            continue;
        }
        length_slots += 1u32 << (LB - width);
        let e = lit_entry(sym, width);
        let bits = e & 255;
        let base = e >> 16;
        if bits < LB && base <= 64 {
            // Only some of the extra-bit values of code 276 fit through 64.
            let variants = (1u32 << (bits - width)).min(65 - base);
            hits += (variants << (LB - bits)) * mass[(LB - bits) as usize];
        }
    }
    length_slots != 0 && 5 * hits >= 4 * length_slots * (1 << DB)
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

    fn tables_opt(&mut self, b: &mut Bits<'_>, t: u64) -> Result<bool, Err> {
        match t {
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let d = [5u8; 32];
                build_opt(&mut self.lit[..], &l, LB, lit_entry, Allow::Incomplete)?;
                build_opt(&mut self.dist[..], &d, DB, dist_entry, Allow::Incomplete)?;
                Ok(false) // At least seven length bits plus five distance bits.
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<bool, Err> {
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
        build_opt(&mut self.lit[..], &l[..hlit], LB, lit_entry, Allow::OneBit)?;
        build_opt(
            &mut self.dist[..],
            &l[hlit..total],
            DB,
            dist_entry,
            Allow::OneBitOrNone,
        )?;
        Ok(dense_prefixes(&l[..hlit], &l[hlit..total]))
    }

    // The root still represents one length, including any extra bits, followed
    // by one distance. The tag cannot occur in an ordinary literal, length,
    // secondary pointer or exception. No secondary entry is changed.
    #[inline(always)]
    fn joined_roots(&self) -> [u32; LIT_ENOUGH] {
        let mut table = *self.lit;
        for (key, entry) in table[..1 << LB].iter_mut().enumerate() {
            let e = *entry;
            if e & (LIT | EXC) != 0 || e & 255 >= LB {
                continue;
            }
            let bits = e & 255;
            let d = self.dist[(key >> bits) & ((1 << DB) - 1)];
            let base = d >> 16;
            let prefix = bits + ((d >> 8) & 15);
            let total = bits + (d & 255);
            if d & EXC != 0 || base < 17 || prefix > LB || total > 23 {
                continue;
            }
            let len = (e >> 16) + extra_fast(key as u64, e) as u32;
            if len <= 64 {
                // All such bases are 1 mod 8. The bottom three zero bits
                // leave bits 8..11 free for the start of distance extras.
                debug_assert_eq!((base - 17) & 7, 0);
                *entry = JOIN | ((len - 1) << 24) | ((base - 17) << 9) | (prefix << 8) | total;
            }
        }
        table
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
                let joined = self.tables_opt(&mut b, t)?;
                lit_run = self.body(&mut b, tok, ring, lit_run, joined)?;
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

// A turn can finish up to three literals. A pending run may require
// ceil(u32::MAX / MAX_LIT_ONLY) commands and one more for a match.
const BATCH: usize = 1024;
struct Batch {
    lits: [u8; BATCH + 2],
    cmds: [u32; BATCH + 514],
}
enum Stop {
    End,
    More,
    Tail,
}

impl TokenDecoder {
    // Same turns as the original decoder. Pausing between turns does
    // not change when the history rewinds or the tape grows.
    #[inline(never)]
    fn batch<const JOINED: bool>(
        lit: &[u32; LIT_ENOUGH],
        dist: &[u32; DIST_ENOUGH],
        b: &mut Bits<'_>,
        ring: &mut RingLinear,
        out: &mut Batch,
        mut lit_run: u32,
    ) -> (Result<Stop, Err>, usize, usize, u32) {
        let mut inp = &b.inp[b.pos..];
        let (mut bb, mut bc) = (b.bb, b.bc);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let mut x = ring.o - WINDOW;
        let history: &mut [u16; REWIND_AT + LIN_OUT_MARGIN] =
            ring.buf.as_mut_slice().try_into().unwrap();
        let Batch { lits, cmds } = out;
        let (mut lp, mut cp) = (0, 0);
        macro_rules! refill {
            () => {{
                let w: [u8; 8] = inp[..8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                inp = &inp[(7 - ((bc >> 3) & 7)) as usize..];
                bc |= 56;
            }};
        }
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_sub($x);
            }};
        }

        macro_rules! emit {
            ($len:expr, $dst:expr) => {{
                let (len, dst) = ($len, $dst);
                while lit_run > MAX_LIT_RUN {
                    let n = lit_run.min(MAX_LIT_ONLY);
                    cmds[cp] = LIT_ONLY_TAG | n;
                    cp += 1;
                    lit_run -= n;
                }
                cmds[cp] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                cp += 1;
                lit_run = 0;
            }};
        }
        debug_assert!(inp.len() >= 15);
        if bc < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let stop = 'batch: loop {
            if x >= REWIND_AT - WINDOW || lp >= BATCH || cp >= BATCH {
                break Ok(Stop::More);
            }
            // At most two refills, advancing up to seven before reading eight.
            if inp.len() < 15 {
                break Ok(Stop::Tail);
            }
            let buf = &mut history[x..x + WINDOW + LIN_OUT_MARGIN];
            let mut o = WINDOW;
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lits[lp] = l;
                lp += 1;
                buf[o] = l as u16;
                o += 1;
                lit_run += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits[lp] = l;
                    lp += 1;
                    buf[o] = l as u16;
                    o += 1;
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits[lp] = l;
                        lp += 1;
                        buf[o] = l as u16;
                        o += 1;
                        lit_run += 1;
                        x += o - WINDOW;
                        continue;
                    }
                }
            }
            if JOINED && e & JOIN != 0 {
                // At least 56 - 2*11 - 23 bits for the next root. A single
                // refill here reaches the same byte as the original two.
                let len = 1 + ((e >> 24) & 63) as usize;
                let dst = 17 + ((e >> 9) & 0x7ff8) as usize + extra_fast(saved, e & 0xfff);
                debug_assert!((3..=64).contains(&len) && (17..=WINDOW).contains(&dst));
                e = lit[(bb & LM) as usize];
                refill!();
                emit!(len, dst);
                super::replay::copy_groups::<u16, 16>(buf, o, len, dst);
                x += o - WINDOW + len;
                continue;
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        x += o - WINDOW;
                        break 'batch Ok(Stop::End);
                    }
                    break 'batch Err("invalid literal/length code");
                }
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                let Some(&sub) = lit.get(sub_idx) else {
                    break 'batch Err("invalid literal/length code");
                };
                e = sub;
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    lits[lp] = l;
                    lp += 1;
                    buf[o] = l as u16;
                    o += 1;
                    lit_run += 1;
                    x += o - WINDOW;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        x += o - WINDOW;
                        break 'batch Ok(Stop::End);
                    }
                    break 'batch Err("invalid literal/length code");
                }
            }
            // lit_entry admits only codes 257..=285 here. The largest
            // length including extra bits is 227 + 31 or 258 + 0.
            let len = (e >> 16) as usize + extra_fast(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    break 'batch Err("invalid distance code");
                }
                if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                consume!(DB);
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                let Some(&sub) = dist.get(sub_idx) else {
                    break 'batch Err("invalid distance code");
                };
                d = sub;
                if d & EXC != 0 {
                    break 'batch Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst == 0 || dst > WINDOW {
                break 'batch Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            emit!(len, dst);
            super::replay::copy_groups::<u16, 16>(buf, o, len, dst);
            x += o - WINDOW + len;
        };
        b.pos = b.inp.len() - inp.len();
        b.bb = bb;
        b.bc = bc & 0xff;
        ring.o = x + WINDOW;
        (stop, lp, cp, lit_run)
    }

    #[inline(never)]
    fn body(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
        joined: bool,
    ) -> Result<u32, Err> {
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;
        let rewind_at = ring.rewind_at;
        let mut retired = ring.total_out - (ring.o - WINDOW);
        let mut out = Batch {
            lits: [0; BATCH + 2],
            cmds: [0; BATCH + 514],
        };
        if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
            || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
        {
            reserve_stripe(lits, cmds)?;
        }
        let packed;
        let roots = if joined {
            packed = self.joined_roots();
            &packed
        } else {
            &*self.lit
        };
        while b.inp.len() - b.pos >= 15 {
            if ring.o >= rewind_at {
                retired += ring.o - WINDOW;
                ring.buf.copy_within(ring.o - WINDOW..ring.o, 0);
                ring.o = WINDOW;
                if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe(lits, cmds)?;
                }
            }
            let (stop, lp, cp, run) = if joined {
                Self::batch::<true>(roots, &self.dist, b, ring, &mut out, lit_run)
            } else {
                Self::batch::<false>(roots, &self.dist, b, ring, &mut out, lit_run)
            };
            // Pool admission on a failed parse also depends on live lengths.
            debug_assert!(lp <= lits.capacity() - lits.len() && cp <= cmds.capacity() - cmds.len());
            lits.extend_from_slice(&out.lits[..lp]);
            cmds.extend_from_slice(&out.cmds[..cp]);
            lit_run = run;
            match stop? {
                Stop::More => (),
                Stop::Tail => break,
                Stop::End => {
                    ring.total_out = retired + (ring.o - WINDOW);
                    return Ok(lit_run);
                }
            }
        }
        let mut o = ring.o;
        let buf = &mut ring.buf;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let lit = &self.lit;
        loop {
            if o >= rewind_at {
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
