//! Ultra-lean non-speculative tokens-only Huffman producer and direct `u8` replay kernels.
//!
//! 100% safe Rust (`#![forbid(unsafe_code)]` in crate root).
//! Zero `RingLinear`, zero `u16` markers, zero match copying in producer, zero block finder.

pub type Err = &'static str;

pub const WINDOW: usize = 32768;
pub const COPY_WIN: usize = 288;
pub const OUT_MARGIN: usize = 258 + 64; // 322

pub const DEFAULT_CMDS_CAP: usize = 16384; // 64 KiB cmds
pub const DEFAULT_LITS_CAP: usize = 65536; // 64 KiB lits (fits max RFC 1951 stored block 65,535 B!)

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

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

fn build_slow<F: Fn(usize, u32) -> u32>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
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
    let main = 1usize << bits;
    table[..main].fill(INVALID);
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
        if l as u32 > bits {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for p in 0..main {
        if prefix_max[p] != 0 {
            let sb = prefix_max[p] as u32 - bits;
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(INVALID);
            table[p] = EXC | SUB | ((end as u32) << 16) | (sb << 8) | bits;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= bits {
            let e = entry(s, l);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = entry(s, l - bits);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> bits) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - bits);
            }
        }
    }
    Ok(())
}

#[inline(always)]
fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<(), Err> {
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
        return build_slow(table, lens, bits, entry);
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 || min_len as u32 > bits {
        return build_slow(table, lens, bits, entry);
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
    let main = 1usize << bits;
    let mut len = min_len;
    let mut cur_end = 1usize << len;
    let mut cw = 0usize;
    let mut i = 0usize;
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

pub struct Bits<'a> {
    pub inp: &'a [u8],
    pub pos: usize,
    pub bb: u64,
    pub bc: u32,
}

impl<'a> Bits<'a> {
    #[inline(always)]
    pub fn new(inp: &'a [u8], start: usize) -> Self {
        Self {
            inp,
            pos: start,
            bb: 0,
            bc: 0,
        }
    }

    #[inline(always)]
    pub fn refill(&mut self) -> Result<(), Err> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    pub fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    pub fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }

    #[inline(always)]
    pub fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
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

#[inline(always)]
fn flush_lits_vec(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | n);
        lit_run -= n;
    }
    lit_run
}

/// Pre-sized L2-resident token slab emitted by Producer (Core 0) and consumed by Replay+CRC (Core 1).
/// Default size: 16K `cmds` (`64 KiB`) + `64 KiB` `lits` = `128 KiB` total (fits in 256 KiB L2).
pub struct TokenSlab {
    pub lits: Vec<u8>,
    pub cmds: Vec<u32>,
    pub lits_len: usize,
    pub cmds_len: usize,
    pub out_len: usize,
    pub is_stored: bool,
    pub member_end: bool,
    pub expect_crc: u32,
    pub expect_isize: u32,
}

impl TokenSlab {
    pub fn new(lits_cap: usize, cmds_cap: usize) -> Self {
        Self {
            lits: vec![0u8; lits_cap],
            cmds: vec![0u32; cmds_cap],
            lits_len: 0,
            cmds_len: 0,
            out_len: 0,
            is_stored: false,
            member_end: false,
            expect_crc: 0,
            expect_isize: 0,
        }
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.lits_len = 0;
        self.cmds_len = 0;
        self.out_len = 0;
        self.is_stored = false;
        self.member_end = false;
        self.expect_crc = 0;
        self.expect_isize = 0;
    }
}

/// Corpus-level token statistics collected during CP1 profiling.
#[derive(Clone, Debug, Default)]
pub struct TokenStats {
    pub raw_bytes: usize,
    pub blocks: usize,
    pub fixed_blocks: usize,
    pub dyn_blocks: usize,
    pub stored_blocks: usize,
    pub stored_bytes: usize,
    pub lits_bytes: usize,
    pub cmds_count: usize,
    pub lit_only_cmds: usize,
    pub match_cmds: usize,
    pub match_bytes: usize,
    pub short_matches_lt8: usize,
    pub med_matches_8_31: usize,
    pub long_matches_ge32: usize,
    pub dist_1: usize,
    pub dist_2_7: usize,
    pub dist_8_31: usize,
    pub dist_ge32: usize,
    pub sum_dist: u64,
    pub sum_lit_run: u64,
}

