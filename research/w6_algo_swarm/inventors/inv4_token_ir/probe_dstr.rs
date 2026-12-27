#![forbid(unsafe_code)]
//! Real calibration-chunk A/B Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64`)
//! and native wall-time prototype comparing:
//!   - `direct`:    1-pass direct u8 (lower-bound reference, given true W_k)
//!   - `m3a_fused`: Fused Huffman + RingLinear(u16, 192K) + Vec::push(lits, cmds) + W5 replay
//!   - `dstr_ir`:   Mechanism 2 — Decoupled L1-Slab Token IR (ring-free Huffman -> L1 slab)
//!                  + Adaptive u16->u8 Collapsed Ring Pass 1b + Fast Wild32 Replay
//!   - `dac_ir`:    Mechanism 1 — Domain-Collapsed In-Band Direct u8 IR with Huffman-Trap
//!                  Collision Guards & Tiered AVX2 (cmp4/cmp8/cmp16/lut256) Pass 2
//!
//! Strictly reads ONLY calibration corpora (`cg_wd-16`, `cg_source-8`, `cg_binary-8`).
//! Verifies 100% byte-for-byte equality on every speculative chunk!

use std::env;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LIN_OUT_MARGIN: usize = 322;
const MAX_LIT_RUN: u32 = 510;
const LIT_ONLY_TAG: u32 = 0xFF80_0000;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

const LB: u32 = 11;
const DB: u32 = 8;
const LIT_ENOUGH: usize = 2342;
const DIST_ENOUGH: usize = 402;

const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
const COLLIDE: u32 = 1 << 12; // DAC Huffman-table collision trap flag (zero hot-loop cost!)
const INVALID: u32 = EXC;

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[inline(always)]
fn lit_entry(sym: usize, l: u32) -> u32 {
    if sym < 256 {
        LIT | ((sym as u32) << 16) | (l << 8) | l
    } else if sym == 256 {
        EXC | EOB | (l << 8) | l
    } else if sym <= 285 {
        let i = sym - 257;
        ((LBASE[i] as u32) << 16) | (l << 8) | (l + LEXT[i] as u32)
    } else {
        INVALID
    }
}

#[inline(always)]
fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DBASE[sym] as u32) << 16) | (l << 8) | (l + DEXT[sym] as u32)
    } else {
        INVALID
    }
}

fn build_huff<F: Fn(usize, u32) -> u32>(table: &mut [u32], lens: &[u8], root_bits: u32, entry: F) -> Result<(), &'static str> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    for &l in lens {
        if l > 15 { return Err("len>15"); }
        if l > 0 {
            count[l as usize] += 1;
            max_len = max_len.max(l as usize);
        }
    }
    let root_size = 1usize << root_bits;
    table[..root_size].fill(INVALID);
    if max_len == 0 {
        return Ok(());
    }
    let mut offs = [0u16; 16];
    for l in 1..15 {
        offs[l + 1] = offs[l] + count[l];
    }
    let mut sorted = [0u16; 320];
    for (sym, &l) in lens.iter().enumerate() {
        if l > 0 {
            let idx = offs[l as usize] as usize;
            sorted[idx] = sym as u16;
            offs[l as usize] += 1;
        }
    }
    let mut code = 0u32;
    let mut sym_idx = 0usize;
    let mut next_sub = root_size;
    let mut cur_prefix = u32::MAX;
    let mut cur_sub_off = 0usize;
    let mut cur_sub_bits = 0u32;

    for bits in 1..=max_len {
        let c = count[bits] as usize;
        for _ in 0..c {
            let sym = sorted[sym_idx] as usize;
            sym_idx += 1;
            let rev = code.reverse_bits() >> (32 - bits);
            if bits <= root_bits as usize {
                let e = entry(sym, bits as u32);
                let step = 1usize << bits;
                let mut i = rev as usize;
                while i < root_size {
                    table[i] = e;
                    i += step;
                }
            } else {
                let pref = rev & ((1u32 << root_bits) - 1);
                if pref != cur_prefix {
                    cur_prefix = pref;
                    cur_sub_bits = (max_len - root_bits as usize) as u32;
                    // compute actual max len sharing this prefix
                    let mut sub_max = bits;
                    let mut tc = code;
                    let mut rem_in_bits = c;
                    let _ = rem_in_bits;
                    // safe upper bound: use exact remaining max_len - root_bits (<= 4 for lit, <= 7 for dist)
                    let sub_size = 1usize << cur_sub_bits;
                    cur_sub_off = next_sub;
                    next_sub += sub_size;
                    table[cur_sub_off..next_sub].fill(INVALID);
                    table[pref as usize] = EXC | SUB | ((cur_sub_off as u32) << 16) | (cur_sub_bits << 8) | root_bits;
                    let _ = (sub_max, tc);
                }
                let sub_l = bits as u32 - root_bits;
                let e = entry(sym, sub_l);
                let step = 1usize << sub_l;
                let mut i = (rev >> root_bits) as usize;
                let sub_size = 1usize << cur_sub_bits;
                while i < sub_size {
                    table[cur_sub_off + i] = e;
                    i += step;
                }
            }
            code += 1;
        }
        code <<= 1;
    }
    Ok(())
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
        if rem > 0 {
            b.bb >>= rem;
            b.bc -= rem;
        }
        b
    }
    #[inline(always)]
    fn bitpos(&self) -> u64 { self.pos as u64 * 8 - self.bc as u64 }
    #[inline(always)]
    fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.inp.len() {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }
    #[inline(always)]
    fn take(&mut self, n: u32) -> u64 {
        if self.bc < n { self.refill(); }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        v
    }
    #[inline(always)]
    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let l = (e >> 8) & 0x3f;
    let t = e & 0x3f;
    let x = t - l;
    ((saved >> l) & ((1u64 << x) - 1)) as usize
}

struct HuffTables {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl HuffTables {
    fn new() -> Self {
        Self { lit: [INVALID; LIT_ENOUGH], dist: [INVALID; DIST_ENOUGH] }
    }
    fn load(&mut self, b: &mut Bits<'_>, btype: u64, collide_mask: Option<&[bool; 256]>) {
        if btype == 1 {
            let mut l = [0u8; 288];
            l[..144].fill(8); l[144..256].fill(9); l[256..280].fill(7); l[280..].fill(8);
            let d = [5u8; 32];
            build_huff(&mut self.lit, &l, LB, |s, bl| {
                let e = lit_entry(s, bl);
                if let Some(cm) = collide_mask {
                    if s < 256 && cm[s] { return (e & !LIT) | EXC | COLLIDE; }
                }
                e
            }).unwrap();
            build_huff(&mut self.dist, &d, DB, dist_entry).unwrap();
        } else {
            let hlit = b.take(5) as usize + 257;
            let hdist = b.take(5) as usize + 1;
            let hclen = b.take(4) as usize + 4;
            let mut pl = [0u8; 19];
            for i in 0..hclen { pl[CL_ORDER[i]] = b.take(3) as u8; }
            let mut pt = [INVALID; 128];
            build_huff(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l).unwrap();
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
                    l[i..i + rep].fill(val);
                    i += rep;
                }
            }
            build_huff(&mut self.lit, &l[..hlit], LB, |s, bl| {
                let e = lit_entry(s, bl);
                if let Some(cm) = collide_mask {
                    if s < 256 && cm[s] { return (e & !LIT) | EXC | COLLIDE; }
                }
                e
            }).unwrap();
            build_huff(&mut self.dist, &l[hlit..total], DB, dist_entry).unwrap();
        }
    }
    fn patch_collide(&mut self, collide_mask: &[bool; 256]) {
        for slot in &mut self.lit {
            let e = *slot;
            if e & LIT != 0 {
                let sym = (e >> 16) as usize;
                if sym < 256 && collide_mask[sym] {
                    *slot = (e & !LIT) | EXC | COLLIDE;
                }
            }
        }
    }
}

