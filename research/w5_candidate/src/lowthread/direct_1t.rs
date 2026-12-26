//! Single-pass `1T` direct `u8` DEFLATE/gzip decoder (`#![forbid(unsafe_code)]`).
//!
//! Composes:
//! - `direct_u8` (`w4-price-model-ablation` / `w4-asymmetric-split`): zero finder, zero
//!   `RingLinear`, zero tokens, zero replay.
//! - `L2` two-tier match copy (`w4-safe-kernel-bce`, no `L1` cursor).
//! - Single-pass inline `build_opt` subtable fill (no `build_slow` delegation on `len > 11`).
//! - Optional 3-step-preserving unconditional match-dist refill (`UNCOND_DIST_REFILL`)
//!   replacing `L983` (`else if (bc & 0xff) < 28 + 11`).
//! - `L4` (`128 KiB` / `192 KiB` L2-resident ring + inline `64 KiB` stripe CRC-32) for
//!   `stream` mode (and optionally ablated in `fresh`), plus bomb-safe exact `ISIZE`
//!   prealloc + `L2` for `fresh` mode.
//! - Strict `data_len` bounds on headers, stored blocks, and trailers (never reading `IN_PAD`).
//! - `SplitHook` support for `Split-Direct 2T` Core 0 exact block-boundary chaining.

use crate::lowthread::l2_copy::{match_copy_l2, OUT_MARGIN, WINDOW};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use upigz_integration_candidate::m3a::fast::Err;
use upigz_integration_candidate::m3a::finder::IN_PAD;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};

pub const LB: u32 = 11;
pub const DB: u32 = 8;
pub const LIT_ENOUGH: usize = 2342;
pub const DIST_ENOUGH: usize = 402;

pub const LIT: u32 = 1 << 31;
pub const EXC: u32 = 1 << 15;
pub const SUB: u32 = 1 << 14;
pub const EOB: u32 = 1 << 13;
pub const INVALID: u32 = EXC;

/// Default L4 ring buffer capacity: 192 KiB (L2-resident on i9-10900K 256 KiB L2).
pub const L4_RING_192K: usize = 192 * 1024;
/// Alternate L4 ring buffer capacity: 128 KiB.
pub const L4_RING_128K: usize = 128 * 1024;
/// Inline CRC-32 stripe size (L2-hot).
pub const STRIPE: usize = 64 * 1024;
/// Rolling prefix buffer capacity for `Split-Direct` Core 0 (288 KiB).
pub const ROLL_CAP: usize = WINDOW + 256 * 1024 + OUT_MARGIN;
/// Hard cap for bomb-safe `ISIZE` initial preallocation (512 MiB).
pub const PREALLOC_MAX_BYTES: usize = 512 * 1024 * 1024;

