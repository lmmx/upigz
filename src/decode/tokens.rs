//! Pass 1: a chunk's DEFLATE blocks to tokens, before the 32 KiB in front of it are known. A ring of
//! 16-bit symbols follows the output, so that the chunk's last window can be resolved later.

use super::replay::{
    flush_lits, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW,
};
use super::tables::{build_opt, Allow, DB, DIST_ENOUGH, EXC, LB, LIT_ENOUGH, SUB};
use super::{try_alloc_box_u32, Err, OOM};

/// The ring goes back to its start here, which makes it 192 KiB: it stays in a 256 KiB L2.
const REWIND_AT: usize = WINDOW + 64 * 1024 - LIN_OUT_MARGIN;
const RING_LEN: usize = REWIND_AT + LIN_OUT_MARGIN;
const RING_WIN_LEN: usize = WINDOW + LIN_OUT_MARGIN;

/// Worst-case literals and commands emitted between two `o >= REWIND_AT` checks (`64 KiB` output):
/// - At most `64 KiB + 512` literals;
/// - At most `64 KiB / 3` matches + `64 KiB / 510` `LIT_ONLY_TAG` flushes < `22,528` commands.
const STRIPE_LITS_RESERVE: usize = 65_536 + 512;
const STRIPE_CMDS_RESERVE: usize = 22_528;

const LITS_CHUNK: usize = 1536;
const CMDS_CHUNK: usize = 384;

/// Combined contiguous table buffer (`lit` followed by `dist`) so the hot decode loop
/// addresses both tables from a single base register.
const DIST_OFF: usize = LIT_ENOUGH;
const TABLES_LEN: usize = LIT_ENOUGH + DIST_ENOUGH;

const TLIT: u32 = 1 << 31;
const TEXC: u32 = 1 << 15;
const TSUB: u32 = 1 << 14;
const TEOB: u32 = 1 << 13;
const TEXTRA: u32 = 1 << 12;
const TINVALID: u32 = TEXC;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE_M1: [u16; 30] = [
    0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536,
    2048, 3072, 4096, 6144, 8192, 12288, 16384, 24576,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

#[inline(always)]
fn tok_dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE_M1[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        TEXC | l
    }
}

#[inline(always)]
fn tok_lit_base_entry(sym: usize, l: u32, is_subtable: bool) -> u32 {
    match sym {
        0..=255 => TLIT | ((sym as u32) << 16) | l,
        256 => TEXC | TEOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            let ex = LEN_EXTRA[i] as u32;
            let bm3 = (LEN_BASE[i] - 3) as u32;
            if !is_subtable && ex == 0 {
                (bm3 << 16) | l
            } else {
                TEXC | TEXTRA | (bm3 << 16) | (l << 8) | (l + ex)
            }
        }
        _ => TINVALID | l,
    }
}

fn build_tok_lit_slow(table: &mut [u32], lens: &[u8]) -> Result<(), Err> {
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
    let main = 1usize << LB;
    table[..main].fill(TINVALID);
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
        if l as u32 > LB {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for (p, &pm) in prefix_max.iter().enumerate() {
        if pm != 0 {
            let sb = pm as u32 - LB;
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(TINVALID);
            table[p] = TEXC | TSUB | ((end as u32) << 16) | (sb << 8) | LB;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= LB {
            let e = tok_lit_base_entry(s, l, false);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = tok_lit_base_entry(s, l - LB, true);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> LB) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - LB);
            }
        }
    }
    Ok(())
}