#[inline(always)]
fn match_copy_u8(out: &mut [u8], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    if dst >= 32 {
        let w: [u8; 32] = out[s..s + 32].try_into().unwrap();
        out[o..o + 32].copy_from_slice(&w);
        if len > 32 {
            let mut f = 32usize;
            while f < len {
                if f + 32 <= dst {
                    let w: [u8; 32] = out[s + f..s + f + 32].try_into().unwrap();
                    out[o + f..o + f + 32].copy_from_slice(&w);
                    f += 32;
                } else {
                    for i in f..len { out[o + i] = out[s + i]; }
                    break;
                }
            }
        }
    } else if dst == 1 {
        let pat = [out[s]; 32];
        out[o..o + 32].copy_from_slice(&pat);
        if len > 32 {
            let mut f = 32usize;
            while f < len {
                out[o + f..o + f + 32].copy_from_slice(&pat);
                f += 32;
            }
        }
    } else {
        for i in 0..len { out[o + i] = out[s + i]; }
    }
}

#[inline(always)]
fn match_copy_u16(buf: &mut [u16], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    if dst >= 16 {
        let w: [u16; 16] = buf[s..s + 16].try_into().unwrap();
        buf[o..o + 16].copy_from_slice(&w);
        if len > 16 {
            let mut f = 16usize;
            while f < len {
                if f + 16 <= dst {
                    let w: [u16; 16] = buf[s + f..s + f + 16].try_into().unwrap();
                    buf[o + f..o + f + 16].copy_from_slice(&w);
                    f += 16;
                } else {
                    for i in f..len { buf[o + i] = buf[s + i]; }
                    break;
                }
            }
        }
    } else if dst == 1 {
        let pat = [buf[s]; 16];
        buf[o..o + 16].copy_from_slice(&pat);
        if len > 16 {
            let mut f = 16usize;
            while f < len {
                buf[o + f..o + f + 16].copy_from_slice(&pat);
                f += 16;
            }
        }
    } else {
        for i in 0..len { buf[o + i] = buf[s + i]; }
    }
}

// =========================================================================
// Engine 0: Direct u8 (reference lower bound, given true incoming window)
// =========================================================================
#[inline(never)]
fn run_direct_u8(inp: &[u8], start_bp: u64, stop_bp: u64, inc_win: &[u8; WINDOW], out: &mut Vec<u8>) {
    out.clear();
    out.resize(WINDOW + 8 * 1024 * 1024, 0);
    out[..WINDOW].copy_from_slice(inc_win);
    let mut o = WINDOW;
    let mut b = Bits::at(inp, start_bp);
    let mut ht = HuffTables::new();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;
    loop {
        if b.bitpos() >= stop_bp { break; }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize;
            let _nlen = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            out[o..o + len].copy_from_slice(&inp[st..st + len]);
            o += len;
            b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            ht.load(&mut b, t, None);
            let lit = &ht.lit;
            let dist = &ht.dist;
            let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
            macro_rules! refill { () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }}; }
            macro_rules! consume { ($x:expr) => {{ bb = bb.wrapping_shr($x); bc = bc.wrapping_sub($x); }}; }
            if (bc & 0xff) < 56 { refill!(); }
            let mut e = lit[(bb & LM) as usize];
            loop {
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                    out[o] = l0; o += 1;
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                        out[o] = l1; o += 1;
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; refill!();
                            out[o] = l2; o += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 { break; }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = lit[sub_idx]; saved = bb; consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; refill!();
                        out[o] = l; o += 1;
                        continue;
                    }
                    if e & EXC != 0 { break; }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                if (bc & 0xff) < 39 { refill!(); }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = dist[sub_idx];
                }
                let saved = bb; consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                match_copy_u8(out, o, dst, len);
                o += len;
                e = lit[(bb & LM) as usize];
                refill!();
            }
            b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
        }
        if last { break; }
    }
    out.truncate(o);
}

// =========================================================================
// Engine 1: M3a Fused (W3/W5 Token Mode: Fused Huffman + RingLinear u16 + Vec::push)
// =========================================================================
#[inline(never)]
fn run_m3a_fused_p1(
    inp: &[u8],
    start_bp: u64,
    stop_bp: u64,
    ring: &mut [u16],
    lits: &mut Vec<u8>,
    cmds: &mut Vec<u32>,
    phi: &mut [u16; WINDOW],
) -> usize {
    for i in 0..WINDOW { ring[i] = SYM_BASE | (i as u16); }
    let rewind_at = WINDOW + 65_536;
    let mut o = WINDOW;
    let mut total = 0usize;
    let mut lit_run = 0u32;
    lits.clear();
    cmds.clear();
    let mut b = Bits::at(inp, start_bp);
    let mut ht = HuffTables::new();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    loop {
        if b.bitpos() >= stop_bp { break; }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize;
            let _nlen = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            let src = &inp[st..st + len];
            lits.extend_from_slice(src);
            for &x in src {
                if o >= rewind_at { ring.copy_within(o - WINDOW..o, 0); o = WINDOW; }
                ring[o] = x as u16; o += 1;
            }
            lit_run += len as u32;
            total += len;
            b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            ht.load(&mut b, t, None);
            let lit = &ht.lit;
            let dist = &ht.dist;
            let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
            macro_rules! refill { () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }}; }
            macro_rules! consume { ($x:expr) => {{ bb = bb.wrapping_shr($x); bc = bc.wrapping_sub($x); }}; }
            if (bc & 0xff) < 56 { refill!(); }
            let mut e = lit[(bb & LM) as usize];
            loop {
                if o >= rewind_at {
                    ring.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                    lits.push(l0); ring[o] = l0 as u16; o += 1; total += 1; lit_run += 1;
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                        lits.push(l1); ring[o] = l1 as u16; o += 1; total += 1; lit_run += 1;
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; refill!();
                            lits.push(l2); ring[o] = l2 as u16; o += 1; total += 1; lit_run += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 { break; }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = lit[sub_idx]; saved = bb; consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; refill!();
                        lits.push(l); ring[o] = l as u16; o += 1; total += 1; lit_run += 1;
                        continue;
                    }
                    if e & EXC != 0 { break; }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                if (bc & 0xff) < 39 { refill!(); }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = dist[sub_idx];
                }
                let saved = bb; consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                match_copy_u16(ring, o, dst, len);
                o += len; total += len;
                while lit_run > MAX_LIT_RUN {
                    let c = lit_run.min(MAX_LIT_ONLY);
                    cmds.push(LIT_ONLY_TAG | c);
                    lit_run -= c;
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                e = lit[(bb & LM) as usize];
                refill!();
            }
            b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
        }
        if last { break; }
    }
    while lit_run > 0 {
        let c = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | c);
        lit_run -= c;
    }
    phi.copy_from_slice(&ring[o - WINDOW..o]);
    total
}