/// Sentinel: Core 1 has not yet published a candidate `s_1`.
pub const S1_PENDING: u64 = u64::MAX;
/// Sentinel: Core 1 abandoned splitting (no valid boundary found / retries exhausted).
pub const S1_NONE: u64 = u64::MAX - 1;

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
const ORDER: [usize; 19] = [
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

#[inline(always)]
fn pre_entry(sym: usize, l: u32) -> u32 {
    ((sym as u32) << 16) | (l << 8) | l
}

/// Complete-table check matching RFC 1951 (plus single-symbol 1-bit allowance for `dist`/`pre`).
fn codes_complete(lens: &[u8]) -> bool {
    let mut count = [0u16; 16];
    let mut nz = 0usize;
    for &l in lens {
        if l > 15 {
            return false;
        }
        if l != 0 {
            count[l as usize] += 1;
            nz += 1;
        }
    }
    if nz == 0 {
        return true;
    }
    let mut left = 1i32;
    for len in 1..=15 {
        left <<= 1;
        left -= count[len] as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0 || (nz == 1 && count[1] == 1)
}

/// Single-pass inline canonical Huffman table builder with inline subtable fill
/// (eliminates W3's `build_slow` delegation on `len > 11` overflow codes).
#[inline]
pub fn build_opt_inline<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    strict_complete: bool,
) -> Result<(), Err> {
    let mut count = [0u16; 16];
    let mut nz = 0usize;
    for &l in lens {
        if l > 15 {
            return Err("code length too large");
        }
        if l != 0 {
            count[l as usize] += 1;
            nz += 1;
        }
    }
    if nz == 0 {
        table.fill(INVALID);
        return Ok(());
    }
    // RFC 1951 Kraft check.
    let mut left = 1i32;
    let mut min_len = 1usize;
    let mut max_len = 1usize;
    let mut saw_min = false;
    for len in 1..=15 {
        if count[len] != 0 {
            if !saw_min {
                min_len = len;
                saw_min = true;
            }
            max_len = len;
        }
        left <<= 1;
        left -= count[len] as i32;
        if left < 0 {
            return Err("oversubscribed Huffman tree");
        }
    }
    if left > 0 {
        if strict_complete && nz != 1 {
            return Err("incomplete Huffman tree");
        }
        return crate::lowthread::fast_tables::build_slow(table, lens, bits, entry);
    }
    if min_len as u32 > bits {
        return crate::lowthread::fast_tables::build_slow(table, lens, bits, entry);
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
            if idx >= sorted.len() {
                return Err("code table overflow");
            }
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

    // Inline subtable fill for overflow codes (`len > bits`).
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

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let l = (e >> 8) & 0x3f;
    let t = e & 0x3f;
    let x = t - l;
    ((saved >> l) & ((1u64 << x) - 1)) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    let l = (e >> 8) & 0x3f;
    let t = e & 0x3f;
    let x = t - l;
    if x == 0 {
        0
    } else {
        ((saved >> l) & ((1u64 << x) - 1)) as usize
    }
}

/// Bit reader bounded strictly to `inp` (`padded[..data_len]` for raw safety or
/// padded buffer with explicit `data_end` byte limit).
struct Bits<'a> {
    inp: &'a [u8],
    data_end: usize,
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    #[inline(always)]
    fn from_bitpos(inp: &'a [u8], data_end: usize, bp: u64) -> Result<Self, Err> {
        let byte_pos = (bp / 8) as usize;
        let bit_off = (bp % 8) as u32;
        if byte_pos > data_end {
            return Err("bit position out of bounds");
        }
        let mut b = Self {
            inp,
            data_end,
            pos: byte_pos,
            bb: 0,
            bc: 0,
        };
        if bit_off > 0 {
            if b.pos >= b.data_end {
                return Err("input overrun");
            }
            let byte = b.inp[b.pos] as u64;
            b.pos += 1;
            b.bb = byte >> bit_off;
            b.bc = 8 - bit_off;
        }
        Ok(b)
    }

    #[inline(always)]
    fn bit_pos(&self) -> u64 {
        (self.pos as u64) * 8 - (self.bc as u64)
    }

    #[inline(always)]
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc / 8) as usize
    }

    #[inline(always)]
    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    #[inline(always)]
    fn need(&mut self, n: u32) -> Result<(), Err> {
        while self.bc < n {
            if self.pos >= self.data_end {
                return Err("input overrun");
            }
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        self.need(n)?;
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
}

/// Optional cooperative stop hook used by `Split-Direct 2T` Core 0.
pub struct SplitHook<'a> {
    pub target_bp: &'a AtomicU64,
    pub abort_c1: &'a AtomicBool,
    pub c1_failed: &'a AtomicBool,
}

/// Outcome of `DirectDecoder::decode_*_direct`.
#[derive(Clone, Debug)]
pub enum DirectOutcome {
    Eof {
        out_len: usize,
        end_bp: u64,
        crc32: u32,
        fp_crossed: bool,
    },
    HitSplit {
        out_len: usize,
        end_bp: u64,
        prefix_crc: crc32fast::Hasher,
        hist_len: usize,
    },
    Stopped {
        out_len: usize,
        end_bp: u64,
        crc32: u32,
    },
}

enum BodyStop {
    End(usize),
    Full(usize),
}

pub struct DirectDecoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
    ring: Vec<u8>,
}

impl Default for DirectDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectDecoder {
    pub fn new() -> Self {
        Self {
            lit: [0u32; LIT_ENOUGH],
            dist: [0u32; DIST_ENOUGH],
            ring: Vec::new(),
        }
    }

    #[inline(always)]
    fn ensure_ring(&mut self, ring_cap: usize) {
        if self.ring.len() < ring_cap {
            self.ring.resize(ring_cap, 0);
        }
    }

    fn tables(&mut self, b: &mut Bits<'_>, btype: u32) -> Result<(), Err> {
        if btype == 1 {
            let mut l = [0u8; 320];
            l[..144].fill(8);
            l[144..256].fill(9);
            l[256..280].fill(7);
            l[280..288].fill(8);
            l[288..320].fill(5);
            build_opt_inline(&mut self.lit, &l[..288], LB, lit_entry, true)?;
            build_opt_inline(&mut self.dist, &l[288..320], DB, dist_entry, true)?;
            return Ok(());
        }
        if btype != 2 {
            return Err("invalid block type");
        }
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("bad hlit/hdist");
        }
        let mut pl = [0u8; 19];
        for i in 0..hclen {
            pl[ORDER[i]] = b.take(3)? as u8;
        }
        if !codes_complete(&pl) {
            return Err("incomplete precode table");
        }
        let mut pt = [0u32; 128];
        build_opt_inline(&mut pt, &pl, 7, pre_entry, false)?;