/// Ultra-lean tokens-only Huffman parser (Core 0).
pub struct TokensOnlyParser {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for TokensOnlyParser {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

pub enum BodyStop {
    End {
        lit_run: u32,
        out_len: usize,
        lp: usize,
        cp: usize,
    },
    SlabFull {
        lit_run: u32,
        out_len: usize,
        lp: usize,
        cp: usize,
    },
}

impl TokensOnlyParser {
    #[inline(never)]
    pub fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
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

    /// Variant A (CP1 comparison): per-symbol `Vec::push` tokens-only body.
    #[inline(never)]
    pub fn body_tokens_only_vec(
        &self,
        b: &mut Bits<'_>,
        lits: &mut Vec<u8>,
        cmds: &mut Vec<u32>,
        mut lit_run: u32,
        mut total_out: usize,
    ) -> Result<(u32, usize), Err> {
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
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l0);
                    lit_run += 1;
                    total_out += 1;
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        lits.push(l1);
                        lit_run += 1;
                        total_out += 1;
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            lits.push(l2);
                            lit_run += 1;
                            total_out += 1;
                            continue 'fast;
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
                        lit_run += 1;
                        total_out += 1;
                        continue 'fast;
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
                if dst == 0 || dst > total_out {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                total_out += len;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits_vec(cmds, lit_run);
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                continue 'fast;
            }
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, total_out));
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
                lits.push((e >> 16) as u8);
                lit_run += 1;
                total_out += 1;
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
            if dst == 0 || dst > total_out {
                return Err("distance too far back");
            }
            total_out += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits_vec(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lit_run, total_out))
    }

    /// Variant B (BCE-hardened): pre-sized slice-backed tokens-only producer using `get_mut`
    /// fixed-window proof so LLVM eliminates hot-loop slice-index panics completely.
    /// Zero `Vec::push`, zero `RingLinear`, zero `u16`, zero `unsafe`.
    #[inline(never)]
    pub fn body_tokens_only_slab(
        &self,
        b: &mut Bits<'_>,
        lits: &mut [u8],
        cmds: &mut [u32],
        mut lp: usize,
        mut cp: usize,
        mut lit_run: u32,
        mut total_out: usize,
    ) -> Result<BodyStop, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        let lits_safe = lits.len().saturating_sub(4);
        let cmds_safe = cmds.len().saturating_sub(4);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        macro_rules! refill {
            () => {{
                let Some(w) = inp.get(pos..pos + 8) else {
                    break None;
                };
                if let Ok(arr) = <[u8; 8]>::try_from(w) {
                    bb |= u64::from_le_bytes(arr).wrapping_shl(bc);
                    pos += (7 - ((bc >> 3) & 7)) as usize;
                    bc |= 56;
                } else {
                    break None;
                }
            }};
        }
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_sub($x);
            }};
        }

        let fast_res: Option<bool> = if pos > in_end || lp >= lits_safe || cp >= cmds_safe {
            None
        } else {
            if (bc & 0xff) < 56 {
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end {
                    break None;
                }
                let (Some(ls), Some(cs)) = (
                    lits.get_mut(lp..lp + 4)
                        .and_then(|s| <&mut [u8; 4]>::try_from(s).ok()),
                    cmds.get_mut(cp..cp + 4)
                        .and_then(|s| <&mut [u32; 4]>::try_from(s).ok()),
                ) else {
                    // `e` was peeked from `bb` and NOT consumed; resume cleanly on next slab.
                    break Some(false);
                };
                let mut saved = bb;
                consume!(e);
                let mut li = 0usize;
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            ls[0] = l0;
                            ls[1] = l1;
                            ls[2] = l2;
                            lp += 3;
                            lit_run += 3;
                            total_out += 3;
                            continue 'fast;
                        }
                        ls[0] = l0;
                        ls[1] = l1;
                        li = 2;
                        lp += 2;
                        lit_run += 2;
                        total_out += 2;
                    } else {
                        ls[0] = l0;
                        li = 1;
                        lp += 1;
                        lit_run += 1;
                        total_out += 1;
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break Some(true);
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
                        ls[li] = l;
                        lp += 1;
                        lit_run += 1;
                        total_out += 1;
                        continue 'fast;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            break Some(true);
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
                if dst == 0 || dst > total_out {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                total_out += len;
                if lit_run > MAX_LIT_RUN {
                    let n = lit_run.min(MAX_LIT_ONLY);
                    cs[0] = LIT_ONLY_TAG | n;
                    lit_run -= n;
                    if lit_run > MAX_LIT_RUN {
                        let n2 = lit_run.min(MAX_LIT_ONLY);
                        cs[1] = LIT_ONLY_TAG | n2;
                        lit_run -= n2;
                        cs[2] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                        cp += 3;
                    } else {
                        cs[1] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                        cp += 2;
                    }
                } else {
                    cs[0] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                    cp += 1;
                }
                lit_run = 0;
                continue 'fast;
            }
        };

        bc &= 0xff;
        if let Some(is_end) = fast_res {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return if is_end {
                Ok(BodyStop::End {
                    lit_run,
                    out_len: total_out,
                    lp,
                    cp,
                })
            } else {
                Ok(BodyStop::SlabFull {
                    lit_run,
                    out_len: total_out,
                    lp,
                    cp,
                })
            };
        }

        // Checked tail loop (near end of compressed input).
        loop {
            if lp >= lits_safe || cp >= cmds_safe {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::SlabFull {
                    lit_run,
                    out_len: total_out,
                    lp,
                    cp,
                });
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
                lits[lp] = (e >> 16) as u8;
                lp += 1;
                lit_run += 1;
                total_out += 1;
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
            if dst == 0 || dst > total_out {
                return Err("distance too far back");
            }
            total_out += len;
            if lit_run > MAX_LIT_RUN {
                let n = lit_run.min(MAX_LIT_ONLY);
                cmds[cp] = LIT_ONLY_TAG | n;
                cp += 1;
                lit_run -= n;
                if lit_run > MAX_LIT_RUN {
                    let n2 = lit_run.min(MAX_LIT_ONLY);
                    cmds[cp] = LIT_ONLY_TAG | n2;
                    cp += 1;
                    lit_run -= n2;
                }
            }
            cmds[cp] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
            cp += 1;
            lit_run = 0;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(BodyStop::End {
            lit_run,
            out_len: total_out,
            lp,
            cp,
        })
    }

    /// Parse an entire deflate stream into a Vec of `TokenSlab`s (for CP1 isolated producer &
    /// consumer Cachegrind measurements and exact token stats).
    pub fn parse_all_to_slabs(
        &mut self,
        inp: &[u8],
        start: usize,
        lits_cap: usize,
        cmds_cap: usize,
        collect_stats: bool,
    ) -> Result<(Vec<TokenSlab>, usize, TokenStats), Err> {
        let mut b = Bits::new(inp, start);
        let mut slabs = Vec::new();
        let mut cur = TokenSlab::new(lits_cap, cmds_cap);
        let mut total_out = 0usize;
        let mut st = TokenStats::default();
        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            st.blocks += 1;
            if t == 0 {
                st.stored_blocks += 1;
                b.align();
                let p = b.byte_pos();
                let h = inp.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                if cur.lits_len > 0 || cur.cmds_len > 0 {
                    slabs.push(cur);
                    cur = TokenSlab::new(lits_cap, cmds_cap);
                }
                if cur.lits.len() < len {
                    cur.lits.resize(len, 0);
                }
                cur.lits[..len].copy_from_slice(src);
                cur.lits_len = len;
                cur.out_len = len;
                cur.is_stored = true;
                slabs.push(cur);
                cur = TokenSlab::new(lits_cap, cmds_cap);
                total_out += len;
                st.stored_bytes += len;
                b = Bits::new(inp, p + 4 + len);
            } else {
                if t == 1 {
                    st.fixed_blocks += 1;
                } else {
                    st.dyn_blocks += 1;
                }
                self.tables(&mut b, t)?;
                let mut lit_run = 0u32;
                let mut slab_start_out = total_out;
                loop {
                    match self.body_tokens_only_slab(
                        &mut b,
                        &mut cur.lits,
                        &mut cur.cmds,
                        cur.lits_len,
                        cur.cmds_len,
                        lit_run,
                        total_out,
                    )? {
                        BodyStop::End {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            break;
                        }
                        BodyStop::SlabFull {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            let mut rem = lr;
                            while rem > 0 {
                                let n = rem.min(MAX_LIT_ONLY);
                                cur.cmds[cp_end] = LIT_ONLY_TAG | n;
                                cp_end += 1;
                                rem -= n;
                            }
                            cur.lits_len = lp;
                            cur.cmds_len = cp_end;
                            cur.out_len += out_len - slab_start_out;
                            total_out = out_len;
                            slabs.push(cur);
                            cur = TokenSlab::new(lits_cap, cmds_cap);
                            lit_run = 0;
                            slab_start_out = total_out;
                        }
                    }
                }
            }
            if last {
                b.align();
                if cur.lits_len > 0 || cur.cmds_len > 0 {
                    slabs.push(cur);
                }
                st.raw_bytes = total_out;
                if collect_stats {
                    for s in &slabs {
                        if s.is_stored {
                            continue;
                        }
                        st.lits_bytes += s.lits_len;
                        st.cmds_count += s.cmds_len;
                        for &cmd in &s.cmds[..s.cmds_len] {
                            if cmd >= LIT_ONLY_TAG {
                                st.lit_only_cmds += 1;
                                st.sum_lit_run += (cmd & MAX_LIT_ONLY) as u64;
                            } else {
                                let lr = (cmd >> 23) as u64;
                                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                                let dist = ((cmd & 0x7FFF) + 1) as usize;
                                st.match_cmds += 1;
                                st.sum_lit_run += lr;
                                st.match_bytes += len;
                                st.sum_dist += dist as u64;
                                if len < 8 {
                                    st.short_matches_lt8 += 1;
                                } else if len < 32 {
                                    st.med_matches_8_31 += 1;
                                } else {
                                    st.long_matches_ge32 += 1;
                                }
                                if dist == 1 {
                                    st.dist_1 += 1;
                                } else if dist < 8 {
                                    st.dist_2_7 += 1;
                                } else if dist < 32 {
                                    st.dist_8_31 += 1;
                                } else {
                                    st.dist_ge32 += 1;
                                }
                            }
                        }
                    }
                }
                return Ok((slabs, b.byte_pos(), st));
            }
        }
    }

    /// Producer-only pass reusing a single slab (for CP1 steady-state L2 residency probe).
    #[inline(never)]
    pub fn parse_stream_reuse_slab(
        &mut self,
        inp: &[u8],
        start: usize,
        slab: &mut TokenSlab,
    ) -> Result<(usize, usize, u64), Err> {
        let mut b = Bits::new(inp, start);
        let mut total_out = 0usize;
        let mut checksum = 0u64;
        let mut flushes = 0usize;
        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                let h = inp.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                checksum = checksum.wrapping_add(src.len() as u64);
                total_out += len;
                flushes += 1;
                b = Bits::new(inp, p + 4 + len);
            } else {
                self.tables(&mut b, t)?;
                let mut lit_run = 0u32;
                loop {
                    match self.body_tokens_only_slab(
                        &mut b,
                        &mut slab.lits,
                        &mut slab.cmds,
                        slab.lits_len,
                        slab.cmds_len,
                        lit_run,
                        total_out,
                    )? {
                        BodyStop::End {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            if lr > 0 {
                                slab.cmds[cp_end] = LIT_ONLY_TAG | lr;
                                cp_end += 1;
                            }
                            slab.lits_len = lp;
                            slab.cmds_len = cp_end;
                            total_out = out_len;
                            break;
                        }
                        BodyStop::SlabFull {
                            lit_run: lr,
                            out_len,
                            lp,
                            cp,
                        } => {
                            let mut cp_end = cp;
                            if lr > 0 {
                                slab.cmds[cp_end] = LIT_ONLY_TAG | lr;
                                cp_end += 1;
                            }
                            checksum = checksum.wrapping_add(lp as u64 + cp_end as u64);
                            slab.lits_len = 0;
                            slab.cmds_len = 0;
                            lit_run = 0;
                            total_out = out_len;
                            flushes += 1;
                        }
                    }
                }
            }
            if last {
                b.align();
                checksum = checksum.wrapping_add(slab.lits_len as u64 + slab.cmds_len as u64);
                return Ok((total_out, b.byte_pos(), checksum ^ (flushes as u64)));
            }
        }
    }

    /// Producer-only pass using `Vec::push` (CP1 ablation vs pre-sized slab).
    #[inline(never)]
    pub fn parse_stream_vec(
        &mut self,
        inp: &[u8],
        start: usize,
        lits: &mut Vec<u8>,
        cmds: &mut Vec<u32>,
    ) -> Result<(usize, usize), Err> {
        lits.clear();
        cmds.clear();
        let mut b = Bits::new(inp, start);
        let mut total_out = 0usize;
        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                let h = inp.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err("stored length mismatch");
                }
                let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                lits.extend_from_slice(src);
                let mut rem = len as u32;
                while rem > 0 {
                    let n = rem.min(MAX_LIT_ONLY);
                    cmds.push(LIT_ONLY_TAG | n);
                    rem -= n;
                }
                total_out += len;
                b = Bits::new(inp, p + 4 + len);
            } else {
                self.tables(&mut b, t)?;
                let (lr, out_len) =
                    self.body_tokens_only_vec(&mut b, lits, cmds, 0, total_out)?;
                total_out = out_len;
                let rem = flush_lits_vec(cmds, lr);
                if rem > 0 {
                    cmds.push(LIT_ONLY_TAG | rem);
                }
            }
            if last {
                b.align();
                return Ok((total_out, b.byte_pos()));
            }
        }
    }
}