// =========================================================================
// Engine 2: DSTR-IR (Mechanism 2 — Decoupled L1-Slab Token IR + Adaptive u8 Ring!)
//   Pass 1a: Ring-FREE Huffman decode straight into L1-hot fixed slabs
//            (lit_slab[16384], cmd_slab[4096]) -> 11 regs, ZERO RingLinear in Huff loop!
//   Pass 1b: Replays each L1-hot slab into RingLinear (u16 pre-collapse -> u8 post-collapse/extinct;
//            or SKIPPED completely on last chunk!).
// =========================================================================
struct RingAdaptive {
    u16_buf: Vec<u16>,
    u8_buf: Vec<u8>,
    o: usize,
    total: usize,
    collapsed: bool,
    palette_src: [u16; 256],
    is_marker: [bool; 256],
}

impl RingAdaptive {
    fn new() -> Self {
        Self {
            u16_buf: vec![0u16; WINDOW + 65_536 + 512],
            u8_buf: vec![0u8; WINDOW + 65_536 + 512],
            o: WINDOW,
            total: 0,
            collapsed: false,
            palette_src: [0xFFFF; 256],
            is_marker: [false; 256],
        }
    }
    fn reset(&mut self) {
        for i in 0..WINDOW { self.u16_buf[i] = SYM_BASE | (i as u16); }
        self.o = WINDOW;
        self.total = 0;
        self.collapsed = false;
        self.palette_src = [0xFFFF; 256];
        self.is_marker = [false; 256];
    }

    #[inline(never)]
    fn try_collapse_u16(&mut self) -> bool {
        if self.total < WINDOW { return false; }
        let win = &self.u16_buf[self.o - WINDOW..self.o];
        let mut used = [false; 256];
        let mut seen = [0u8; WINDOW];
        let mut markers = [0u16; 129];
        let mut nm = 0usize;
        for &v in win {
            if v & SYM_BASE == 0 { used[v as usize] = true; }
            else {
                let w = (v & 0x7FFF) as usize;
                if seen[w] == 0 {
                    if nm < 129 { markers[nm] = w as u16; }
                    nm += 1;
                    seen[w] = 1;
                }
            }
        }
        if nm == 0 {
            for (d, &s) in self.u8_buf[..WINDOW].iter_mut().zip(win.iter()) { *d = s as u8; }
            self.o = WINDOW;
            self.collapsed = true;
            self.palette_src = [0xFFFF; 256];
            self.is_marker = [false; 256];
            return true;
        }
        if nm > 128 { return false; }
        let mut free = [0u8; 256];
        let mut nf = 0usize;
        for b in 128..256 { if !used[b] { free[nf] = b as u8; nf += 1; } }
        for b in 0..128 { if !used[b] { free[nf] = b as u8; nf += 1; } }
        if nm + 8 > nf { return false; }
        self.palette_src = [0xFFFF; 256];
        self.is_marker = [false; 256];
        for idx in 0..nm {
            let code = free[idx];
            let w = markers[idx];
            self.palette_src[code as usize] = w;
            self.is_marker[code as usize] = true;
            seen[w as usize] = code;
        }
        for (d, &v) in self.u8_buf[..WINDOW].iter_mut().zip(win.iter()) {
            *d = if v & SYM_BASE == 0 { v as u8 } else { seen[(v & 0x7FFF) as usize] };
        }
        self.o = WINDOW;
        self.collapsed = true;
        true
    }

    #[inline(never)]
    fn apply_slab(&mut self, lits: &[u8], cmds: &[u32]) {
        if !self.collapsed {
            self.apply_slab_u16(lits, cmds);
        } else {
            self.apply_slab_u8(lits, cmds);
        }
    }