        let total = hlit + hdist;
        let mut l = [0u8; 316];
        let mut i = 0usize;
        while i < total {
            // Pull enough bits for 7-bit precode + 7-bit repeat extra.
            if b.bc < 14 {
                while b.bc < 56 && b.pos < b.data_end {
                    b.bb |= (b.inp[b.pos] as u64) << b.bc;
                    b.pos += 1;
                    b.bc += 8;
                }
                if b.bc == 0 {
                    return Err("input overrun");
                }
            }
            let pe = pt[(b.bb & 0x7f) as usize];
            if pe & EXC != 0 {
                return Err("invalid precode");
            }
            let sym = (pe >> 16) as usize;
            let len = pe & 0x3f;
            if b.bc < len {
                return Err("input overrun");
            }
            b.bb >>= len;
            b.bc -= len;
            if sym < 16 {
                l[i] = sym as u8;
                i += 1;
            } else if sym == 16 {
                if i == 0 {
                    return Err("repeat with no previous length");
                }
                let rep = b.take(2)? as usize + 3;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                let v = l[i - 1];
                l[i..i + rep].fill(v);
                i += rep;
            } else if sym == 17 {
                let rep = b.take(3)? as usize + 3;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                l[i..i + rep].fill(0);
                i += rep;
            } else if sym == 18 {
                let rep = b.take(7)? as usize + 11;
                if i + rep > total {
                    return Err("code lengths overflow");
                }
                l[i..i + rep].fill(0);
                i += rep;
            } else {
                return Err("invalid precode symbol");
            }
        }
        if l[256] == 0 {
            return Err("missing end-of-block symbol");
        }
        if !codes_complete(&l[..hlit]) {
            return Err("incomplete literal/length table");
        }
        if !codes_complete(&l[hlit..total]) {
            return Err("incomplete distance table");
        }
        build_opt_inline(&mut self.lit, &l[..hlit], LB, lit_entry, false)?;
        build_opt_inline(&mut self.dist, &l[hlit..total], DB, dist_entry, false)?;
        Ok(())
    }

    /// Hot L2-copy DEFLATE block body decoder.
    ///
    /// - `UNCOND_DIST_REFILL = false`: classic `else if (bc & 0xff) < 28 + 11` refill check.
    /// - `UNCOND_DIST_REFILL = true`: 3-step-preserving unconditional refill before `dist`
    ///   (eliminates the unpredictable `L983` `bc < 39` branch).
    fn body_u8<const UNCOND_DIST_REFILL: bool>(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        grow: bool,
    ) -> Result<BodyStop, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        // Strict `data_end` ensures the fast loop never reads past valid input bytes into `IN_PAD`.
        let in_end = b.data_end.saturating_sub(8);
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

        let safe_limit = limit.min(out.len());
        let out_slice = &mut out[..safe_limit];
        let ended = if safe_limit <= OUT_MARGIN || pos > in_end || o > safe_limit - OUT_MARGIN {
            false
        } else {
            let out_end = safe_limit - OUT_MARGIN;
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end || o > out_end {
                    break false;
                }
                let mut saved = bb;
                consume!(e);
                if (e as i32) < 0 {
                    let l0 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l1 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        if (e as i32) < 0 {
                            let l2 = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            if let Some(d3) =
                                out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<3>())
                            {
                                *d3 = [l0, l1, l2];
                            } else {
                                break false;
                            }
                            o += 3;
                            continue;
                        }
                        if let Some(d2) =
                            out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<2>())
                        {
                            *d2 = [l0, l1];
                        } else {
                            break false;
                        }
                        o += 2;
                    } else {
                        if let Some(slot) = out_slice.get_mut(o) {
                            *slot = l0;
                        } else {
                            break false;
                        }
                        o += 1;
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        return Err("invalid literal/length code");
                    }
                    if pos > in_end {
                        break false;
                    }
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        if let Some(slot) = out_slice.get_mut(o) {
                            *slot = l;
                        } else {
                            break false;
                        }
                        o += 1;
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
                let mut d = if UNCOND_DIST_REFILL {
                    if pos > in_end {
                        break false;
                    }
                    refill!();
                    dist[(bb & DM) as usize]
                } else {
                    dist[(bb & DM) as usize]
                };
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if !UNCOND_DIST_REFILL && (bc & 0xff) < 28 + 11 {
                        if pos > in_end {
                            break false;
                        }
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if !UNCOND_DIST_REFILL && (bc & 0xff) < 28 + 11 {
                    if pos > in_end {
                        break false;
                    }
                    refill!();
                }
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst > o || dst == 0 {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                if pos > in_end {
                    if !match_copy_l2(out_slice, o, dst, len) {
                        break false;
                    }
                    o += len;
                    break false;
                }
                refill!();
                if !match_copy_l2(out_slice, o, dst, len) {
                    break false;
                }
                o += len;
                continue 'fast;
            }
        };

        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(BodyStop::End(o));
        }

        // Exact scalar fallback loop (strictly bounded by `b.data_end` and `safe_limit`).
        let data_end = b.data_end;
        loop {
            if grow && o + 258 > safe_limit {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::Full(o));
            }
            if bc < 28 {
                while bc < 56 && pos < data_end {
                    bb |= (inp[pos] as u64) << bc;
                    pos += 1;
                    bc += 8;
                }
                if bc == 0 {
                    return Err("input overrun");
                }
            }
            let mut e = lit[(bb & LM) as usize];
            if e & SUB != 0 {
                let lb = e & 0x3f;
                if bc < lb {
                    return Err("input overrun");
                }
                bb >>= lb;
                bc -= lb;
                let sub_idx = ((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & EXC != 0 && e & EOB == 0 {
                return Err("invalid literal/length code");
            }
            let total_l = e & 0x3f;
            if bc < total_l {
                while bc < total_l && pos < data_end {
                    bb |= (inp[pos] as u64) << bc;
                    pos += 1;
                    bc += 8;
                }
                if bc < total_l {
                    return Err("input overrun");
                }
            }
            if e & LIT != 0 {
                if o >= safe_limit {
                    if grow {
                        b.pos = pos;
                        b.bb = bb;
                        b.bc = bc;
                        return Ok(BodyStop::Full(o));
                    }
                    return Err("output overflow");
                }
                out_slice[o] = (e >> 16) as u8;
                o += 1;
                bb >>= total_l;
                bc -= total_l;
                continue;
            }
            if e & EOB != 0 {
                bb >>= total_l;
                bc -= total_l;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::End(o));
            }
            let len = ((e >> 16) as usize + extra(bb, e)).min(258);
            bb >>= total_l;
            bc -= total_l;

            while bc < 28 && pos < data_end {
                bb |= (inp[pos] as u64) << bc;
                pos += 1;
                bc += 8;
            }
            if bc == 0 {
                return Err("input overrun");
            }
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                let db = d & 0x3f;
                if bc < db {
                    return Err("input overrun");
                }
                bb >>= db;
                bc -= db;
                let sub_idx = ((d >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let total_d = d & 0x3f;
            if bc < total_d {
                while bc < total_d && pos < data_end {
                    bb |= (inp[pos] as u64) << bc;
                    pos += 1;
                    bc += 8;
                }
                if bc < total_d {
                    return Err("input overrun");
                }
            }
            let dst = (d >> 16) as usize + extra(bb, d);
            bb >>= total_d;
            bc -= total_d;
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            if o + len > safe_limit {
                return Err("output overflow");
            }
            let s = o - dst;
            for i in 0..len {
                out_slice[o + i] = out_slice[s + i];
            }
            o += len;
        }
    }

    /// Decode a raw DEFLATE stream into `out[..limit]` (for adversarial/unit tests).
    pub fn decode_raw(
        &mut self,
        inp: &[u8],
        start: usize,
        data_end: usize,
        out: &mut [u8],
        limit: usize,
    ) -> Result<(usize, usize), Err> {
        let mut b = Bits {
            inp,
            data_end: data_end.min(inp.len()),
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = 0usize;
        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > b.data_end {
                    return Err("input overrun");
                }
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                if len != !u16::from_le_bytes([inp[p + 2], inp[p + 3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > b.data_end {
                    return Err("input overrun");
                }
                if o + len > limit.min(out.len()) {
                    return Err("output overflow");
                }
                out[o..o + len].copy_from_slice(&inp[p + 4..p + 4 + len]);
                o += len;
                b = Bits {
                    inp,
                    data_end: b.data_end,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                match self.body_u8::<false>(&mut b, out, o, limit, false)? {
                    BodyStop::End(n) => o = n,
                    BodyStop::Full(_) => return Err("output overflow"),
                }
            }
            if last {
                b.align();
                return Ok((o, b.byte_pos()));
            }
        }
    }

    /// Decode a member into a fixed-size L4 ring buffer (`128 KiB` or `192 KiB`) with inline
    /// `64 KiB` stripe-fused CRC-32 and strict `data_end` bounds.
    pub fn decode_member_l4_ring<const UNCOND_DIST_REFILL: bool, W: Write>(
        &mut self,
        inp: &[u8],
        start: usize,
        data_end: usize,
        ring_cap: usize,
        sink: &mut W,
    ) -> Result<(usize, u64, u32), Err> {
        if ring_cap <= WINDOW + OUT_MARGIN {
            return Err("ring buffer too small");
        }
        self.ensure_ring(ring_cap);
        let mut ring_vec = std::mem::take(&mut self.ring);
        let buf = &mut ring_vec[..ring_cap];
        let mut b = Bits {
            inp,
            data_end: data_end.min(inp.len()),
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut written = 0usize;
        let mut total_out = 0u64;
        let mut hasher = crc32fast::Hasher::new();

        let flush_ring = |buf: &mut [u8],
                          o: &mut usize,
                          hashed: &mut usize,
                          written: &mut usize,
                          total_out: &mut u64,
                          hasher: &mut crc32fast::Hasher,
                          sink: &mut W,
                          final_flush: bool|
         -> Result<(), Err> {
            let end = *o;
            if end > *hashed {
                hasher.update(&buf[*hashed..end]);
                *hashed = end;
            }
            if final_flush {
                if end > *written {
                    sink.write_all(&buf[*written..end])
                        .map_err(|_| "write failed")?;
                    *total_out += (end - *written) as u64;
                    *written = end;
                }
                return Ok(());
            }
            if end > WINDOW {
                let emit_end = end - WINDOW;
                if emit_end > *written {
                    sink.write_all(&buf[*written..emit_end])
                        .map_err(|_| "write failed")?;
                    *total_out += (emit_end - *written) as u64;
                }
                buf.copy_within(emit_end..end, 0);
                *o = WINDOW;
                *hashed = WINDOW;
                *written = 0;
            }
            Ok(())
        };

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > b.data_end {
                    return Err("input overrun");
                }
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                if len != !u16::from_le_bytes([inp[p + 2], inp[p + 3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > b.data_end {
                    return Err("input overrun");
                }
                let src = &inp[p + 4..p + 4 + len];
                let mut sp = 0usize;
                while sp < len {
                    let avail = ring_cap - o;
                    if avail == 0 {
                        flush_ring(
                            buf,
                            &mut o,
                            &mut hashed,
                            &mut written,
                            &mut total_out,
                            &mut hasher,
                            sink,
                            false,
                        )?;
                        continue;
                    }
                    let take = (len - sp).min(avail);
                    buf[o..o + take].copy_from_slice(&src[sp..sp + take]);
                    o += take;
                    sp += take;
                }
                b = Bits {
                    inp,
                    data_end: b.data_end,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                loop {
                    match self.body_u8::<UNCOND_DIST_REFILL>(&mut b, buf, o, ring_cap, true)? {
                        BodyStop::End(n) => {
                            o = n;
                            break;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            flush_ring(
                                buf,
                                &mut o,
                                &mut hashed,
                                &mut written,
                                &mut total_out,
                                &mut hasher,
                                sink,
                                false,
                            )?;
                        }
                    }
                }
            }
            if o - hashed >= STRIPE {
                hasher.update(&buf[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                flush_ring(
                    buf,
                    &mut o,
                    &mut hashed,
                    &mut written,
                    &mut total_out,
                    &mut hasher,
                    sink,
                    true,
                )?;
                self.ring = ring_vec;
                return Ok((b.byte_pos(), total_out, hasher.finalize()));
            }
        }
    }

    /// Decode a member into a growing output `Vec<u8>` starting at `base_off` (bomb-safe
    /// preallocation done by caller), computing inline 64 KiB stripe-fused CRC-32.
    pub fn decode_member_prealloc<const UNCOND_DIST_REFILL: bool>(
        &mut self,
        inp: &[u8],
        start: usize,
        data_end: usize,
        out: &mut Vec<u8>,
        base_off: usize,
    ) -> Result<(usize, usize, u32), Err> {
        let mut b = Bits {
            inp,
            data_end: data_end.min(inp.len()),
            pos: start,
            bb: 0,
            bc: 0,
        };
        let mut o = base_off;
        let mut hashed = base_off;
        let mut hasher = crc32fast::Hasher::new();

        // Ensure `out` has initial headroom inside its preallocated capacity without `memset`
        // if possible — safe Rust requires initialized slice bytes, so only grow in chunks
        // when capacity isn't enough or caller pre-resized.
        if out.len() < base_off + OUT_MARGIN + 1024 {
            let target = out.capacity().max(base_off + 64 * 1024 + OUT_MARGIN);
            out.resize(target, 0);
        }

        loop {
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > b.data_end {
                    return Err("input overrun");
                }
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                if len != !u16::from_le_bytes([inp[p + 2], inp[p + 3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > b.data_end {
                    return Err("input overrun");
                }
                let need = o + len + OUT_MARGIN;
                if out.len() < need {
                    let grow_to = (out.len() * 2).max(need);
                    out.resize(grow_to, 0);
                }
                out[o..o + len].copy_from_slice(&inp[p + 4..p + 4 + len]);
                o += len;
                b = Bits {
                    inp,
                    data_end: b.data_end,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                loop {
                    let lim = out.len();
                    match self.body_u8::<UNCOND_DIST_REFILL>(&mut b, out, o, lim, true)? {
                        BodyStop::End(n) => {
                            o = n;
                            break;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            if o - hashed >= STRIPE {
                                hasher.update(&out[hashed..o]);
                                hashed = o;
                            }
                            let grow_to = (out.len() * 2).max(o + 64 * 1024 + OUT_MARGIN);
                            out.resize(grow_to, 0);
                        }
                    }
                }
            }
            if o - hashed >= STRIPE {
                hasher.update(&out[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                if o > hashed {
                    hasher.update(&out[hashed..o]);
                }
                return Ok((b.byte_pos(), o - base_off, hasher.finalize()));
            }
        }
    }

    /// Cooperative `Split-Direct` Core 0 decoder into a growing `Vec<u8>` (fresh mode).
    /// Supports exact chaining at `published_s1` and `fp_crossed` abort signaling.
    pub fn decode_fresh_direct(
        &mut self,
        inp: &[u8],
        data_end: usize,
        start_bp: u64,
        out: &mut Vec<u8>,
        base_off: usize,
        hook: Option<SplitHook<'_>>,
    ) -> Result<DirectOutcome, Err> {
        let mut b = Bits::from_bitpos(inp, data_end.min(inp.len()), start_bp)?;
        let mut o = base_off;
        let mut hashed = base_off;
        let mut hasher = crc32fast::Hasher::new();
        let mut fp_crossed = false;

        if out.len() < base_off + OUT_MARGIN + 1024 {
            let target = out.capacity().max(base_off + 64 * 1024 + OUT_MARGIN);
            out.resize(target, 0);
        }

        loop {
            if let Some(ref hk) = hook {
                let bp = b.bit_pos();
                let target = hk.target_bp.load(Ordering::Acquire);
                if target != S1_PENDING && target != S1_NONE {
                    if bp == target {
                        if o > hashed {
                            hasher.update(&out[hashed..o]);
                        }
                        let produced = o - base_off;
                        let hist_len = produced.min(WINDOW);
                        return Ok(DirectOutcome::HitSplit {
                            out_len: produced,
                            end_bp: bp,
                            prefix_crc: hasher,
                            hist_len,
                        });
                    } else if bp > target && !fp_crossed {
                        fp_crossed = true;
                        hk.abort_c1.store(true, Ordering::Release);
                    }
                }
            }

            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > b.data_end {
                    return Err("input overrun");
                }
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                if len != !u16::from_le_bytes([inp[p + 2], inp[p + 3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > b.data_end {
                    return Err("input overrun");
                }
                let need = o + len + OUT_MARGIN;
                if out.len() < need {
                    let grow_to = (out.len() * 2).max(need);
                    out.resize(grow_to, 0);
                }
                out[o..o + len].copy_from_slice(&inp[p + 4..p + 4 + len]);
                o += len;
                b = Bits {
                    inp,
                    data_end: b.data_end,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                loop {
                    let lim = out.len();
                    match self.body_u8::<false>(&mut b, out, o, lim, true)? {
                        BodyStop::End(n) => {
                            o = n;
                            break;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            if o - hashed >= STRIPE {
                                hasher.update(&out[hashed..o]);
                                hashed = o;
                            }
                            let grow_to = (out.len() * 2).max(o + 64 * 1024 + OUT_MARGIN);
                            out.resize(grow_to, 0);
                        }
                    }
                }
            }

            if o - hashed >= STRIPE {
                hasher.update(&out[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                if o > hashed {
                    hasher.update(&out[hashed..o]);
                }
                if let Some(ref hk) = hook {
                    hk.abort_c1.store(true, Ordering::Release);
                }
                return Ok(DirectOutcome::Eof {
                    out_len: o - base_off,
                    end_bp: b.bit_pos(),
                    crc32: hasher.finalize(),
                    fp_crossed,
                });
            }
        }
    }

    /// Cooperative `Split-Direct` Core 0 streaming decoder using a bounded `ROLL_CAP` buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn decode_stream_direct<W: Write>(
        &mut self,
        inp: &[u8],
        data_end: usize,
        start_bp: u64,
        stop_bp: Option<u64>,
        roll: &mut Vec<u8>,
        win_in: &[u8; WINDOW],
        hist_in: usize,
        win_out: &mut [u8; WINDOW],
        hist_out: &mut usize,
        writer: &mut W,
        hook: Option<SplitHook<'_>>,
    ) -> Result<DirectOutcome, Err> {
        if roll.len() < ROLL_CAP {
            roll.resize(ROLL_CAP, 0);
        }
        let h_in = hist_in.min(WINDOW);
        let win_base = WINDOW - h_in;
        if h_in > 0 {
            roll[win_base..WINDOW].copy_from_slice(&win_in[WINDOW - h_in..WINDOW]);
        }

        let mut b = Bits::from_bitpos(inp, data_end.min(inp.len()), start_bp)?;
        let mut o = WINDOW;
        let mut flushed = WINDOW;
        let mut hashed = WINDOW;
        let mut total_out = 0usize;
        let mut hasher = crc32fast::Hasher::new();
        let mut fp_crossed = false;

        let capture_win = |roll: &[u8], o: usize, total: usize, win_out: &mut [u8; WINDOW]| -> usize {
            let h = (h_in + total).min(WINDOW);
            if h > 0 {
                // `roll[o - h .. o]` always holds the exact last `h` bytes because `WINDOW` bytes
                // are preserved before `o` at every flush (and `win_in` seeds `[WINDOW-h_in..WINDOW]`).
                win_out[WINDOW - h..WINDOW].copy_from_slice(&roll[o - h..o]);
            }
            h
        };

        let flush_roll = |roll: &mut [u8],
                          o: &mut usize,
                          flushed: &mut usize,
                          hashed: &mut usize,
                          total_out: &mut usize,
                          hasher: &mut crc32fast::Hasher,
                          writer: &mut W,
                          final_flush: bool|
         -> Result<(), Err> {
            let end = *o;
            if end > *hashed {
                hasher.update(&roll[*hashed..end]);
                *hashed = end;
            }
            if final_flush {
                if end > *flushed {
                    writer
                        .write_all(&roll[*flushed..end])
                        .map_err(|_| "write failed")?;
                    *total_out += end - *flushed;
                    *flushed = end;
                }
                return Ok(());
            }
            if end > WINDOW {
                let emit_end = end - WINDOW;
                if emit_end > *flushed {
                    writer
                        .write_all(&roll[*flushed..emit_end])
                        .map_err(|_| "write failed")?;
                    *total_out += emit_end - *flushed;
                }
                roll.copy_within(emit_end..end, 0);
                *o = WINDOW;
                *flushed = (*flushed).saturating_sub(emit_end);
                *hashed = WINDOW;
            }
            Ok(())
        };

        loop {
            let bp = b.bit_pos();
            if let Some(ref hk) = hook {
                let target = hk.target_bp.load(Ordering::Acquire);
                if target != S1_PENDING && target != S1_NONE {
                    if bp == target {
                        flush_roll(
                            roll,
                            &mut o,
                            &mut flushed,
                            &mut hashed,
                            &mut total_out,
                            &mut hasher,
                            writer,
                            true,
                        )?;
                        let h = capture_win(roll, o, total_out, win_out);
                        *hist_out = h;
                        return Ok(DirectOutcome::HitSplit {
                            out_len: total_out,
                            end_bp: bp,
                            prefix_crc: hasher,
                            hist_len: h,
                        });
                    } else if bp > target && !fp_crossed {
                        fp_crossed = true;
                        hk.abort_c1.store(true, Ordering::Release);
                    }
                }
            }
            if let Some(st) = stop_bp {
                if bp >= st {
                    if let Some(ref hk) = hook {
                        hk.abort_c1.store(true, Ordering::Release);
                    }
                    flush_roll(
                        roll,
                        &mut o,
                        &mut flushed,
                        &mut hashed,
                        &mut total_out,
                        &mut hasher,
                        writer,
                        true,
                    )?;
                    let h = capture_win(roll, o, total_out, win_out);
                    *hist_out = h;
                    return Ok(DirectOutcome::Stopped {
                        out_len: total_out,
                        end_bp: bp,
                        crc32: hasher.finalize(),
                    });
                }
            }

            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                b.align();
                let p = b.byte_pos();
                if p + 4 > b.data_end {
                    return Err("input overrun");
                }
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                if len != !u16::from_le_bytes([inp[p + 2], inp[p + 3]]) as usize {
                    return Err("stored length mismatch");
                }
                if p + 4 + len > b.data_end {
                    return Err("input overrun");
                }
                let src = &inp[p + 4..p + 4 + len];
                let mut sp = 0usize;
                while sp < len {
                    let avail = ROLL_CAP - o;
                    if avail == 0 {
                        flush_roll(
                            roll,
                            &mut o,
                            &mut flushed,
                            &mut hashed,
                            &mut total_out,
                            &mut hasher,
                            writer,
                            false,
                        )?;
                        continue;
                    }
                    let take = (len - sp).min(avail);
                    roll[o..o + take].copy_from_slice(&src[sp..sp + take]);
                    o += take;
                    sp += take;
                }
                b = Bits {
                    inp,
                    data_end: b.data_end,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                loop {
                    match self.body_u8::<false>(&mut b, roll, o, ROLL_CAP, true)? {
                        BodyStop::End(n) => {
                            o = n;
                            break;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            flush_roll(
                                roll,
                                &mut o,
                                &mut flushed,
                                &mut hashed,
                                &mut total_out,
                                &mut hasher,
                                writer,
                                false,
                            )?;
                        }
                    }
                }
            }
            if o - hashed >= STRIPE {
                hasher.update(&roll[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                if let Some(ref hk) = hook {
                    hk.abort_c1.store(true, Ordering::Release);
                }
                flush_roll(
                    roll,
                    &mut o,
                    &mut flushed,
                    &mut hashed,
                    &mut total_out,
                    &mut hasher,
                    writer,
                    true,
                )?;
                let h = capture_win(roll, o, total_out, win_out);
                *hist_out = h;
                return Ok(DirectOutcome::Eof {
                    out_len: total_out,
                    end_bp: b.bit_pos(),
                    crc32: hasher.finalize(),
                    fp_crossed,
                });
            }
        }
    }
}

/// Bomb-safe `ISIZE` hint capped at `max(data_len * 32, 64 KiB)` and `PREALLOC_MAX_BYTES`.
#[inline]
pub fn bomb_safe_prealloc_cap(raw: &[u8], body_end: usize) -> usize {
    if body_end + 8 > raw.len() {
        return 64 * 1024;
    }
    let isize_hint = u32::from_le_bytes(raw[body_end + 4..body_end + 8].try_into().unwrap()) as usize;
    let bound = (raw.len().saturating_mul(32)).max(64 * 1024).min(PREALLOC_MAX_BYTES);
    isize_hint.min(bound).max(64 * 1024)
}

/// Full `1T direct_1t` multi-member gzip decode in `fresh` mode (bomb-safe exact `ISIZE`
/// prealloc + `L2` + inline `build_opt`, strict `data_len` trailer check).
pub fn decode_fresh_prealloc<const UNCOND_DIST_REFILL: bool>(
    padded: &[u8],
    data_len: usize,
) -> Result<(Vec<u8>, u32), Err> {
    if data_len > padded.len() {
        return Err("data_len exceeds padded buffer");
    }
    let raw = &padded[..data_len];
    let mut dec = DirectDecoder::new();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut last_crc = 0u32;
    let mut first = true;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        if first {
            let cap = bomb_safe_prealloc_cap(raw, data_len.saturating_sub(8));
            let need = cap.saturating_add(OUT_MARGIN);
            out.resize(need, 0);
            first = false;
        }
        let base_off = out.len();
        // Wait: on first member, decode directly into `out[0..]` without double-sizing.
        let (start_off, cur_out_len) = if pos == 0 {
            (0, 0)
        } else {
            (base_off, base_off)
        };
        let (end_byte, member_len, crc) = dec.decode_member_prealloc::<UNCOND_DIST_REFILL>(
            padded,
            body,
            data_len,
            &mut out,
            start_off,
        )?;
        // Truncate trailing headroom so subsequent multi-member concat appends cleanly at `member_len`.
        let final_len = start_off + member_len;
        let _ = cur_out_len;
        if end_byte + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        verify_trailer(raw, end_byte, crc, member_len as u32)?;
        out.truncate(final_len);
        pos = end_byte + 8;
        last_crc = crc;
    }
    if first {
        return Err("empty gzip input");
    }
    Ok((out, last_crc))
}

/// Full `1T direct_1t` multi-member gzip decode in `fresh` mode using `L4` ring buffer
/// (for empirical `L4` vs prealloc comparison in `fresh` mode).
pub fn decode_fresh_l4_ring<const UNCOND_DIST_REFILL: bool>(
    padded: &[u8],
    data_len: usize,
    ring_cap: usize,
) -> Result<(Vec<u8>, u32), Err> {
    let mut out = Vec::new();
    let cap = bomb_safe_prealloc_cap(&padded[..data_len.min(padded.len())], data_len.saturating_sub(8));
    out.reserve(cap);
    let (_, crc) = decode_stream_l4_ring::<UNCOND_DIST_REFILL, _>(padded, data_len, ring_cap, &mut out)?;
    Ok((out, crc))
}

/// Full `1T direct_1t` multi-member gzip decode in `stream` mode using `L4` ring buffer
/// (`128 KiB` or `192 KiB`) + inline `64 KiB` stripe CRC-32 + strict `data_len` trailer check.
pub fn decode_stream_l4_ring<const UNCOND_DIST_REFILL: bool, W: Write>(
    padded: &[u8],
    data_len: usize,
    ring_cap: usize,
    writer: &mut W,
) -> Result<(u64, u32), Err> {
    if data_len > padded.len() {
        return Err("data_len exceeds padded buffer");
    }
    let raw = &padded[..data_len];
    let mut dec = DirectDecoder::new();
    let mut pos = 0usize;
    let mut total = 0u64;
    let mut last_crc = 0u32;
    let mut saw_member = false;
    while pos < data_len {
        let body = parse_header(raw, pos)?;
        saw_member = true;
        let (end_byte, member_len, crc) =
            dec.decode_member_l4_ring::<UNCOND_DIST_REFILL, _>(padded, body, data_len, ring_cap, writer)?;
        if end_byte + 8 > data_len {
            return Err("truncated gzip trailer");
        }
        verify_trailer(raw, end_byte, crc, member_len as u32)?;
        pos = end_byte + 8;
        total += member_len;
        last_crc = crc;
    }
    if !saw_member {
        return Err("empty gzip input");
    }
    Ok((total, last_crc))
}

/// Helper to pad an unpadded slice with `IN_PAD` trailing zero bytes.
#[inline]
pub fn pad_input(raw: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(raw.len() + IN_PAD);
    v.extend_from_slice(raw);
    v.resize(raw.len() + IN_PAD, 0);
    v
}