/// Rolling L2-resident `u8` replay window + stripe-fused CRC-32 + optional `Write` sink (Core 1).
pub struct ReplayWindow {
    buf: Vec<u8>,
    rewind_at: usize,
    o: usize,
    hashed: usize,
    hist_len: usize,
    pub total_out: usize,
    pub hasher: crc32fast::Hasher,
}

impl ReplayWindow {
    pub fn new(stripe_cap: usize) -> Self {
        let cap = stripe_cap.max(65536);
        let rewind_at = WINDOW + cap;
        Self {
            buf: vec![0u8; rewind_at + OUT_MARGIN],
            rewind_at,
            o: WINDOW,
            hashed: WINDOW,
            hist_len: 0,
            total_out: 0,
            hasher: crc32fast::Hasher::new(),
        }
    }

    #[inline(always)]
    pub fn reset_member(&mut self) {
        self.o = WINDOW;
        self.hashed = WINDOW;
        self.hist_len = 0;
        self.total_out = 0;
        self.hasher = crc32fast::Hasher::new();
    }

    #[inline(always)]
    pub fn flush_sink<W: std::io::Write>(&mut self, sink: &mut W) -> Result<(), Err> {
        if self.o > self.hashed {
            let stripe = &self.buf[self.hashed..self.o];
            self.hasher.update(stripe);
            sink.write_all(stripe).map_err(|_| "sink write failed")?;
            self.hashed = self.o;
        }
        Ok(())
    }

