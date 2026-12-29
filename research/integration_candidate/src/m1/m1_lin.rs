//! Hardened, zero-`unsafe` end-to-end parallel M1-lin decoder.
//!
//! Architecture:
//! 1. Parallel block finder (`gzip::find_chunks`).
//! 2. Parallel Pass 1: `RingLinear <= 192 KiB` (`LIN_BUF_LEN = 98,304 u16` exact) producing
//!    `(Φ_k, out_len, end_bitpos, finished)`.
//! 3. Exact chaining verification & false-positive merge (Obligation (b) from `Upigz.Composition`):
//!    uncertified / failing / overrun candidate starts are dropped and merged seamlessly.
//! 4. Sequential window resolution with explicit `BOT_MARKER` propagation for short histories
//!    and chunks `< 32 KiB`.
//! 5. Parallel Pass 2: direct disjoint-slice `u8` decode (zero 2x doubling, zero cross-chunk
//!    overshoot) + stripe-fused CRC-32 (64 KiB cache-hot stripes) + `Hasher::combine` + ISIZE.
//!
//! Modes:
//! - `decode_fresh`: single contiguous output allocation per member, disjoint mutable slice writes.
//! - `decode_stream` / `decode_stream_with_scratch`: bounded recycled buffers written in order.

use crate::m1::fast::{
    dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    OUT_MARGIN, SUB,
};
use crate::fast_bce::build_opt;
use crate::lut_finder::find_chunks_parallel_nibble;
use crate::m1::gzip::{pad_input, parse_gzip_header, parse_gzip_trailer};
use crate::m1::tokens::{RingLinear, TokenDecoder, WINDOW};
use crc32fast::Hasher;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const BOT_MARKER: u16 = 0xFFFF;
const CRC_STRIPE: usize = 65536;

/// Resolved window state passed between chunks.
/// `has_bot == true` iff `slots` contains at least one `BOT_MARKER` (total history < 32 KiB).
pub struct WinState {
    pub slots: [u16; WINDOW],
    pub bytes: [u8; WINDOW],
    pub has_bot: bool,
}

impl Default for WinState {
    fn default() -> Self {
        Self {
            slots: [BOT_MARKER; WINDOW],
            bytes: [0u8; WINDOW],
            has_bot: true,
        }
    }
}

impl WinState {
    pub fn reset_empty(&mut self) {
        self.slots.fill(BOT_MARKER);
        self.has_bot = true;
    }

    pub fn from_bytes(w: &[u8; WINDOW]) -> Self {
        let mut s = Self {
            slots: [0u16; WINDOW],
            bytes: *w,
            has_bot: false,
        };
        for (d, &b) in s.slots.iter_mut().zip(w.iter()) {
            *d = b as u16;
        }
        s
    }

    /// Resolve `phi_k` through `self` into `next`.
    /// Preserves `BOT_MARKER` in unreferenced low slots when cumulative history < 32 KiB.
    pub fn resolve_into(&self, phi_k: &[u16; WINDOW], next: &mut WinState) {
        if !self.has_bot {
            let prev = &self.bytes;
            let dst = &mut next.bytes;
            for (d, &v) in dst.iter_mut().zip(phi_k.iter()) {
                *d = if v < 256 {
                    v as u8
                } else {
                    prev[(v - 256) as usize]
                };
            }
            next.has_bot = false;
        } else {
            let mut any_bot = false;
            for j in 0..WINDOW {
                let v = phi_k[j];
                let r = if v < 256 {
                    v
                } else {
                    let idx = (v - 256) as usize;
                    if idx < WINDOW {
                        self.slots[idx]
                    } else {
                        BOT_MARKER
                    }
                };
                next.slots[j] = r;
                if r == BOT_MARKER {
                    any_bot = true;
                } else {
                    next.bytes[j] = r as u8;
                }
            }
            next.has_bot = any_bot;
        }
    }
}

/// Reusable scratch for `decode_stream_with_scratch`.
#[derive(Default)]
pub struct StreamScratch {
    pub out_bufs: Vec<Vec<u8>>,
    pub phis: Vec<[u16; WINDOW]>,
    pub wins: Vec<WinState>,
    pub rings: Vec<RingLinear>,
    pub tok_decs: Vec<TokenDecoder>,
    pub u8_decs: Vec<Pass2Decoder>,
}