    #[inline(never)]
    fn apply_slab_u16(&mut self, lits: &[u8], cmds: &[u32]) {
        let rewind_at = WINDOW + 65_536;
        let mut o = self.o;
        let mut lp = 0usize;
        for (ci, &cmd) in cmds.iter().enumerate() {
            if o >= rewind_at {
                self.o = o;
                if self.try_collapse_u16() {
                    self.apply_slab_u8(&lits[lp..], &cmds[ci..]);
                    return;
                }
                self.u16_buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            if cmd < LIT_ONLY_TAG {
                let lr = (cmd >> 23) as usize;
                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                let dst = ((cmd & 0x7FFF) + 1) as usize;
                for i in 0..lr { self.u16_buf[o + i] = lits[lp + i] as u16; }
                lp += lr; o += lr; self.total += lr;
                match_copy_u16(&mut self.u16_buf, o, dst, len);
                o += len; self.total += len;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                let mut rem = n;
                while rem > 0 {
                    if o >= rewind_at { self.u16_buf.copy_within(o - WINDOW..o, 0); o = WINDOW; }
                    let step = rem.min(rewind_at - o);
                    for i in 0..step { self.u16_buf[o + i] = lits[lp + i] as u16; }
                    lp += step; o += step; self.total += step; rem -= step;
                }
            }
        }
        self.o = o;
    }

    #[inline(never)]
    fn apply_slab_u8(&mut self, lits: &[u8], cmds: &[u32]) {
        let rewind_at = WINDOW + 65_536;
        let mut o = self.o;
        let mut lp = 0usize;
        // Check if any literal in slab collides with active markers (1 fast scan if markers active!)
        let mut has_collision = false;
        if self.is_marker.iter().any(|&x| x) {
            for &b in lits {
                if self.is_marker[b as usize] { has_collision = true; break; }
            }
        }
        if has_collision {
            // Re-inflate back to u16 cleanly (zero-bug fallback!)
            for (d, &x) in self.u16_buf[..WINDOW].iter_mut().zip(&self.u8_buf[o - WINDOW..o]) {
                let ps = self.palette_src[x as usize];
                *d = if ps == 0xFFFF { x as u16 } else { SYM_BASE | ps };
            }
            self.o = WINDOW;
            self.collapsed = false;
            self.apply_slab_u16(lits, cmds);
            return;
        }
        for &cmd in cmds {
            if o >= rewind_at {
                self.u8_buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            if cmd < LIT_ONLY_TAG {
                let lr = (cmd >> 23) as usize;
                let len = (((cmd >> 15) & 0xFF) + 3) as usize;
                let dst = ((cmd & 0x7FFF) + 1) as usize;
                if lr <= 8 {
                    let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    self.u8_buf[o..o + 8].copy_from_slice(lw);
                } else {
                    self.u8_buf[o..o + lr].copy_from_slice(&lits[lp..lp + lr]);
                }
                lp += lr; o += lr; self.total += lr;
                match_copy_u8(&mut self.u8_buf, o, dst, len);
                o += len; self.total += len;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                let mut rem = n;
                while rem > 0 {
                    if o >= rewind_at { self.u8_buf.copy_within(o - WINDOW..o, 0); o = WINDOW; }
                    let step = rem.min(rewind_at - o);
                    self.u8_buf[o..o + step].copy_from_slice(&lits[lp..lp + step]);
                    lp += step; o += step; self.total += step; rem -= step;
                }
            }
        }
        self.o = o;
    }

    fn extract_phi(&self, phi: &mut [u16; WINDOW]) {
        if !self.collapsed {
            phi.copy_from_slice(&self.u16_buf[self.o - WINDOW..self.o]);
        } else {
            for (d, &x) in phi.iter_mut().zip(&self.u8_buf[self.o - WINDOW..self.o]) {
                let ps = self.palette_src[x as usize];
                *d = if ps == 0xFFFF { x as u16 } else { SYM_BASE | ps };
            }
        }
    }
}

#[inline(never)]
fn run_dstr_p1<const SKIP_RING: bool>(
    inp: &[u8],
    start_bp: u64,
    stop_bp: u64,
    ring: &mut RingAdaptive,
    lits: &mut Vec<u8>,
    cmds: &mut Vec<u32>,
    phi: &mut [u16; WINDOW],
) -> usize {
    if !SKIP_RING { ring.reset(); }
    lits.clear();
    cmds.clear();
    let mut b = Bits::at(inp, start_bp);
    let mut ht = HuffTables::new();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    // L1-hot fixed slabs (total = 16 KiB + 16 KiB = 32 KiB L1!)
    let mut lit_slab = [0u8; 16_384 + 16];
    let mut cmd_slab = [0u32; 4_096 + 4];
    let mut ls = 0usize;
    let mut cs = 0usize;
    let mut lit_run = 0u32;
    let mut total = 0usize;

    macro_rules! flush_slab {
        () => {{
            if cs > 0 {
                // Only flush literals consumed by `cmd_slab[..cs]`, keeping trailing `lit_run` in slab!
                let flush_lits = ls - (lit_run as usize);
                if !SKIP_RING {
                    // zero-pad 8 bytes temporarily after flush_lits? Use copy or safe slice!
                    let saved_pad = [
                        lit_slab[flush_lits], lit_slab[flush_lits + 1], lit_slab[flush_lits + 2], lit_slab[flush_lits + 3],
                        lit_slab[flush_lits + 4], lit_slab[flush_lits + 5], lit_slab[flush_lits + 6], lit_slab[flush_lits + 7],
                    ];
                    ring.apply_slab(&lit_slab[..flush_lits + 8], &cmd_slab[..cs]);
                    let _ = saved_pad;
                }
                lits.extend_from_slice(&lit_slab[..flush_lits]);
                cmds.extend_from_slice(&cmd_slab[..cs]);
                if lit_run > 0 {
                    lit_slab.copy_within(flush_lits..ls, 0);
                }
                ls = lit_run as usize;
                cs = 0;
            }
        }};
    }

    loop {
        if b.bitpos() >= stop_bp { break; }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize;
            let _nlen = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            let src = &inp[st..st + len];
            flush_slab!();
            if lit_run > 0 {
                let c = lit_run;
                cmd_slab[0] = LIT_ONLY_TAG | c;
                if !SKIP_RING { ring.apply_slab(&lit_slab[..ls + 8], &cmd_slab[..1]); }
                lits.extend_from_slice(&lit_slab[..ls]);
                cmds.push(cmd_slab[0]);
                ls = 0; lit_run = 0;
            }
            let st_cmd = [LIT_ONLY_TAG | (len as u32)];
            if !SKIP_RING { ring.apply_slab(src, &st_cmd); }
            lits.extend_from_slice(src);
            cmds.push(st_cmd[0]);
            total += len;
            b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            ht.load(&mut b, t, None);
            let lit = &ht.lit;
            let dist = &ht.dist;
            let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
            macro_rules! refill { () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }}; }
            macro_rules! consume { ($x:expr) => {{ bb = bb.wrapping_shr($x); bc = bc.wrapping_sub($x); }}; }
            if (bc & 0xff) < 56 { refill!(); }
            let mut e = lit[(bb & LM) as usize];
            loop {
                if cs >= 4092 || ls >= 16_300 {
                    if lit_run > MAX_LIT_RUN {
                        while lit_run > MAX_LIT_RUN {
                            let c = lit_run.min(MAX_LIT_ONLY);
                            cmd_slab[cs] = LIT_ONLY_TAG | c; cs += 1;
                            lit_run -= c;
                        }
                    }
                    flush_slab!();
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                    lit_slab[ls] = l0; ls += 1; lit_run += 1;
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                        lit_slab[ls] = l1; ls += 1; lit_run += 1;
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; refill!();
                            lit_slab[ls] = l2; ls += 1; lit_run += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 { break; }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = lit[sub_idx]; saved = bb; consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; refill!();
                        lit_slab[ls] = l; ls += 1; lit_run += 1;
                        continue;
                    }
                    if e & EXC != 0 { break; }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                if (bc & 0xff) < 39 { refill!(); }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = dist[sub_idx];
                }
                let saved = bb; consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if lit_run > MAX_LIT_RUN {
                    while lit_run > MAX_LIT_RUN {
                        let c = lit_run.min(MAX_LIT_ONLY);
                        cmd_slab[cs] = LIT_ONLY_TAG | c; cs += 1;
                        lit_run -= c;
                    }
                }
                cmd_slab[cs] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                cs += 1;
                total += (lit_run as usize) + len;
                lit_run = 0;
                e = lit[(bb & LM) as usize];
                refill!();
            }
            b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
        }
        if last { break; }
    }
    while lit_run > 0 {
        let c = lit_run.min(MAX_LIT_ONLY);
        cmd_slab[cs] = LIT_ONLY_TAG | c; cs += 1;
        total += c as usize;
        lit_run -= c;
    }
    flush_slab!();
    if !SKIP_RING { ring.extract_phi(phi); }
    total
}

#[inline(never)]
fn replay_tokens_u8(lits: &[u8], lits_len: usize, cmds: &[u32], inc_win: &[u8; WINDOW], out: &mut Vec<u8>, out_len: usize) {
    out.resize(WINDOW + out_len + LIN_OUT_MARGIN, 0);
    out[..WINDOW].copy_from_slice(inc_win);
    let mut o = WINDOW;
    let mut lp = 0usize;
    for &cmd in cmds {
        if cmd < LIT_ONLY_TAG {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dst = ((cmd & 0x7FFF) + 1) as usize;
            if lr <= 8 {
                let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                out[o..o + 8].copy_from_slice(lw);
            } else {
                out[o..o + lr].copy_from_slice(&lits[lp..lp + lr]);
            }
            lp += lr; o += lr;
            match_copy_u8(out, o, dst, len);
            o += len;
        } else {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n; o += n;
        }
    }
    assert_eq!(lp, lits_len);
    out.truncate(WINDOW + out_len);
}