    #[inline(always)]
    pub fn flush_hash(&mut self) {
        if self.o > self.hashed {
            self.hasher.update(&self.buf[self.hashed..self.o]);
            self.hashed = self.o;
        }
    }

    #[inline(always)]
    fn rewind_sink<W: std::io::Write>(&mut self, sink: &mut W) -> Result<(), Err> {
        if self.o >= self.rewind_at {
            self.flush_sink(sink)?;
            self.buf.copy_within(self.o - WINDOW..self.o, 0);
            self.o = WINDOW;
            self.hashed = WINDOW;
        }
        Ok(())
    }

    #[inline(never)]
    pub fn replay_slab_bce_crc(&mut self, slab: &TokenSlab) -> Result<(), Err> {
        let mut sink = std::io::sink();
        self.replay_slab_bce_crc_sink_inner::<false, _>(slab, &mut sink)
    }

    #[inline(never)]
    pub fn replay_slab_bce_crc_sink<W: std::io::Write>(
        &mut self,
        slab: &TokenSlab,
        sink: &mut W,
    ) -> Result<(), Err> {
        self.replay_slab_bce_crc_sink_inner::<true, _>(slab, sink)
    }

    #[inline(always)]
    fn replay_slab_bce_crc_sink_inner<const DO_SINK: bool, W: std::io::Write>(
        &mut self,
        slab: &TokenSlab,
        sink: &mut W,
    ) -> Result<(), Err> {
        if slab.is_stored {
            let src = &slab.lits[..slab.lits_len];
            let mut rem = src;
            while !rem.is_empty() {
                if DO_SINK {
                    self.rewind_sink(sink)?;
                } else if self.o >= self.rewind_at {
                    self.flush_hash();
                    self.buf.copy_within(self.o - WINDOW..self.o, 0);
                    self.o = WINDOW;
                    self.hashed = WINDOW;
                }
                let room = self.rewind_at - self.o;
                let n = rem.len().min(room);
                self.buf[self.o..self.o + n].copy_from_slice(&rem[..n]);
                self.o += n;
                self.hist_len = (self.hist_len + n).min(WINDOW);
                self.total_out += n;
                rem = &rem[n..];
            }
            return Ok(());
        }
        let lits = &slab.lits[..slab.lits_len];
        let cmds = &slab.cmds[..slab.cmds_len];
        let lits_len = lits.len();
        let mut lp = 0usize;
        let mut ci = 0usize;
        let rewind_at = self.rewind_at;
        let mut o = self.o;
        let mut hist_len = self.hist_len;
        let mut hashed = self.hashed;

        macro_rules! maybe_rewind {
            () => {{
                if o >= rewind_at {
                    if o > hashed {
                        let stripe = &self.buf[hashed..o];
                        self.hasher.update(stripe);
                        if DO_SINK {
                            sink.write_all(stripe).map_err(|_| "sink write failed")?;
                        }
                    }
                    self.buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                    hashed = WINDOW;
                }
            }};
        }

        while ci < cmds.len() {
            maybe_rewind!();
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 && lp + 8 <= lits_len && o + lit_run < rewind_at {
                    let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    let dw: &mut [u8; 8] = (&mut self.buf[o..o + 8]).try_into().unwrap();
                    *dw = *lw;
                    lp += lit_run;
                    o += lit_run;
                    hist_len = (hist_len + lit_run).min(WINDOW);
                } else if lit_run > 0 {
                    if lp + lit_run > lits_len {
                        return Err("token lits overrun");
                    }
                    let mut rem = &lits[lp..lp + lit_run];
                    lp += lit_run;
                    while !rem.is_empty() {
                        maybe_rewind!();
                        let n = rem.len().min(rewind_at - o);
                        self.buf[o..o + n].copy_from_slice(&rem[..n]);
                        o += n;
                        hist_len = (hist_len + n).min(WINDOW);
                        rem = &rem[n..];
                    }
                }
                maybe_rewind!();
                if dist > hist_len {
                    return Err("distance too far back");
                }
                let s = o - dist;
                let (hist, tail) = self.buf.split_at_mut(o);
                let dest: &mut [u8; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
                copy_match_bce(hist, s, dist, dest, len);
                o += len;
                hist_len = (hist_len + len).min(WINDOW);
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if lp + n > lits_len {
                    return Err("token lits overrun");
                }
                let mut rem = &lits[lp..lp + n];
                lp += n;
                while !rem.is_empty() {
                    maybe_rewind!();
                    let take = rem.len().min(rewind_at - o);
                    self.buf[o..o + take].copy_from_slice(&rem[..take]);
                    o += take;
                    hist_len = (hist_len + take).min(WINDOW);
                    rem = &rem[take..];
                }
            }
        }
        if lp != lits_len {
            return Err("token lits mismatch");
        }
        self.total_out += slab.out_len;
        self.o = o;
        self.hashed = hashed;
        self.hist_len = hist_len;
        Ok(())
    }