#[inline(never)]
fn build_tok_lit(table: &mut [u32], lens: &[u8], allow: Allow) -> Result<(), Err> {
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
        if allow < Allow::OneBitOrNone {
            return Err("empty code");
        }
        return build_tok_lit_slow(table, lens);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 && allow < Allow::Incomplete && (allow < Allow::OneBit || max_len != 1) {
        return Err("incomplete code");
    }
    if left != 0 || min_len as u32 > LB {
        return build_tok_lit_slow(table, lens);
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

    let main = 1usize << LB;
    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
    let main_max = max_len.min(LB as usize);

    let mut len_expand = [(0u16, 0u16, 0u8, 0u8); 29];
    let mut n_expand = 0usize;
    let mut finished_in_main = false;

    while len <= main_max {
        let c = count[len];
        for _ in 0..c {
            let sym = sorted[i] as usize;
            i += 1;
            table[cw] = tok_lit_base_entry(sym, len as u32, false);
            if (265..=284).contains(&sym) {
                let idx = sym - 257;
                let ex = LEN_EXTRA[idx] as usize;
                if len + ex <= LB as usize {
                    len_expand[n_expand] = (cw as u16, LEN_BASE[idx] - 3, len as u8, ex as u8);
                    n_expand += 1;
                }
            }
            if cw == cur_end - 1 {
                while cur_end < main {
                    let (src, dst) = table.split_at_mut(cur_end);
                    dst[..cur_end].copy_from_slice(src);
                    cur_end <<= 1;
                }
                finished_in_main = true;
                break;
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
        if finished_in_main {
            break;
        }
        len += 1;
        if len as u32 > LB {
            break;
        }
        let (src, dst) = table.split_at_mut(cur_end);
        dst[..cur_end].copy_from_slice(src);
        cur_end <<= 1;
    }

    if !finished_in_main {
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
                sub_bits = len as u32 - LB;
                let mut used = cnt[len] as u32;
                while used < (1 << sub_bits) {
                    sub_bits += 1;
                    if LB + sub_bits > 15 {
                        return Err("bad code");
                    }
                    used = (used << 1) + cnt[(LB + sub_bits) as usize] as u32;
                }
                next_sub = sub_start + (1 << sub_bits);
                if next_sub > table.len() {
                    return Err("table overflow");
                }
                table[p] = TEXC | TSUB | ((sub_start as u32) << 16) | (sub_bits << 8) | LB;
            }
            let e = tok_lit_base_entry(sorted[i] as usize, len as u32 - LB, true);
            i += 1;
            cnt[len] -= 1;
            let stride = 1usize << (len as u32 - LB);
            let mut j = cw >> LB;
            while j < (1 << sub_bits) {
                table[sub_start + j] = e;
                j += stride;
            }
            if cw == cur_end_l - 1 {
                break;
            }
            let bit = 1usize << (usize::BITS - 1 - (cw ^ (cur_end_l - 1)).leading_zeros());
            cw &= bit - 1;
            cw |= bit;
        }
    }

    for &(cw_u16, bm3, l, ex) in &len_expand[..n_expand] {
        let total = l as u32 + ex as u32;
        let step = 1usize << total;
        let num_ex = 1usize << ex;
        let cw_base = cw_u16 as usize;
        for v in 0..num_ex {
            let lm3 = (bm3 as usize + v).min(255) as u32;
            let entry = (lm3 << 16) | total;
            let mut idx = cw_base | (v << l);
            while idx < main {
                table[idx] = entry;
                idx += step;
            }
        }
    }

    Ok(())
}

pub struct RingLinear {
    buf: Vec<u16>,
    rewind_at: usize,
    o: usize,
    total_out: usize,
}

impl RingLinear {
    pub fn try_new() -> Result<Self, Err> {
        let rewind_at = REWIND_AT;
        let buf = bytemuck::allocation::try_zeroed_vec::<u16>(RING_LEN).map_err(|_| OOM)?;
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
fn extra_dlen(saved: u64, e: u32) -> usize {
    let lo = (e >> 8) & 0xf;
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(lo) as usize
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

pub struct TokenDecoder {
    tables: Box<[u32; TABLES_LEN]>,
}

impl TokenDecoder {
    pub fn try_new() -> Result<Self, Err> {
        Ok(Self {
            tables: try_alloc_box_u32::<TABLES_LEN>(TINVALID)?,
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
                build_tok_lit(&mut self.tables[..LIT_ENOUGH], &l, Allow::Incomplete)?;
                build_opt(
                    &mut self.tables[DIST_OFF..],
                    &d,
                    DB,
                    tok_dist_entry,
                    Allow::Incomplete,
                )?;
                Ok(())
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        if b.bc < 14 {
            b.refill()?;
        }
        let hdr = b.bb;
        b.bb >>= 14;
        b.bc -= 14;
        let hlit = (hdr & 31) as usize + 257;
        let hdist = ((hdr >> 5) & 31) as usize + 1;
        let hclen = ((hdr >> 10) & 15) as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("too many codes");
        }
        const ORD: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut pl = [0u8; 19];
        if b.bc < 56 {
            b.refill()?;
        }
        let first = hclen.min(18);
        for &idx in &ORD[..first] {
            pl[idx] = (b.bb & 7) as u8;
            b.bb >>= 3;
            b.bc -= 3;
        }
        if hclen == 19 {
            pl[ORD[18]] = b.take(3)? as u8;
        }
        let mut pt = [0u32; 128];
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
                    l[i..i + 8].copy_from_slice(&[0; 8]);
                    i += n;
                } else {
                    let n = 11 + (b.bb & 127) as usize;
                    b.bb >>= 7;
                    b.bc -= 7;
                    l[i..i + 8].copy_from_slice(&[0; 8]);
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
        build_tok_lit(&mut self.tables[..LIT_ENOUGH], &l[..hlit], Allow::OneBit)?;
        build_opt(
            &mut self.tables[DIST_OFF..],
            &l[hlit..total],
            DB,
            tok_dist_entry,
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
        let mut lp = tok.lits.len();
        let mut cp = tok.cmds.len();
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.lits.truncate(lp);
                tok.cmds.truncate(cp);
                tok.pending_lit_run = lit_run;
                tok.out_len = ring.len();
                tok.end_bitpos = bp;
                tok.finished = false;
                ring.finish(phi);
                return Ok(());
            }
            tok.blocks += 1;
            let last = match b.take(1) {
                Ok(v) => v == 1,
                Err(e) => {
                    tok.lits.truncate(lp);
                    tok.cmds.truncate(cp);
                    return Err(e);
                }
            };
            let t = match b.take(2) {
                Ok(v) => v,
                Err(e) => {
                    tok.lits.truncate(lp);
                    tok.cmds.truncate(cp);
                    return Err(e);
                }
            };
            if t == 0 {
                tok.lits.truncate(lp);
                tok.cmds.truncate(cp);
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
                lp = tok.lits.len();
                cp = tok.cmds.len();
            } else {
                if let Err(e) = self.tables_opt(&mut b, t) {
                    tok.lits.truncate(lp);
                    tok.cmds.truncate(cp);
                    return Err(e);
                }
                match self.body(&mut b, tok, ring, lit_run, &mut lp, &mut cp) {
                    Ok(lr) => lit_run = lr,
                    Err(e) => {
                        tok.lits.truncate(lp);
                        tok.cmds.truncate(cp);
                        return Err(e);
                    }
                }
            }
            if last {
                tok.lits.truncate(lp);
                tok.cmds.truncate(cp);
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
fn reserve_stripe_at(
    lits: &mut Vec<u8>,
    lp: usize,
    cmds: &mut Vec<u32>,
    cp: usize,
) -> Result<(), Err> {
    if lits.capacity() - lp < STRIPE_LITS_RESERVE {
        lits.truncate(lp);
        lits.try_reserve(STRIPE_LITS_RESERVE).map_err(|_| OOM)?;
    }
    if cmds.capacity() - cp < STRIPE_CMDS_RESERVE {
        cmds.truncate(cp);
        cmds.try_reserve(STRIPE_CMDS_RESERVE).map_err(|_| OOM)?;
    }
    Ok(())
}

#[inline(always)]
fn copy16_u16(win: &mut [u16; RING_WIN_LEN], s: usize, d: usize) {
    let g = *win[s..].first_chunk::<16>().unwrap();
    *win[d..].first_chunk_mut::<16>().unwrap() = g;
}

#[cold]
#[inline(never)]
fn copy_ring_long(win: &mut [u16; RING_WIN_LEN], s: usize, dst_off: usize, len: usize) {
    let mut j = 64usize;
    while j < len {
        copy16_u16(win, s + j, dst_off + j);
        copy16_u16(win, s + j + 16, dst_off + j + 16);
        if j + 32 >= len {
            break;
        }
        copy16_u16(win, s + j + 32, dst_off + j + 32);
        copy16_u16(win, s + j + 48, dst_off + j + 48);
        j += 64;
    }
}

#[cold]
#[inline(never)]
fn copy_ring_short(win: &mut [u16; RING_WIN_LEN], dst_off: usize, dst: usize, len: usize) {
    debug_assert!((1..16).contains(&dst) && (3..=258).contains(&len));
    let source = dst_off - dst;
    if dst >= 8 {
        for j in (0..=256).step_by(8) {
            win.copy_within(source + j..source + j + 8, dst_off + j);
            if len <= j + 8 {
                break;
            }
        }
    } else if dst == 1 {
        let v = win[source];
        win[dst_off..dst_off + len].fill(v);
    } else {
        for j in 0..len {
            win[dst_off + j] = win[source + j];
        }
    }
}

#[repr(u8)]
enum FastExit {
    Eob,
    Rewind,
    NeedBuf,
    FlushCmd,
    SlowTail,
    InvalidLitLen,
    InvalidDist,
}

struct FastRegs {
    bb: u64,
    bc: u32,
    rem_in: usize,
    rem_ring: usize,
    rem_lits: usize,
    rem_cmds: usize,
    lit_run: u32,
    pending_cmd: u32,
}

#[inline(never)]
fn body_fast(
    tables: &[u32; TABLES_LEN],
    mut inp: &[u8],
    mut ring: &mut [u16],
    mut lits: &mut [u8],
    mut cmds: &mut [u32],
    regs: &mut FastRegs,
) -> FastExit {
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;
    let (mut bb, mut bc) = (regs.bb, regs.bc);
    // Live literal run is `lit_off.wrapping_sub(lits.len() as u32)`.
    let mut lit_off: u32 = regs.lit_run.wrapping_add(lits.len() as u32);

    macro_rules! consume {
        ($x:expr) => {{
            bb = bb.wrapping_shr($x);
            bc = bc.wrapping_sub($x);
        }};
    }
    macro_rules! refill {
        () => {{
            let w: [u8; 8] = inp[..8].try_into().unwrap();
            bb |= u64::from_le_bytes(w).wrapping_shl(bc);
            let adv_b = (7 - ((bc >> 3) & 7)) as usize;
            bc |= 56;
            inp = &inp[adv_b..];
        }};
    }

    if inp.len() < 31 {
        regs.rem_in = inp.len();
        regs.rem_ring = ring.len();
        regs.rem_lits = lits.len();
        regs.rem_cmds = cmds.len();
        return FastExit::SlowTail;
    }
    if ring.len() < RING_WIN_LEN {
        regs.rem_in = inp.len();
        regs.rem_ring = ring.len();
        regs.rem_lits = lits.len();
        regs.rem_cmds = cmds.len();
        return FastExit::Rewind;
    }
    if lits.len() < 8 || cmds.is_empty() {
        regs.rem_in = inp.len();
        regs.rem_ring = ring.len();
        regs.rem_lits = lits.len();
        regs.rem_cmds = cmds.len();
        return FastExit::NeedBuf;
    }
    if (bc & 0xff) < 56 {
        refill!();
    }
    let mut e = tables[(bb & LM) as usize];
    let exit = 'fast: loop {
        if ring.len() < RING_WIN_LEN {
            break FastExit::Rewind;
        }
        if inp.len() < 31 {
            break FastExit::SlowTail;
        }
        if lits.len() < 8 {
            break FastExit::NeedBuf;
        }
        let win: &mut [u16; RING_WIN_LEN] = (&mut ring[..RING_WIN_LEN]).try_into().unwrap();
        let lwin: &mut [u8; 8] = (&mut lits[..8]).try_into().unwrap();
        let mut saved = bb;
        consume!(e);
        let mut adv = 0usize;
        if (e as i32) < 0 {
            let l = (e >> 16) as u8;
            e = tables[(bb & LM) as usize];
            saved = bb;
            consume!(e);
            lwin[0] = l;
            win[WINDOW] = l as u16;
            adv = 1;
            if (e as i32) < 0 {
                let l = (e >> 16) as u8;
                e = tables[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lwin[1] = l;
                win[WINDOW + 1] = l as u16;
                adv = 2;
                if (e as i32) < 0 {
                    let l = (e >> 16) as u8;
                    e = tables[(bb & LM) as usize];
                    refill!();
                    lwin[2] = l;
                    win[WINDOW + 2] = l as u16;
                    lits = &mut lits[3..];
                    ring = &mut ring[3..];
                    continue 'fast;
                }
                if (bc & 63) < 32 {
                    refill!();
                }
            }
        }
        let lm3: usize;
        if (e as i16) >= 0 {
            lm3 = ((e >> 16) & 0xff) as usize;
        } else if e & TEXTRA != 0 {
            lm3 = (((e >> 16) & 0x1ff) as usize + extra_dlen(saved, e)).min(255);
            refill!();
        } else if e & TSUB != 0 {
            refill!();
            let sub_idx =
                ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            if sub_idx >= LIT_ENOUGH {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::InvalidLitLen;
            }
            e = tables[sub_idx];
            saved = bb;
            consume!(e);
            if (e as i32) < 0 {
                let l = (e >> 16) as u8;
                e = tables[(bb & LM) as usize];
                refill!();
                lwin[adv] = l;
                win[WINDOW + adv] = l as u16;
                lits = &mut lits[adv + 1..];
                ring = &mut ring[adv + 1..];
                continue 'fast;
            }
            if e & TEXTRA != 0 {
                lm3 = (((e >> 16) & 0x1ff) as usize + extra_dlen(saved, e)).min(255);
            } else if e & TEOB != 0 {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::Eob;
            } else {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::InvalidLitLen;
            }
        } else if e & TEOB != 0 {
            lits = &mut lits[adv..];
            ring = &mut ring[adv..];
            break FastExit::Eob;
        } else {
            lits = &mut lits[adv..];
            ring = &mut ring[adv..];
            break FastExit::InvalidLitLen;
        }

        let mut d = tables[DIST_OFF + (bb & DM) as usize];
        if (d as i16) < 0 {
            if d & SUB == 0 {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::InvalidDist;
            }
            refill!();
            consume!(DB);
            let sub_off =
                ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
            if sub_off >= DIST_ENOUGH {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::InvalidDist;
            }
            d = tables[DIST_OFF + sub_off];
            if (d as i16) < 0 {
                lits = &mut lits[adv..];
                ring = &mut ring[adv..];
                break FastExit::InvalidDist;
            }
        }
        let dsaved = bb;
        consume!(d);
        let dst_m1 = (d >> 16) as usize + extra_fast(dsaved, d);
        e = tables[(bb & LM) as usize];
        refill!();
        let dst_off = WINDOW + adv;
        let dm16 = dst_m1.wrapping_sub(15);
        if dm16 <= WINDOW - 16 {
            let s = (WINDOW - 16 - dm16) + adv;
            copy16_u16(win, s, dst_off);
            copy16_u16(win, s + 16, dst_off + 16);
            copy16_u16(win, s + 32, dst_off + 32);
            copy16_u16(win, s + 48, dst_off + 48);
            if lm3 > 61 {
                copy_ring_long(win, s, dst_off, lm3 + 3);
            }
        } else {
            copy_ring_short(win, dst_off, dst_m1 + 1, lm3 + 3);
        }
        lits = &mut lits[adv..];
        ring = &mut ring[adv + lm3 + 3..];
        let run = lit_off.wrapping_sub(lits.len() as u32);
        if run <= MAX_LIT_RUN {
            cmds[0] = (run << 23) | ((lm3 as u32) << 15) | (dst_m1 as u32);
            cmds = &mut cmds[1..];
            lit_off = lits.len() as u32;
            if cmds.is_empty() {
                break FastExit::NeedBuf;
            }
            continue 'fast;
        } else {
            regs.pending_cmd = ((lm3 as u32) << 15) | (dst_m1 as u32);
            break FastExit::FlushCmd;
        }
    };
    regs.bb = bb;
    regs.bc = bc & 63;
    regs.rem_in = inp.len();
    regs.rem_ring = ring.len();
    regs.rem_lits = lits.len();
    regs.rem_cmds = cmds.len();
    regs.lit_run = lit_off.wrapping_sub(lits.len() as u32);
    exit
}

impl TokenDecoder {
    #[inline(never)]
    fn body(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
        lp_ref: &mut usize,
        cp_ref: &mut usize,
    ) -> Result<u32, Err> {
        let tables: &[u32; TABLES_LEN] = &self.tables;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let rewind_at = ring.rewind_at;
        let mut o = ring.o;
        let mut retired = ring.total_out - (o - WINDOW);
        let buf = &mut ring.buf;
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;
        let mut lp = *lp_ref;
        let mut cp = *cp_ref;

        if lits.capacity() - lp < STRIPE_LITS_RESERVE || cmds.capacity() - cp < STRIPE_CMDS_RESERVE
        {
            reserve_stripe_at(lits, lp, cmds, cp)?;
        }

        let ended = loop {
            if lits.len() < lp + 8 {
                let target = (lp + LITS_CHUNK).min(lits.capacity());
                if target < lp + 8 {
                    break false;
                }
                lits.resize(target, 0);
            }
            if cmds.len() < cp + 1 {
                let target = (cp + CMDS_CHUNK).min(cmds.capacity());
                if target < cp + 1 {
                    break false;
                }
                cmds.resize(target, 0);
            }
            if let (Some(inp_tail), Some(ring_tail)) = (
                inp.get(pos..),
                buf.get_mut(o - WINDOW..rewind_at + LIN_OUT_MARGIN),
            ) {
                let orig_in = inp_tail.len();
                let orig_ring = ring_tail.len();
                let lits_tail = &mut lits[lp..];
                let orig_lits = lits_tail.len();
                let cmds_tail = &mut cmds[cp..];
                let orig_cmds = cmds_tail.len();
                let mut regs = FastRegs {
                    bb,
                    bc,
                    rem_in: orig_in,
                    rem_ring: orig_ring,
                    rem_lits: orig_lits,
                    rem_cmds: orig_cmds,
                    lit_run,
                    pending_cmd: 0,
                };
                let exit = body_fast(tables, inp_tail, ring_tail, lits_tail, cmds_tail, &mut regs);
                pos += orig_in - regs.rem_in;
                o += orig_ring - regs.rem_ring;
                lp += orig_lits - regs.rem_lits;
                cp += orig_cmds - regs.rem_cmds;
                bb = regs.bb;
                bc = regs.bc;
                lit_run = regs.lit_run;
                match exit {
                    FastExit::Eob => break true,
                    FastExit::SlowTail => break false,
                    FastExit::NeedBuf => {}
                    FastExit::FlushCmd => {
                        cmds.truncate(cp);
                        lit_run = flush_lits(cmds, lit_run);
                        cmds.push((lit_run << 23) | regs.pending_cmd);
                        cp = cmds.len();
                        lit_run = 0;
                    }
                    FastExit::InvalidLitLen => {
                        *lp_ref = lp;
                        *cp_ref = cp;
                        return Err("invalid literal/length code");
                    }
                    FastExit::InvalidDist => {
                        *lp_ref = lp;
                        *cp_ref = cp;
                        return Err("invalid distance code");
                    }
                    FastExit::Rewind => {
                        retired += o - WINDOW;
                        buf.copy_within(o - WINDOW..o, 0);
                        o = WINDOW;
                        if lits.capacity() - lp < STRIPE_LITS_RESERVE
                            || cmds.capacity() - cp < STRIPE_CMDS_RESERVE
                        {
                            reserve_stripe_at(lits, lp, cmds, cp)?;
                        }
                    }
                }
            } else {
                break false;
            }
        };

        if ended {
            *lp_ref = lp;
            *cp_ref = cp;
            ring.o = o;
            ring.total_out = retired + (o - WINDOW);
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(lit_run);
        }

        lits.truncate(lp);
        cmds.truncate(cp);
        loop {
            if o >= rewind_at {
                retired += o - WINDOW;
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
                if lits.capacity() - lits.len() < STRIPE_LITS_RESERVE
                    || cmds.capacity() - cmds.len() < STRIPE_CMDS_RESERVE
                {
                    reserve_stripe_at(lits, lits.len(), cmds, cmds.len())?;
                }
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = tables[(bb & LM) as usize];
            if (e as i32) < 0 {
                let consume = e & 0x3f;
                bb >>= consume;
                bc -= consume;
                let l0 = (e >> 16) as u8;
                lits.push(l0);
                buf[o] = l0 as u16;
                o += 1;
                lit_run += 1;
                continue;
            }
            let lm3: usize;
            if (e as i16) >= 0 {
                let consume = e & 0x3f;
                bb >>= consume;
                bc -= consume;
                lm3 = ((e >> 16) & 0xff) as usize;
            } else {
                if e & TSUB != 0 {
                    let consume = e & 0x3f;
                    bb >>= consume;
                    bc -= consume;
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    if sub_idx >= LIT_ENOUGH {
                        return Err("invalid literal/length code");
                    }
                    e = tables[sub_idx];
                    if (e as i32) < 0 {
                        let consume = e & 0x3f;
                        bb >>= consume;
                        bc -= consume;
                        let l0 = (e >> 16) as u8;
                        lits.push(l0);
                        buf[o] = l0 as u16;
                        o += 1;
                        lit_run += 1;
                        continue;
                    }
                }
                if e & TEXTRA != 0 {
                    let saved = bb;
                    let consume = e & 0x3f;
                    bb >>= consume;
                    bc -= consume;
                    lm3 = (((e >> 16) & 0x1ff) as usize + extra(saved, e)).min(255);
                } else if e & TEOB != 0 {
                    let consume = e & 0x3f;
                    bb >>= consume;
                    bc -= consume;
                    break;
                } else {
                    return Err("invalid literal/length code");
                }
            }
            if bc < 32 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut d = tables[DIST_OFF + (bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let sub_off =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                if sub_off >= DIST_ENOUGH {
                    return Err("invalid distance code");
                }
                d = tables[DIST_OFF + sub_off];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst_m1 = (d >> 16) as usize + extra(saved, d);
            if dst_m1 >= WINDOW {
                return Err("distance too far back");
            }
            let dst = dst_m1 + 1;
            let len = lm3 + 3;
            for t in o..o + len {
                buf[t] = buf[t - dst];
            }
            o += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | ((lm3 as u32) << 15) | (dst_m1 as u32));
            lit_run = 0;
        }
        *lp_ref = lits.len();
        *cp_ref = cmds.len();
        ring.o = o;
        ring.total_out = retired + (o - WINDOW);
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(lit_run)
    }
}