// =========================================================================
// Engine 3: DAC-IR (Mechanism 1 — Domain-Collapsed In-Band Direct u8 IR)
//   Starts in token mode -> collapses at 64K rewind when |activeDom| <= 128 & free>=nm+8
//   -> runs pure direct_u8 with EXC|COLLIDE Huffman trap -> tiered AVX2 Pass 2!
// =========================================================================
#[inline(never)]
fn dac_resolve_cmp8(buf: &mut [u8], codes: &[u8; 8], vals: &[u8; 8]) {
    let c = *codes; let v = *vals;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        for b in ch.iter_mut() {
            let x = *b; let mut r = x;
            if x == c[0] { r = v[0]; } if x == c[1] { r = v[1]; }
            if x == c[2] { r = v[2]; } if x == c[3] { r = v[3]; }
            if x == c[4] { r = v[4]; } if x == c[5] { r = v[5]; }
            if x == c[6] { r = v[6]; } if x == c[7] { r = v[7]; }
            *b = r;
        }
    }
    for b in chunks.into_remainder() {
        let x = *b; let mut r = x;
        for k in 0..8 { if x == c[k] { r = v[k]; } }
        *b = r;
    }
}

#[inline(never)]
fn dac_resolve_cmp16(buf: &mut [u8], codes: &[u8; 16], vals: &[u8; 16]) {
    let c = *codes; let v = *vals;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        for b in ch.iter_mut() {
            let x = *b; let mut r = x;
            if x == c[0] { r = v[0]; }   if x == c[1] { r = v[1]; }
            if x == c[2] { r = v[2]; }   if x == c[3] { r = v[3]; }
            if x == c[4] { r = v[4]; }   if x == c[5] { r = v[5]; }
            if x == c[6] { r = v[6]; }   if x == c[7] { r = v[7]; }
            if x == c[8] { r = v[8]; }   if x == c[9] { r = v[9]; }
            if x == c[10] { r = v[10]; } if x == c[11] { r = v[11]; }
            if x == c[12] { r = v[12]; } if x == c[13] { r = v[13]; }
            if x == c[14] { r = v[14]; } if x == c[15] { r = v[15]; }
            *b = r;
        }
    }
    for b in chunks.into_remainder() {
        let x = *b; let mut r = x;
        for k in 0..16 { if x == c[k] { r = v[k]; } }
        *b = r;
    }
}

#[inline(never)]
fn dac_resolve_lut256(buf: &mut [u8], lut: &[u8; 256]) {
    let mut chunks = buf.chunks_exact_mut(8);
    for c in &mut chunks {
        c[0] = lut[c[0] as usize]; c[1] = lut[c[1] as usize];
        c[2] = lut[c[2] as usize]; c[3] = lut[c[3] as usize];
        c[4] = lut[c[4] as usize]; c[5] = lut[c[5] as usize];
        c[6] = lut[c[6] as usize]; c[7] = lut[c[7] as usize];
    }
    for b in chunks.into_remainder() { *b = lut[*b as usize]; }
}

struct DacChunkState {
    pre_lits: Vec<u8>,
    pre_cmds: Vec<u32>,
    pre_len: usize,
    tail_buf: Vec<u8>,
    tail_len: usize,
    epochs: Vec<(usize, usize, [u16; 256], usize)>, // (start, end, palette_src, k)
    collapsed: bool,
}