    pub fn finish_member_sink<W: std::io::Write>(
        &mut self,
        sink: &mut W,
    ) -> Result<(u32, usize), Err> {
        self.flush_sink(sink)?;
        let crc = self.hasher.clone().finalize();
        let len = self.total_out;
        self.reset_member();
        Ok((crc, len))
    }

    pub fn finalize(mut self) -> (u32, usize) {
        self.flush_hash();
        (self.hasher.finalize(), self.total_out)
    }
}

/// Safe 32-byte AVX2 `vmovdqu` match copy kernel (shared by `ReplayWindow` and `fresh` replay).
#[inline(always)]
pub fn copy_match_bce(hist: &[u8], s: usize, dist: usize, dest: &mut [u8; COPY_WIN], len: usize) {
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
                        let da: &mut [u8; 32] =
                            (&mut dest[filled..filled + 32]).try_into().unwrap();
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
                let h_n = (dst_rem(dist, filled)).min(step);
                dest[filled..filled + h_n].copy_from_slice(&hist[s + filled..s + filled + h_n]);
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
}

#[inline(always)]
fn dst_rem(dist: usize, filled: usize) -> usize {
    dist - filled
}

/// Replay a slab directly into a growing `Vec<u8>` (for `fresh` mode — zero extra copy!).
#[inline(never)]
pub fn replay_slab_into_vec(
    slab: &TokenSlab,
    out: &mut Vec<u8>,
    member_start: usize,
    hasher: &mut crc32fast::Hasher,
    hashed: &mut usize,
) -> Result<(), Err> {
    if slab.is_stored {
        let src = &slab.lits[..slab.lits_len];
        out.extend_from_slice(src);
        if out.len() - *hashed >= 65536 {
            hasher.update(&out[*hashed..]);
            *hashed = out.len();
        }
        return Ok(());
    }
    let need = out.len() + slab.out_len + OUT_MARGIN;
    if out.capacity() < need {
        out.reserve(need.saturating_sub(out.len()).max(out.len()));
    }
    let start_len = out.len();
    out.resize(start_len + slab.out_len + OUT_MARGIN, 0);
    let mut o = start_len;
    let lits = &slab.lits[..slab.lits_len];
    let cmds = &slab.cmds[..slab.cmds_len];
    let lits_len = lits.len();
    let mut lp = 0usize;
    let end_limit = start_len + slab.out_len;

    for &cmd in cmds {
        if cmd < LIT_ONLY_TAG {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run <= 8 && lp + 8 <= lits_len {
                let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                *dw = *lw;
            } else if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > end_limit {
                    out.truncate(start_len);
                    return Err("token lits overrun");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
            }
            lp += lit_run;
            o += lit_run;
            if dist > o - member_start || o + len > end_limit {
                out.truncate(start_len);
                return Err("distance too far back");
            }
            let s = o - dist;
            let (hist, tail) = out.split_at_mut(o);
            let dest: &mut [u8; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
            copy_match_bce(hist, s, dist, dest, len);
            o += len;
        } else {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > end_limit {
                out.truncate(start_len);
                return Err("token lits overrun");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        }
        if o - *hashed >= 65536 {
            hasher.update(&out[*hashed..o]);
            *hashed = o;
        }
    }
    if lp != lits_len || o != end_limit {
        out.truncate(start_len);
        return Err("token slab length mismatch");
    }
    out.truncate(end_limit);
    Ok(())
}