/// Stats returned by `decode_fresh` / `decode_stream`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecodeStats {
    pub members: usize,
    pub chunks_total: usize,
    pub finder_merges: usize,
    pub total_out_bytes: u64,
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
        let skip = (bitpos % 8) as u32;
        if pos >= inp.len() {
            return Err("input overrun");
        }
        let mut b = Bits {
            inp,
            pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        b.bb >>= skip;
        b.bc -= skip;
        Ok(b)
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
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    #[inline(always)]
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc / 8) as usize
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        (self.pos as u64 * 8) - self.bc as u64
    }
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

/// Safe, zero-overshoot, known-window `u8` Pass-2 decoder with stripe-fused CRC-32.
/// Writes directly into a disjoint `&mut [u8]` slice with zero 32 KiB prefix copy.
pub struct Pass2Decoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Default for Pass2Decoder {
    fn default() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
        }
    }
}

impl Pass2Decoder {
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

    /// Decode `[bitpos, stop_bitpos)` directly into `out[..expected_len]` with known window `prev`
    /// and stripe-fused CRC-32. Returns `(bytes_written, end_bitpos, crc32)`.
    pub fn decode_known_window_stripe(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        prev: &WinState,
        out: &mut [u8],
        fuse_crc: bool,
    ) -> Result<(usize, u64, u32), Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let limit = out.len();
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut hasher = Hasher::new();
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if fuse_crc && hashed < o {
                    hasher.update(&out[hashed..o]);
                }
                return Ok((o, bp, hasher.finalize()));
            }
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
                if o + len > limit {
                    return Err("output overrun");
                }
                out[o..o + len].copy_from_slice(src);
                o += len;
                b = Bits {
                    inp,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            } else {
                self.tables(&mut b, t)?;
                o = self.body_known(&mut b, prev, out, o, limit)?;
            }
            if fuse_crc && o - hashed >= CRC_STRIPE {
                hasher.update(&out[hashed..o]);
                hashed = o;
            }
            if last {
                b.align();
                if fuse_crc && hashed < o {
                    hasher.update(&out[hashed..o]);
                }
                return Ok((o, b.bitpos(), hasher.finalize()));
            }
        }
    }

    #[inline(never)]
    fn body_known(
        &self,
        b: &mut Bits<'_>,
        prev: &WinState,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
    ) -> Result<usize, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        let out_end = limit.saturating_sub(OUT_MARGIN);
        let has_bot = prev.has_bot;
        let prev_bytes = &prev.bytes;
        let prev_slots = &prev.slots;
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

        // Strict guard preventing limit <= OUT_MARGIN panic/overflow.
        let can_fast = limit > OUT_MARGIN && pos <= in_end && o < out_end;
        let ended = if can_fast {
            if (bc & 0xff) < 56 {
                refill!();
            }
            let mut e = lit[(bb & LM) as usize];
            'fast: loop {
                if pos > in_end || o >= out_end {
                    break false;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        out[o] = l;
                        o += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            out[o] = l;
                            o += 1;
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
                        out[o] = l;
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
                let end = o + len;
                if dst > o {
                    if has_bot {
                        for t in o..end {
                            if dst > t {
                                let v = prev_slots[WINDOW + t - dst];
                                if v >= 256 {
                                    return Err("distance too far back");
                                }
                                out[t] = v as u8;
                            } else {
                                out[t] = out[t - dst];
                            }
                        }
                    } else {
                        for t in o..end {
                            if dst > t {
                                out[t] = prev_bytes[WINDOW + t - dst];
                            } else {
                                out[t] = out[t - dst];
                            }
                        }
                    }
                } else {
                    let s = o - dst;
                    const COPY_WIN: usize = 288;
                    let (hist, tail) = out.split_at_mut(o);
                    if let Some(dest) = tail
                        .get_mut(..COPY_WIN)
                        .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                    {
                        if dst >= 32 {
                            let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
                            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
                            *d0 = *s0;
                            if len > 32 {
                                let rounded = (len + 31) & !31;
                                if dst >= rounded {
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
                                        if filled + 32 <= dst {
                                            let sa: &[u8; 32] = hist[s + filled..s + filled + 32].try_into().unwrap();
                                            let da: &mut [u8; 32] = (&mut dest[filled..filled + 32]).try_into().unwrap();
                                            *da = *sa;
                                        } else if filled >= dst {
                                            let (l, r) = dest.split_at_mut(filled);
                                            let sa: &[u8; 32] = l[filled - dst..filled - dst + 32].try_into().unwrap();
                                            let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                                            *da = *sa;
                                        } else {
                                            let h_n = (dst - filled).min(step);
                                            dest[filled..filled + h_n].copy_from_slice(&hist[s + filled..s + filled + h_n]);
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
                        } else if dst >= 8 {
                            let s0: &[u8; 8] = hist[s..s + 8].try_into().unwrap();
                            let d0: &mut [u8; 8] = (&mut dest[..8]).try_into().unwrap();
                            *d0 = *s0;
                            let mut filled = 8usize;
                            while filled < len {
                                let step = 8.min(len - filled);
                                if filled + 8 <= dst {
                                    let sa: &[u8; 8] = hist[s + filled..s + filled + 8].try_into().unwrap();
                                    let da: &mut [u8; 8] = (&mut dest[filled..filled + 8]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dst {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 8] = l[filled - dst..filled - dst + 8].try_into().unwrap();
                                    let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
                                    *da = *sa;
                                } else {
                                    let h_n = (dst - filled).min(step);
                                    dest[filled..filled + h_n].copy_from_slice(&hist[s + filled..s + filled + h_n]);
                                    if step > h_n {
                                        let rem = step - h_n;
                                        let (l, r) = dest.split_at_mut(filled + h_n);
                                        r[..rem].copy_from_slice(&l[..rem]);
                                    }
                                }
                                filled += 8;
                            }
                        } else if dst == 1 {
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
                        let mut s2 = o - dst;
                        let mut t = o;
                        if dst >= 8 {
                            w5_u8!(s2, t);
                            while t < end {
                                w5_u8!(s2, t);
                            }
                        } else if dst == 1 {
                            let v = [out[s2]; 8];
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
                                out[t] = out[s2];
                                s2 += 1;
                                t += 1;
                            }
                        }
                    }
                }
                o = end;
                continue 'fast;
            }
        } else {
            false
        };

        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(o);
        }

        // Exact checked tail loop (zero overshoot).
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
                e = lit[((e >> 16) & 0x7fff) as usize
                    + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                if o >= limit {
                    return Err("output overrun");
                }
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = (e >> 16) as u8;
                o += 1;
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
            let len = (e >> 16) as usize + extra_fast(saved, e);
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
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst == 0 || dst > WINDOW {
                return Err("distance too far back");
            }
            if o + len > limit {
                return Err("output overrun");
            }
            for t in o..o + len {
                if dst > t {
                    let idx = WINDOW + t - dst;
                    if has_bot {
                        let v = prev_slots[idx];
                        if v >= 256 {
                            return Err("distance too far back");
                        }
                        out[t] = v as u8;
                    } else {
                        out[t] = prev_bytes[idx];
                    }
                } else {
                    out[t] = out[t - dst];
                }
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(o)
    }
}

struct Pass1Chunk {
    start: u64,
    end: u64,
    out_len: usize,
    finished: bool,
    phi: [u16; WINDOW],
}

/// Run Pass 1 (`RingLinear <= 192 KiB`) with exact false-positive chaining merge
/// (Obligation (b) from `Upigz.Composition`).
fn run_pass1_and_chain(
    inp: &[u8],
    body: usize,
    body_end: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<Pass1Chunk>, usize), Err> {
    let starts = find_chunks_parallel_nibble(inp, body, body_end, chunk_bytes, threads);
    let n0 = starts.len() - 1;
    let mut raw: Vec<Result<Pass1Chunk, Err>> = Vec::with_capacity(n0);
    for _ in 0..n0 {
        raw.push(Err("uninitialized"));
    }

    if threads <= 1 || n0 <= 1 {
        let mut dec = TokenDecoder::default();
        let mut ring = RingLinear::default();
        for k in 0..n0 {
            let mut phi = [0u16; WINDOW];
            let r = dec.run_linring(inp, starts[k], starts[k + 1], &mut ring, &mut phi);
            raw[k] = r.map(|o| Pass1Chunk {
                start: starts[k],
                end: o.end_bitpos,
                out_len: o.out_len,
                finished: o.finished,
                phi,
            });
        }
    } else {
        let next = AtomicUsize::new(0);
        let slots: Vec<Mutex<&mut Result<Pass1Chunk, Err>>> =
            raw.iter_mut().map(Mutex::new).collect();
        std::thread::scope(|sc| {
            for _ in 0..threads.min(n0) {
                sc.spawn(|| {
                    let mut dec = TokenDecoder::default();
                    let mut ring = RingLinear::default();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= n0 {
                            break;
                        }
                        let mut phi = [0u16; WINDOW];
                        let r =
                            dec.run_linring(inp, starts[k], starts[k + 1], &mut ring, &mut phi);
                        **slots[k].lock().unwrap() = r.map(|o| Pass1Chunk {
                            start: starts[k],
                            end: o.end_bitpos,
                            out_len: o.out_len,
                            finished: o.finished,
                            phi,
                        });
                    }
                });
            }
        });
    }

    // Exact chaining & fallback merge.
    let mut dec = TokenDecoder::default();
    let mut ring = RingLinear::default();
    let mut merged: Vec<Pass1Chunk> = Vec::with_capacity(n0);
    let mut merges = 0usize;
    let mut k = 0usize;

    while k < n0 {
        let cur = match std::mem::replace(&mut raw[k], Err("consumed")) {
            Ok(c) => c,
            Err(e) => return Err(e),
        };
        // If this chunk finished the stream early (e.g. ran past a planted false positive!),
        // we are done with the member — all remaining candidate starts are discarded!
        if cur.finished {
            if k + 1 < n0 {
                merges += n0 - (k + 1);
            }
            merged.push(cur);
            break;
        }
        // Not finished: must match next candidate start exactly to certify it.
        if k + 1 == n0 {
            return Err("incomplete DEFLATE stream");
        }
        if cur.end == starts[k + 1] && raw[k + 1].is_ok() {
            merged.push(cur);
            k += 1;
            continue;
        }
        // Obligation (b) fallback merge: `starts[k + 1]` is uncertified (false positive or
        // misaligned). Drop `starts[k + 1]` and advance target until certified or finished.
        let mut target_idx = k + 2;
        loop {
            merges += 1;
            let stop = if target_idx <= n0 {
                starts[target_idx]
            } else {
                u64::MAX
            };
            let mut phi = [0u16; WINDOW];
            let o = dec.run_linring(inp, cur.start, stop, &mut ring, &mut phi)?;
            let c = Pass1Chunk {
                start: cur.start,
                end: o.end_bitpos,
                out_len: o.out_len,
                finished: o.finished,
                phi,
            };
            if c.finished {
                if target_idx < n0 {
                    merges += n0 - target_idx;
                }
                merged.push(c);
                return Ok((merged, merges));
            }
            if target_idx < n0 && c.end == starts[target_idx] && raw[target_idx].is_ok() {
                merged.push(c);
                k = target_idx;
                break;
            }
            if target_idx >= n0 {
                return Err("incomplete DEFLATE stream");
            }
            target_idx += 1;
        }
    }
    Ok((merged, merges))
}

/// End-to-end parallel M1-lin fresh-output decoder.
/// Allocates one contiguous buffer per member (no 2x doubling, disjoint mutable slice writes),
/// supports multi-member gzip (incl. 2-byte `"[\n"`), `< 32 KiB` chunks, short histories (`BOT`),
/// `FHCRC`, and false-positive chaining merge.
pub fn decode_fresh(
    raw_gz: &[u8],
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, DecodeStats), Err> {
    if raw_gz.is_empty() {
        return Err("empty gzip input");
    }
    let padded = pad_input(raw_gz);
    decode_fresh_padded(&padded, raw_gz.len(), threads, chunk_bytes)
}

pub fn decode_fresh_padded(
    padded: &[u8],
    raw_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, DecodeStats), Err> {
    decode_fresh_padded_inner(padded, raw_len, threads, chunk_bytes, None)
}

pub fn decode_fresh_into_padded(
    padded: &[u8],
    raw_len: usize,
    threads: usize,
    chunk_bytes: usize,
    dst: &mut [u8],
) -> Result<DecodeStats, Err> {
    decode_fresh_padded_inner(padded, raw_len, threads, chunk_bytes, Some(dst)).map(|(_, st)| st)
}

fn decode_fresh_padded_inner(
    padded: &[u8],
    raw_len: usize,
    threads: usize,
    chunk_bytes: usize,
    mut external_dst: Option<&mut [u8]>,
) -> Result<(Vec<u8>, DecodeStats), Err> {
    if raw_len == 0 {
        return Err("empty gzip input");
    }
    let raw_gz = &padded[..raw_len];
    let mut output = Vec::new();
    let mut ext_off = 0usize;
    let mut stats = DecodeStats::default();
    let mut at = 0usize;

    while at < raw_len {
        let body = parse_gzip_header(raw_gz, at)?;
        if raw_len.saturating_sub(body) < 8 {
            return Err("truncated gzip body");
        }
        let body_end = raw_len - 8;
        let (chunks, merges) = run_pass1_and_chain(padded, body, body_end, threads, chunk_bytes)?;
        stats.members += 1;
        stats.chunks_total += chunks.len();
        stats.finder_merges += merges;

        let last_end_bitpos = chunks.last().ok_or("empty chunk list")?.end;
        let trailer_at = (last_end_bitpos / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }
        let (want_crc, want_isize, next_at) = parse_gzip_trailer(raw_gz, trailer_at)?;

        // Compute exact member length & sequential resolved windows.
        let mut total_member_len = 0usize;
        let mut wins: Vec<WinState> = Vec::with_capacity(chunks.len());
        let mut cur_win = WinState::default();
        for c in &chunks {
            total_member_len = total_member_len
                .checked_add(c.out_len)
                .ok_or("output size overflow")?;
            let mut next_win = WinState::default();
            cur_win.resolve_into(&c.phi, &mut next_win);
            wins.push(cur_win);
            cur_win = next_win;
        }

        // Single contiguous allocation for the member (zero 2x doubling!), or caller backing slice.
        let base_off = if let Some(ref dst) = external_dst {
            if ext_off.checked_add(total_member_len).map_or(true, |end| end > dst.len()) {
                return Err("output buffer too small");
            }
            ext_off
        } else {
            let b = output.len();
            if total_member_len > 0 {
                output.resize(b + total_member_len, 0);
            }
            b
        };

        // Pass 2: parallel direct disjoint-slice `u8` decode + stripe-fused CRC-32.
        let n = chunks.len();
        let mut crcs = vec![0u32; n];
        let member_dst: &mut [u8] = if let Some(ref mut dst) = external_dst {
            &mut dst[base_off..base_off + total_member_len]
        } else {
            &mut output[base_off..base_off + total_member_len]
        };
        if n == 1 || threads <= 1 {
            let mut dec = Pass2Decoder::default();
            let mut rest = member_dst;
            for k in 0..n {
                let (dst, tail) = rest.split_at_mut(chunks[k].out_len);
                rest = tail;
                let (written, end_bp, crc) = dec.decode_known_window_stripe(
                    &padded,
                    chunks[k].start,
                    chunks[k].end,
                    &wins[k],
                    dst,
                    true,
                )?;
                if written != chunks[k].out_len || end_bp != chunks[k].end {
                    return Err("pass 2 length mismatch");
                }
                crcs[k] = crc;
            }
        } else {
            let mut slices: Vec<&mut [u8]> = Vec::with_capacity(n);
            let mut rest = member_dst;
            for c in &chunks {
                let (dst, tail) = rest.split_at_mut(c.out_len);
                slices.push(dst);
                rest = tail;
            }
            let next = AtomicUsize::new(0);
            let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
            let slice_slots: Vec<Mutex<&mut [u8]>> = slices.into_iter().map(Mutex::new).collect();
            let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
            std::thread::scope(|sc| {
                for _ in 0..threads.min(n) {
                    sc.spawn(|| {
                        let mut dec = Pass2Decoder::default();
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            if k >= n {
                                break;
                            }
                            let mut dst = slice_slots[k].lock().unwrap();
                            let r = dec.decode_known_window_stripe(
                                &padded,
                                chunks[k].start,
                                chunks[k].end,
                                &wins[k],
                                &mut dst,
                                true,
                            );
                            match r {
                                Ok((written, end_bp, crc))
                                    if written == chunks[k].out_len && end_bp == chunks[k].end =>
                                {
                                    **crc_slots[k].lock().unwrap() = crc;
                                }
                                Ok(_) => {
                                    *err.lock().unwrap() = Err("pass 2 length mismatch");
                                    break;
                                }
                                Err(e) => {
                                    *err.lock().unwrap() = Err(e);
                                    break;
                                }
                            }
                        }
                    });
                }
            });
            err.into_inner().unwrap()?;
        }

        // Combine chunk CRCs + check ISIZE mod 2^32.
        let mut combined = Hasher::new();
        for k in 0..n {
            let mut h = Hasher::new_with_initial(crcs[k]);
            // Note: `crc32fast::Hasher::combine` combines two completed CRCs given len of rhs.
            let _ = &mut h;
            if k == 0 {
                combined = Hasher::new_with_initial_len(crcs[0], chunks[0].out_len as u64);
            } else {
                let rhs = Hasher::new_with_initial_len(crcs[k], chunks[k].out_len as u64);
                combined.combine(&rhs);
            }
        }
        let got_crc = combined.finalize();
        if got_crc != want_crc {
            return Err("CRC-32 mismatch");
        }
        if (total_member_len as u32) != want_isize {
            return Err("ISIZE mismatch");
        }

        stats.total_out_bytes += total_member_len as u64;
        if external_dst.is_some() {
            ext_off += total_member_len;
        }
        at = next_at;
    }

    Ok((output, stats))
}

/// End-to-end parallel M1-lin streaming decoder using bounded recycled buffers.
pub fn decode_stream(
    raw_gz: &[u8],
    threads: usize,
    chunk_bytes: usize,
    sink: &mut impl Write,
) -> Result<DecodeStats, Err> {
    let mut scratch = StreamScratch::default();
    decode_stream_with_scratch(raw_gz, threads, chunk_bytes, sink, &mut scratch)
}

/// Streaming M1-lin decoder reusing caller-owned `StreamScratch` across calls (zero steady-state
/// output page faults).
pub fn decode_stream_with_scratch(
    raw_gz: &[u8],
    threads: usize,
    chunk_bytes: usize,
    sink: &mut impl Write,
    scratch: &mut StreamScratch,
) -> Result<DecodeStats, Err> {
    if raw_gz.is_empty() {
        return Err("empty gzip input");
    }
    let padded = pad_input(raw_gz);
    let cap = (threads.max(1) * 2).max(2);
    decode_stream_padded_with_scratch(&padded, raw_gz.len(), threads, chunk_bytes, cap, sink, scratch)
}

pub fn decode_stream_padded_with_scratch(
    padded: &[u8],
    raw_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    sink: &mut impl Write,
    scratch: &mut StreamScratch,
) -> Result<DecodeStats, Err> {
    if raw_len == 0 {
        return Err("empty gzip input");
    }
    let raw_gz = &padded[..raw_len];
    let mut stats = DecodeStats::default();
    let mut at = 0usize;
    let batch_size = cap.max(1);

    while scratch.out_bufs.len() < batch_size {
        scratch.out_bufs.push(Vec::new());
    }
    while scratch.wins.len() < batch_size {
        scratch.wins.push(WinState::default());
    }
    while scratch.u8_decs.len() < batch_size {
        scratch.u8_decs.push(Pass2Decoder::default());
    }

    while at < raw_len {
        let body = parse_gzip_header(raw_gz, at)?;
        if raw_len.saturating_sub(body) < 8 {
            return Err("truncated gzip body");
        }
        let body_end = raw_len - 8;
        let (chunks, merges) = run_pass1_and_chain(padded, body, body_end, threads, chunk_bytes)?;
        stats.members += 1;
        stats.chunks_total += chunks.len();
        stats.finder_merges += merges;

        let last_end_bitpos = chunks.last().ok_or("empty chunk list")?.end;
        let trailer_at = (last_end_bitpos / 8) as usize;
        if trailer_at < body || trailer_at > body_end {
            return Err("truncated gzip trailer");
        }
        let (want_crc, want_isize, next_at) = parse_gzip_trailer(raw_gz, trailer_at)?;

        let mut cur_win = WinState::default();
        let mut combined = Hasher::new();
        let mut total_member_len = 0u64;
        let mut first_chunk = true;

        let mut base = 0usize;
        while base < chunks.len() {
            let b_len = (chunks.len() - base).min(batch_size);
            // Resolve windows sequentially for this bounded batch.
            for i in 0..b_len {
                let mut next_win = WinState::default();
                cur_win.resolve_into(&chunks[base + i].phi, &mut next_win);
                scratch.wins[i] = cur_win;
                cur_win = next_win;
            }
            // Prepare recycled chunk output buffers.
            for i in 0..b_len {
                let need = chunks[base + i].out_len;
                let buf = &mut scratch.out_bufs[i];
                if buf.len() < need {
                    buf.resize(need, 0);
                }
            }

            let mut crcs = vec![0u32; b_len];
            if b_len == 1 || threads <= 1 {
                for i in 0..b_len {
                    let c = &chunks[base + i];
                    let (written, end_bp, crc) = scratch.u8_decs[i].decode_known_window_stripe(
                        &padded,
                        c.start,
                        c.end,
                        &scratch.wins[i],
                        &mut scratch.out_bufs[i][..c.out_len],
                        true,
                    )?;
                    if written != c.out_len || end_bp != c.end {
                        return Err("pass 2 length mismatch");
                    }
                    crcs[i] = crc;
                }
            } else {
                let next = AtomicUsize::new(0);
                let err: Mutex<Result<(), Err>> = Mutex::new(Ok(()));
                let bufs: Vec<Mutex<&mut Vec<u8>>> = scratch.out_bufs[..b_len]
                    .iter_mut()
                    .map(Mutex::new)
                    .collect();
                let decs: Vec<Mutex<&mut Pass2Decoder>> = scratch.u8_decs[..b_len]
                    .iter_mut()
                    .map(Mutex::new)
                    .collect();
                let crc_slots: Vec<Mutex<&mut u32>> = crcs.iter_mut().map(Mutex::new).collect();
                let wins_ref = &scratch.wins[..b_len];
                std::thread::scope(|sc| {
                    for _ in 0..threads.min(b_len) {
                        sc.spawn(|| {
                            loop {
                                let i = next.fetch_add(1, Ordering::Relaxed);
                                if i >= b_len {
                                    break;
                                }
                                let c = &chunks[base + i];
                                let mut buf = bufs[i].lock().unwrap();
                                let mut dec = decs[i].lock().unwrap();
                                let r = dec.decode_known_window_stripe(
                                    &padded,
                                    c.start,
                                    c.end,
                                    &wins_ref[i],
                                    &mut buf[..c.out_len],
                                    true,
                                );
                                match r {
                                    Ok((written, end_bp, crc))
                                        if written == c.out_len && end_bp == c.end =>
                                    {
                                        **crc_slots[i].lock().unwrap() = crc;
                                    }
                                    Ok(_) => {
                                        *err.lock().unwrap() = Err("pass 2 length mismatch");
                                        break;
                                    }
                                    Err(e) => {
                                        *err.lock().unwrap() = Err(e);
                                        break;
                                    }
                                }
                            }
                        });
                    }
                });
                err.into_inner().unwrap()?;
            }

            // Emit batch bytes in order and combine CRCs.
            for i in 0..b_len {
                let c = &chunks[base + i];
                sink.write_all(&scratch.out_bufs[i][..c.out_len])
                    .map_err(|_| "write failed")?;
                let rhs = Hasher::new_with_initial_len(crcs[i], c.out_len as u64);
                if first_chunk {
                    combined = rhs;
                    first_chunk = false;
                } else {
                    combined.combine(&rhs);
                }
                total_member_len += c.out_len as u64;
            }
            base += b_len;
        }

        let got_crc = combined.finalize();
        if got_crc != want_crc {
            return Err("CRC-32 mismatch");
        }
        if (total_member_len as u32) != want_isize {
            return Err("ISIZE mismatch");
        }

        stats.total_out_bytes += total_member_len;
        at = next_at;
    }

    Ok(stats)
}