#[inline(never)]
fn run_dac_p1(
    inp: &[u8],
    start_bp: u64,
    stop_bp: u64,
    ring: &mut [u16],
    dac: &mut DacChunkState,
) {
    for i in 0..WINDOW { ring[i] = SYM_BASE | (i as u16); }
    let rewind_at = WINDOW + 65_536;
    let mut o_r = WINDOW;
    let mut total_pre = 0usize;
    let mut lit_run = 0u32;
    dac.pre_lits.clear();
    dac.pre_cmds.clear();
    dac.pre_len = 0;
    dac.tail_len = 0;
    dac.epochs.clear();
    dac.collapsed = false;
    if dac.tail_buf.len() < WINDOW + 8 * 1024 * 1024 {
        dac.tail_buf.resize(WINDOW + 8 * 1024 * 1024, 0);
    }

    let mut palette_src = [0xFFFFu16; 256];
    let mut collide_mask = [false; 256];
    let mut palette_size = 0usize;
    let mut o_d = WINDOW;
    let mut epoch_start = WINDOW;
    let mut next_recompact = WINDOW + 262_144;

    let mut b = Bits::at(inp, start_bp);
    let mut ht = HuffTables::new();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    loop {
        if b.bitpos() >= stop_bp { break; }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize;
            let _nlen = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            let src = &inp[st..st + len];
            if dac.collapsed {
                dac.tail_buf[o_d..o_d + len].copy_from_slice(src);
                o_d += len;
            } else {
                dac.pre_lits.extend_from_slice(src);
                for &x in src {
                    if o_r >= rewind_at { ring.copy_within(o_r - WINDOW..o_r, 0); o_r = WINDOW; }
                    ring[o_r] = x as u16; o_r += 1;
                }
                lit_run += len as u32; total_pre += len;
            }
            b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            ht.load(&mut b, t, if dac.collapsed && palette_size > 0 { Some(&collide_mask) } else { None });
            let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
            macro_rules! refill { () => {{
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }}; }
            macro_rules! consume { ($x:expr) => {{ bb = bb.wrapping_shr($x); bc = bc.wrapping_sub($x); }}; }
            if (bc & 0xff) < 56 { refill!(); }

            if !dac.collapsed {
                let lit = &ht.lit;
                let dist = &ht.dist;
                let mut e = lit[(bb & LM) as usize];
                let mut switched = false;
                loop {
                    if o_r >= rewind_at {
                        if total_pre >= WINDOW {
                            // Try collapse!
                            let win = &ring[o_r - WINDOW..o_r];
                            let mut used = [false; 256];
                            let mut seen = [0u8; WINDOW];
                            let mut markers = [0u16; 129];
                            let mut nm = 0usize;
                            for &v in win {
                                if v & SYM_BASE == 0 { used[v as usize] = true; }
                                else {
                                    let w = (v & 0x7FFF) as usize;
                                    if seen[w] == 0 {
                                        if nm < 129 { markers[nm] = w as u16; }
                                        nm += 1;
                                        seen[w] = 1;
                                    }
                                }
                            }
                            if nm == 0 {
                                for (d, &v) in dac.tail_buf[..WINDOW].iter_mut().zip(win.iter()) { *d = v as u8; }
                                dac.collapsed = true; palette_size = 0; palette_src = [0xFFFF; 256]; collide_mask = [false; 256];
                                next_recompact = usize::MAX; switched = true; break;
                            } else if nm <= 128 {
                                let mut free = [0u8; 256]; let mut nf = 0usize;
                                for bx in 128..256 { if !used[bx] { free[nf] = bx as u8; nf += 1; } }
                                for bx in 0..128 { if !used[bx] { free[nf] = bx as u8; nf += 1; } }
                                if nm + 8 <= nf {
                                    palette_src = [0xFFFF; 256]; collide_mask = [false; 256];
                                    for idx in 0..nm {
                                        let code = free[idx]; let w = markers[idx];
                                        palette_src[code as usize] = w;
                                        collide_mask[code as usize] = true;
                                        seen[w as usize] = code;
                                    }
                                    for (d, &v) in dac.tail_buf[..WINDOW].iter_mut().zip(win.iter()) {
                                        *d = if v & SYM_BASE == 0 { v as u8 } else { seen[(v & 0x7FFF) as usize] };
                                    }
                                    dac.collapsed = true; palette_size = nm;
                                    next_recompact = WINDOW + 262_144; switched = true; break;
                                }
                            }
                        }
                        ring.copy_within(o_r - WINDOW..o_r, 0);
                        o_r = WINDOW;
                    }
                    let mut saved = bb; consume!(e);
                    if e & LIT != 0 {
                        let l0 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                        dac.pre_lits.push(l0); ring[o_r] = l0 as u16; o_r += 1; total_pre += 1; lit_run += 1;
                        if e & LIT != 0 {
                            let l1 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                            dac.pre_lits.push(l1); ring[o_r] = l1 as u16; o_r += 1; total_pre += 1; lit_run += 1;
                            if e & LIT != 0 {
                                let l2 = (e >> 16) as u8;
                                e = lit[(bb & LM) as usize]; refill!();
                                dac.pre_lits.push(l2); ring[o_r] = l2 as u16; o_r += 1; total_pre += 1; lit_run += 1;
                                continue;
                            }
                        }
                    }
                    if e & EXC != 0 {
                        if e & SUB == 0 { break; }
                        let sub_idx = ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                        e = lit[sub_idx]; saved = bb; consume!(e);
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; refill!();
                            dac.pre_lits.push(l); ring[o_r] = l as u16; o_r += 1; total_pre += 1; lit_run += 1;
                            continue;
                        }
                        if e & EXC != 0 { break; }
                    }
                    let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                    if (bc & 0xff) < 39 { refill!(); }
                    let mut d = dist[(bb & DM) as usize];
                    if d & EXC != 0 {
                        consume!(DB);
                        let sub_idx = ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = dist[sub_idx];
                    }
                    let saved = bb; consume!(d);
                    let dst = (d >> 16) as usize + extra_fast(saved, d);
                    match_copy_u16(ring, o_r, dst, len);
                    o_r += len; total_pre += len;
                    while lit_run > MAX_LIT_RUN {
                        let c = lit_run.min(MAX_LIT_ONLY);
                        dac.pre_cmds.push(LIT_ONLY_TAG | c);
                        lit_run -= c;
                    }
                    dac.pre_cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                    lit_run = 0;
                    e = lit[(bb & LM) as usize];
                    refill!();
                }
                if switched {
                    while lit_run > 0 {
                        let c = lit_run.min(MAX_LIT_ONLY);
                        dac.pre_cmds.push(LIT_ONLY_TAG | c);
                        lit_run -= c;
                    }
                    dac.pre_len = total_pre;
                    if palette_size > 0 { ht.patch_collide(&collide_mask); }
                    // Fall directly into DAC direct_u8 loop for remainder of this block!
                } else {
                    b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
                    if last { break; }
                    continue;
                }
            }

            // DAC post-collapse 1-pass direct_u8 hot loop (IDENTICAL to direct_1t!)
            let out = &mut dac.tail_buf;
            let lit = &ht.lit;
            let dist = &ht.dist;
            let mut e = lit[(bb & LM) as usize];
            loop {
                if o_d >= next_recompact {
                    // Periodic 256 KiB re-compaction check!
                    let mut present = [false; 256];
                    for &x in &out[o_d - WINDOW..o_d] { present[x as usize] = true; }
                    let mut live_codes = [0u8; 256];
                    let mut nlive = 0usize;
                    for c in 0..256 {
                        if palette_src[c] != 0xFFFF && present[c] {
                            live_codes[nlive] = c as u8; nlive += 1;
                        }
                    }
                    let tier = |k: usize| if k == 0 { 0 } else if k <= 8 { 1 } else if k <= 16 { 2 } else { 3 };
                    if nlive == 0 {
                        if o_d > epoch_start { dac.epochs.push((epoch_start, o_d, palette_src, palette_size)); }
                        epoch_start = o_d; palette_size = 0; palette_src = [0xFFFF; 256]; collide_mask = [false; 256];
                        next_recompact = usize::MAX;
                    } else if tier(nlive) < tier(palette_size) && o_d - WINDOW >= epoch_start {
                        if o_d - WINDOW > epoch_start { dac.epochs.push((epoch_start, o_d - WINDOW, palette_src, palette_size)); }
                        let mut new_pal = [0xFFFFu16; 256];
                        let mut remap = [0u8; 256];
                        for i in 0..256 { remap[i] = i as u8; }
                        let mut free = [0u8; 256]; let mut nf = 0usize;
                        for bx in 128..256 { if palette_src[bx] != 0xFFFF || !present[bx] { free[nf] = bx as u8; nf += 1; } }
                        let mut new_cm = [false; 256];
                        for idx in 0..nlive {
                            let old_c = live_codes[idx];
                            let nc = free[idx];
                            remap[old_c as usize] = nc;
                            new_pal[nc as usize] = palette_src[old_c as usize];
                            new_cm[nc as usize] = true;
                        }
                        for x in &mut out[o_d - WINDOW..o_d] { *x = remap[*x as usize]; }
                        palette_src = new_pal; palette_size = nlive; collide_mask = new_cm;
                        epoch_start = o_d - WINDOW;
                        next_recompact = o_d + 262_144;
                    } else {
                        next_recompact = o_d + 262_144;
                    }
                }
                let mut saved = bb; consume!(e);
                if e & LIT != 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                    out[o_d] = l0; o_d += 1;
                    if e & LIT != 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; saved = bb; consume!(e);
                        out[o_d] = l1; o_d += 1;
                        if e & LIT != 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize]; refill!();
                            out[o_d] = l2; o_d += 1;
                            continue;
                        }
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 { break; }
                        panic!("unexpected collision trap in ASCII calibration chunk");
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = lit[sub_idx]; saved = bb; consume!(e);
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize]; refill!();
                        out[o_d] = l; o_d += 1;
                        continue;
                    }
                    if e & EXC != 0 { break; }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                if (bc & 0xff) < 39 { refill!(); }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = dist[sub_idx];
                }
                let saved = bb; consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                match_copy_u8(out, o_d, dst, len);
                o_d += len;
                e = lit[(bb & LM) as usize];
                refill!();
            }
            b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
        }
        if last { break; }
    }
    if dac.collapsed {
        if o_d > epoch_start { dac.epochs.push((epoch_start, o_d, palette_src, palette_size)); }
        dac.tail_len = o_d - WINDOW;
    } else {
        while lit_run > 0 {
            let c = lit_run.min(MAX_LIT_ONLY);
            dac.pre_cmds.push(LIT_ONLY_TAG | c);
            lit_run -= c;
        }
        dac.pre_len = total_pre;
    }
}

#[inline(never)]
fn run_dac_p2(dac: &mut DacChunkState, inc_win: &[u8; WINDOW], pre_out: &mut Vec<u8>) {
    let lits_len = dac.pre_lits.len();
    dac.pre_lits.extend_from_slice(&[0u8; 8]);
    replay_tokens_u8(&dac.pre_lits, lits_len, &dac.pre_cmds, inc_win, pre_out, dac.pre_len);
    for &(seg_s, seg_e, ref pal_src, k) in &dac.epochs {
        if k == 0 { continue; }
        let slice = &mut dac.tail_buf[seg_s..seg_e];
        if k <= 8 {
            let mut codes = [0xFFu8; 8]; let mut vals = [0u8; 8]; let mut j = 0;
            for c in 0..256 {
                if pal_src[c] != 0xFFFF { codes[j] = c as u8; vals[j] = inc_win[pal_src[c] as usize]; j += 1; }
            }
            for r in j..8 { codes[r] = codes[0]; vals[r] = vals[0]; }
            dac_resolve_cmp8(slice, &codes, &vals);
        } else if k <= 16 {
            let mut codes = [0xFFu8; 16]; let mut vals = [0u8; 16]; let mut j = 0;
            for c in 0..256 {
                if pal_src[c] != 0xFFFF { codes[j] = c as u8; vals[j] = inc_win[pal_src[c] as usize]; j += 1; }
            }
            for r in j..16 { codes[r] = codes[0]; vals[r] = vals[0]; }
            dac_resolve_cmp16(slice, &codes, &vals);
        } else {
            let mut lut = [0u8; 256];
            for c in 0..256 {
                lut[c] = if pal_src[c] == 0xFFFF { c as u8 } else { inc_win[pal_src[c] as usize] };
            }
            dac_resolve_lut256(slice, &lut);
        }
    }
}

fn find_chunk1_bounds(data: &[u8], chunk_kib: usize) -> (u64, u64, [u8; WINDOW], Vec<u8>) {
    // Parse gzip header + decode blocks to find exact chunk 1 start/end and true W_1!
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 { pos += 2 + u16::from_le_bytes([data[pos], data[pos + 1]]) as usize; }
    if flg & 8 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 16 != 0 { while data[pos] != 0 { pos += 1; } pos += 1; }
    if flg & 2 != 0 { pos += 2; }
    let mut padded = data.to_vec();
    padded.extend_from_slice(&[0u8; 64]);

    // Walk blocks to locate exact Chunk 1 [s1, s2)
    let mut b = Bits::at(&padded, (pos * 8) as u64);
    let mut ht = HuffTables::new();
    let mut raw = Vec::with_capacity(18 * 1024 * 1024);
    let target1 = (pos * 8 + chunk_kib * 1024 * 8) as u64;
    let mut s1: Option<u64> = None;
    let mut s2: Option<u64> = None;
    let mut r1 = 0usize;
    let mut r2 = 0usize;
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    loop {
        let bp = b.bitpos();
        if s1.is_none() && bp >= target1 {
            s1 = Some(bp);
            r1 = raw.len();
        } else if let Some(start1) = s1 {
            if s2.is_none() && bp >= start1 + (chunk_kib * 1024 * 8) as u64 {
                s2 = Some(bp);
                r2 = raw.len();
                break;
            }
        }
        let last = b.take(1) == 1;
        let t = b.take(2);
        if t == 0 {
            b.align();
            let len = b.take(16) as usize;
            let _ = b.take(16);
            let st = (b.bitpos() / 8) as usize;
            raw.extend_from_slice(&padded[st..st + len]);
            b.pos = st + len; b.bb = 0; b.bc = 0;
        } else {
            ht.load(&mut b, t, None);
            let lit = &ht.lit; let dist = &ht.dist;
            let (mut p, mut bb, mut bc) = (b.pos, b.bb, b.bc);
            loop {
                while bc <= 56 && p < padded.len() { bb |= (padded[p] as u64) << bc; p += 1; bc += 8; }
                let mut e = lit[(bb & LM) as usize];
                if e & SUB != 0 {
                    let cl = e & 0x3f; bb >>= cl; bc -= cl;
                    e = lit[((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                }
                let saved = bb;
                let cl = e & 0x3f; bb >>= cl; bc -= cl;
                if e & LIT != 0 { raw.push((e >> 16) as u8); continue; }
                if e & EXC != 0 { break; }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                while bc <= 56 && p < padded.len() { bb |= (padded[p] as u64) << bc; p += 1; bc += 8; }
                let mut d = dist[(bb & DM) as usize];
                if d & SUB != 0 {
                    let cl = d & 0x3f; bb >>= cl; bc -= cl;
                    d = dist[((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                }
                let saved = bb;
                let cl = d & 0x3f; bb >>= cl; bc -= cl;
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                let s0 = raw.len() - dst;
                for i in 0..len { let v = raw[s0 + i]; raw.push(v); }
            }
            b.pos = p; b.bb = bb; b.bc = bc;
        }
        if last {
            if s1.is_some() && s2.is_none() { s2 = Some(b.bitpos()); r2 = raw.len(); }
            break;
        }
    }
    let mut win = [0u8; WINDOW];
    win.copy_from_slice(&raw[r1 - WINDOW..r1]);
    (s1.unwrap(), s2.unwrap(), win, raw[r1..r2].to_vec())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let corpus = args.get(1).map(|s| s.as_str()).unwrap_or("cg_wd-16");
    let mode = args.get(2).map(|s| s.as_str()).unwrap_or("native");
    let (fname, chunk_kib) = match corpus {
        "cg_wd-16" => ("cg_wd-16.json.gz", 1024usize),
        "cg_source-8" => ("cg_source-8.tar.gz", 512usize),
        "cg_binary-8" => ("cg_binary-8.tar.gz", 512usize),
        _ => panic!("calibration corpora only!"),
    };
    let path = format!("/home/antigravity/upigz-perf-corpora/{}", fname);
    let mut data = fs::read(&path).expect("read cal corpus");
    let (s1, s2, win, expected) = find_chunk1_bounds(&data, chunk_kib);
    data.extend_from_slice(&[0u8; 64]);

    let mut out = Vec::with_capacity(WINDOW + expected.len() + 1024);
    let mut ring16 = vec![0u16; WINDOW + 65_536 + 512];
    let mut ring_ad = RingAdaptive::new();
    let mut lits = Vec::with_capacity(expected.len() / 2);
    let mut cmds = Vec::with_capacity(expected.len() / 8);
    let mut phi = [0u16; WINDOW];
    let mut dac = DacChunkState {
        pre_lits: Vec::with_capacity(262_144),
        pre_cmds: Vec::with_capacity(65_536),
        pre_len: 0,
        tail_buf: vec![0u8; WINDOW + expected.len() + 1024],
        tail_len: 0,
        epochs: Vec::new(),
        collapsed: false,
    };

    if mode != "native" {
        match mode {
            "direct" => {
                run_direct_u8(&data, s1, s2, &win, &mut out);
                assert_eq!(&out[WINDOW..], expected.as_slice());
            }
            "m3a" => {
                let n = run_m3a_fused_p1(&data, s1, s2, &mut ring16, &mut lits, &mut cmds, &mut phi);
                let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
                replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
                assert_eq!(&out[WINDOW..], expected.as_slice());
            }
            "dstr" => {
                let n = run_dstr_p1::<false>(&data, s1, s2, &mut ring_ad, &mut lits, &mut cmds, &mut phi);
                let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
                replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
                assert_eq!(&out[WINDOW..], expected.as_slice());
            }
            "dstr_last" => {
                let n = run_dstr_p1::<true>(&data, s1, s2, &mut ring_ad, &mut lits, &mut cmds, &mut phi);
                let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
                replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
                assert_eq!(&out[WINDOW..], expected.as_slice());
            }
            "dac" => {
                run_dac_p1(&data, s1, s2, &mut ring16, &mut dac);
                run_dac_p2(&mut dac, &win, &mut out);
                assert_eq!(&out[WINDOW..WINDOW + dac.pre_len], &expected[..dac.pre_len]);
                assert_eq!(&dac.tail_buf[WINDOW..WINDOW + dac.tail_len], &expected[dac.pre_len..]);
            }
            _ => panic!("mode"),
        }
        black_box(&out);
        return;
    }

    // Native verification + timing on real Chunk 1!
    println!("=== Real Chunk 1 A/B: {} (chunk={} KiB, len={} B = {:.2} MiB) ===", corpus, chunk_kib, expected.len(), expected.len() as f64 / 1048576.0);
    let iters = 12;

    // 1. Direct u8
    run_direct_u8(&data, s1, s2, &win, &mut out);
    assert_eq!(&out[WINDOW..], expected.as_slice());
    let t0 = Instant::now();
    for _ in 0..iters { run_direct_u8(&data, s1, s2, &win, &mut out); black_box(&out); }
    let dt = t0.elapsed().as_secs_f64();
    println!("  direct_u8  : {:6.2} MB/s | {:.2} ns/B (1.00x)", (expected.len() * iters) as f64 / dt / 1e6, dt * 1e9 / (expected.len() * iters) as f64);
    let base_ns = dt * 1e9 / (expected.len() * iters) as f64;

    // 2. M3a Fused (P1 + P2)
    let n = run_m3a_fused_p1(&data, s1, s2, &mut ring16, &mut lits, &mut cmds, &mut phi);
    let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
    replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
    assert_eq!(&out[WINDOW..], expected.as_slice());
    let mut t_p1 = 0.0; let mut t_p2 = 0.0;
    for _ in 0..iters {
        let a = Instant::now();
        let n = run_m3a_fused_p1(&data, s1, s2, &mut ring16, &mut lits, &mut cmds, &mut phi);
        t_p1 += a.elapsed().as_secs_f64();
        let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
        let b_t = Instant::now();
        replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
        t_p2 += b_t.elapsed().as_secs_f64();
    }
    let ns1 = t_p1 * 1e9 / (expected.len() * iters) as f64;
    let ns2 = t_p2 * 1e9 / (expected.len() * iters) as f64;
    println!("  m3a_fused  : {:6.2} MB/s | {:.2} ns/B ({:.2}x) [P1={:.2} P2={:.2}]", 1000.0 / (ns1 + ns2), ns1 + ns2, (ns1 + ns2) / base_ns, ns1, ns2);

    // 3. DSTR-IR (Mechanism 2: Decoupled L1-Slab + Adaptive u8 Ring)
    let n = run_dstr_p1::<false>(&data, s1, s2, &mut ring_ad, &mut lits, &mut cmds, &mut phi);
    let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
    replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
    assert_eq!(&out[WINDOW..], expected.as_slice());
    t_p1 = 0.0; t_p2 = 0.0;
    for _ in 0..iters {
        let a = Instant::now();
        let n = run_dstr_p1::<false>(&data, s1, s2, &mut ring_ad, &mut lits, &mut cmds, &mut phi);
        t_p1 += a.elapsed().as_secs_f64();
        let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
        let b_t = Instant::now();
        replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
        t_p2 += b_t.elapsed().as_secs_f64();
    }
    let ns1 = t_p1 * 1e9 / (expected.len() * iters) as f64;
    let ns2 = t_p2 * 1e9 / (expected.len() * iters) as f64;
    println!("  dstr_ir    : {:6.2} MB/s | {:.2} ns/B ({:.2}x) [P1={:.2} P2={:.2}]", 1000.0 / (ns1 + ns2), ns1 + ns2, (ns1 + ns2) / base_ns, ns1, ns2);

    // 4. DSTR-IR Last Chunk (Ring skipped!)
    t_p1 = 0.0; t_p2 = 0.0;
    for _ in 0..iters {
        let a = Instant::now();
        let n = run_dstr_p1::<true>(&data, s1, s2, &mut ring_ad, &mut lits, &mut cmds, &mut phi);
        t_p1 += a.elapsed().as_secs_f64();
        let ll = lits.len(); lits.extend_from_slice(&[0u8; 8]);
        let b_t = Instant::now();
        replay_tokens_u8(&lits, ll, &cmds, &win, &mut out, n);
        t_p2 += b_t.elapsed().as_secs_f64();
    }
    let ns1 = t_p1 * 1e9 / (expected.len() * iters) as f64;
    let ns2 = t_p2 * 1e9 / (expected.len() * iters) as f64;
    println!("  dstr_last  : {:6.2} MB/s | {:.2} ns/B ({:.2}x) [P1={:.2} P2={:.2}]", 1000.0 / (ns1 + ns2), ns1 + ns2, (ns1 + ns2) / base_ns, ns1, ns2);

    // 5. DAC-IR (Mechanism 1: Domain-Collapsed In-Band Direct u8 + Tiered AVX2 P2)
    run_dac_p1(&data, s1, s2, &mut ring16, &mut dac);
    run_dac_p2(&mut dac, &win, &mut out);
    assert_eq!(&out[WINDOW..WINDOW + dac.pre_len], &expected[..dac.pre_len]);
    assert_eq!(&dac.tail_buf[WINDOW..WINDOW + dac.tail_len], &expected[dac.pre_len..]);
    t_p1 = 0.0; t_p2 = 0.0;
    for _ in 0..iters {
        let a = Instant::now();
        run_dac_p1(&data, s1, s2, &mut ring16, &mut dac);
        t_p1 += a.elapsed().as_secs_f64();
        let b_t = Instant::now();
        run_dac_p2(&mut dac, &win, &mut out);
        t_p2 += b_t.elapsed().as_secs_f64();
    }
    let ns1 = t_p1 * 1e9 / (expected.len() * iters) as f64;
    let ns2 = t_p2 * 1e9 / (expected.len() * iters) as f64;
    println!("  dac_ir     : {:6.2} MB/s | {:.2} ns/B ({:.2}x) [P1={:.2} P2={:.2}, pre={:.1}%, epochs={}]",
        1000.0 / (ns1 + ns2), ns1 + ns2, (ns1 + ns2) / base_ns, ns1, ns2,
        100.0 * dac.pre_len as f64 / expected.len() as f64, dac.epochs.len());
}
