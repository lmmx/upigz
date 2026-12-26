//! M2: Direct Byte Materialisation + Sparse Marker/Bitmap Patching (M2a, M2b, M2c)
//! plus `u16_ring` (F2 reference).
//!
//! Uses `fast.rs`'s Huffman table builder and entry encoding unchanged.

use crate::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    SLACK, SUB,
};
use crate::m4::{WindowMap, REF_BASE, WINDOW};

pub const MASK: usize = WINDOW - 1;
const OUT_MARGIN: usize = 258 + 64;
const LM: u64 = (1 << LB) - 1;
const DM: u64 = (1 << DB) - 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub out_off: u32,
    pub win_idx: u16,
    pub len: u16,
}

/// Statistics captured during a single speculative chunk decode (untimed or lightweight).
#[derive(Clone, Copy, Debug, Default)]
pub struct ChunkStats {
    pub out_len: usize,
    pub markers: usize,
    pub runs: usize,
    pub distinct_win_refs: usize,
    pub switched_at: Option<usize>, // M2b: byte offset where live_markers hit 0
    pub stored_blocks: usize,
    pub fixed_blocks: usize,
    pub dynamic_blocks: usize,
}

// ---------------------------------------------------------------------------
// Bit reader (identical semantics to fast.rs)
// ---------------------------------------------------------------------------

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(inp: &'a [u8], bitpos: u64) -> Result<Bits<'a>, Err> {
        let mut b = Bits {
            inp,
            pos: (bitpos / 8) as usize,
            bb: 0,
            bc: 0,
        };
        let skip = (bitpos % 8) as u32;
        if skip != 0 {
            b.take(skip)?;
        }
        Ok(b)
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
    fn take(&mut self, n: u32) -> Result<u32, Err> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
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

// ---------------------------------------------------------------------------
// Rolling 32 KiB marker bitset helpers (`[u64; 512]`, 4 KiB L1-resident)
// ---------------------------------------------------------------------------

#[inline(always)]
fn bm_get(bm: &[u64; WINDOW / 64], idx: usize) -> bool {
    (bm[idx >> 6] >> (idx & 63)) & 1 != 0
}

#[inline(always)]
fn bm_set(bm: &mut [u64; WINDOW / 64], idx: usize) {
    bm[idx >> 6] |= 1u64 << (idx & 63);
}

#[inline(always)]
fn bm_clr(bm: &mut [u64; WINDOW / 64], idx: usize) {
    bm[idx >> 6] &= !(1u64 << (idx & 63));
}

/// Returns true if any bit in `[start, start + len)` (mod `WINDOW`, `len <= WINDOW`) is 1.
#[inline(always)]
fn bm_any_range(bm: &[u64; WINDOW / 64], start: usize, mut len: usize) -> bool {
    let mut pos = start & MASK;
    while len > 0 {
        let wi = pos >> 6;
        let bo = pos & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        if bm[wi] & mask != 0 {
            return true;
        }
        pos = (pos + take) & MASK;
        len -= take;
    }
    false
}

/// Clears all bits in `[start, start + len)` (mod `WINDOW`, `len <= WINDOW`).
#[inline(always)]
fn bm_clear_range(bm: &mut [u64; WINDOW / 64], start: usize, mut len: usize) {
    let mut pos = start & MASK;
    while len > 0 {
        let wi = pos >> 6;
        let bo = pos & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        bm[wi] &= !mask;
        pos = (pos + take) & MASK;
        len -= take;
    }
}

/// Clears all bits in `[start, start + len)` (mod `WINDOW`), returning how many 1-bits were cleared.
#[inline(always)]
fn bm_clear_range_count(bm: &mut [u64; WINDOW / 64], start: usize, mut len: usize) -> usize {
    let mut cleared = 0usize;
    let mut pos = start & MASK;
    while len > 0 {
        let wi = pos >> 6;
        let bo = pos & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        let hit = bm[wi] & mask;
        cleared += hit.count_ones() as usize;
        bm[wi] &= !mask;
        pos = (pos + take) & MASK;
        len -= take;
    }
    cleared
}

/// Sets all bits in `[start, start + len)` (mod `WINDOW`).
#[inline(always)]
fn bm_set_range(bm: &mut [u64; WINDOW / 64], start: usize, mut len: usize) {
    let mut pos = start & MASK;
    while len > 0 {
        let wi = pos >> 6;
        let bo = pos & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        bm[wi] |= mask;
        pos = (pos + take) & MASK;
        len -= take;
    }
}

/// Sets all bits in `[start, start + len)` (mod `WINDOW`), returning how many 0-bits became 1.
#[inline(always)]
fn bm_set_range_count(bm: &mut [u64; WINDOW / 64], start: usize, mut len: usize) -> usize {
    let mut added = 0usize;
    let mut pos = start & MASK;
    while len > 0 {
        let wi = pos >> 6;
        let bo = pos & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        let prev = bm[wi] & mask;
        added += take - prev.count_ones() as usize;
        bm[wi] |= mask;
        pos = (pos + take) & MASK;
        len -= take;
    }
    added
}

/// Sets bits `[start, start + len)` in a linear `Vec<u64>` output bitmap (pre-sized, zero-initialized).
#[inline(always)]
fn out_bm_set_range(out_bm: &mut [u64], mut start: usize, mut len: usize) {
    while len > 0 {
        let wi = start >> 6;
        let bo = start & 63;
        let take = (64 - bo).min(len);
        let mask = if take == 64 {
            !0u64
        } else {
            ((1u64 << take) - 1) << bo
        };
        out_bm[wi] |= mask;
        start += take;
        len -= take;
    }
}

/// Fast marker-free byte copy (same safe word-copy strategy as `fast.rs`).
#[inline(always)]
fn copy_bytes_fast(out: &mut [u8], o: usize, dst: usize, len: usize) {
    let end = o + len;
    let mut s = o - dst;
    let mut t = o;
    if dst >= 8 {
        macro_rules! w5 {
            () => {
                let v: [u8; 8] = out[s..s + 8].try_into().unwrap();
                out[t..t + 8].copy_from_slice(&v);
                let v: [u8; 8] = out[s + 8..s + 16].try_into().unwrap();
                out[t + 8..t + 16].copy_from_slice(&v);
                let v: [u8; 8] = out[s + 16..s + 24].try_into().unwrap();
                out[t + 16..t + 24].copy_from_slice(&v);
                let v: [u8; 8] = out[s + 24..s + 32].try_into().unwrap();
                out[t + 24..t + 32].copy_from_slice(&v);
                let v: [u8; 8] = out[s + 32..s + 40].try_into().unwrap();
                out[t + 32..t + 40].copy_from_slice(&v);
                s += 40;
                t += 40;
            };
        }
        w5!();
        while t < end {
            w5!();
        }
    } else if dst == 1 {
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
}

// ---------------------------------------------------------------------------
// Shared Huffman table state
// ---------------------------------------------------------------------------

pub struct Tables {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
        }
    }
}

impl Tables {
    fn load(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build(&mut self.dist[..], &l[288..320], DB, dist_entry)
            }
            2 => self.dynamic_header(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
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
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)
    }

    /// Pure byte-only block body (identical control flow to `fast.rs`'s `body::<u8>`).
    #[inline(never)]
    fn body_u8(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        grow: bool,
    ) -> Result<(bool, usize), Err> {
        let lit = &self.lit;
        let dist = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        let out_end = limit.saturating_sub(OUT_MARGIN);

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
        if !(pos > in_end || o > out_end) && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end || o > out_end {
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst > o {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            copy_bytes_fast(out, o, dst, len);
            o += len;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((true, o));
        }
        loop {
            if grow && o + 258 > limit {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok((false, o));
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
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
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o {
                return Err("distance too far back");
            }
            if o + len > limit {
                return Err("output overrun");
            }
            for t in o..o + len {
                out[t] = out[t - dst];
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((true, o))
    }
}

/// Output produced by speculative decode (`m2a`, `m2b`, `m2c`).
pub struct SparseOut {
    pub out: Vec<u8>,
    pub out_bm: Vec<u64>,     // used by M2a, M2b
    pub marker_idx: Vec<u16>, // used by M2a, M2b
    pub spans: Vec<Span>,     // used by M2c
    pub len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub switched_at: Option<usize>,
    pub markers: usize,
    pub stored_blocks: usize,
    pub fixed_blocks: usize,
    pub dynamic_blocks: usize,
}

impl Default for SparseOut {
    fn default() -> Self {
        Self {
            out: Vec::new(),
            out_bm: Vec::new(),
            marker_idx: Vec::new(),
            spans: Vec::new(),
            len: 0,
            end_bitpos: 0,
            finished: false,
            switched_at: None,
            markers: 0,
            stored_blocks: 0,
            fixed_blocks: 0,
            dynamic_blocks: 0,
        }
    }
}

impl SparseOut {
    /// Reset logical lengths while retaining warm allocations (matching benchmark pool reuse).
    pub fn reset(&mut self) {
        self.out_bm.clear();
        self.marker_idx.clear();
        self.spans.clear();
        self.len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.switched_at = None;
        self.markers = 0;
        self.stored_blocks = 0;
        self.fixed_blocks = 0;
        self.dynamic_blocks = 0;
    }

    pub fn peak_bytes_m2a(&self) -> usize {
        self.len + self.out_bm.len() * 8 + self.marker_idx.len() * 2 + WINDOW * 2 + WINDOW / 8
    }

    pub fn peak_bytes_m2a_chunk_only(&self) -> usize {
        self.len + ((self.len + 63) / 64) * 8 + self.marker_idx.len() * 2
    }

    pub fn peak_bytes_m2c(&self) -> usize {
        self.len + self.spans.len() * std::mem::size_of::<Span>() + WINDOW * 2 + WINDOW / 8
    }

    pub fn peak_bytes_m2c_chunk_only(&self) -> usize {
        self.len + self.spans.len() * std::mem::size_of::<Span>()
    }
}

#[inline(always)]
fn ensure_out_bm(buf: &mut SparseOut, upto_bytes: usize) {
    let need = (upto_bytes + 63) / 64;
    if buf.out_bm.len() < need {
        buf.out_bm.resize(need, 0);
    }
}

// ---------------------------------------------------------------------------
// Rolling-state decoder shared by M2a, M2b, M2c
// ---------------------------------------------------------------------------

pub struct M2Decoder {
    tables: Tables,
    win_bm: Box<[u64; WINDOW / 64]>,
    win_idx: Box<[u16; WINDOW]>,
    live_markers: usize,
}

impl Default for M2Decoder {
    fn default() -> Self {
        Self {
            tables: Tables::default(),
            win_bm: Box::new([!0u64; WINDOW / 64]),
            win_idx: vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap(),
            live_markers: WINDOW,
        }
    }
}

impl M2Decoder {
    fn init_window(&mut self) {
        self.win_bm.fill(!0u64);
        for (i, w) in self.win_idx.iter_mut().enumerate() {
            *w = i as u16;
        }
        self.live_markers = WINDOW;
    }

    /// Extract outgoing 32 KiB `WindowMap` at the end of a chunk decoded to length `o`.
    pub fn extract_window_map(&self, out: &[u8], o: usize, switched: bool, dst: &mut WindowMap) {
        if switched {
            let take = o.min(WINDOW);
            let start = WINDOW - take;
            for s in dst.slots[..start].iter_mut() {
                *s = crate::m4::BOT;
            }
            for (d, &b) in dst.slots[start..].iter_mut().zip(&out[o - take..o]) {
                *d = b as u16;
            }
            return;
        }
        let d = &mut *dst.slots;
        let bm = &*self.win_bm;
        let wi = &*self.win_idx;
        for j in 0..WINDOW {
            let r = (o + j) & MASK;
            if bm_get(bm, r) {
                d[j] = REF_BASE + wi[r];
            } else {
                // Non-marker slot is guaranteed to have been written within `[0, o)`.
                d[j] = out[o + j - WINDOW] as u16;
            }
        }
    }

    /// Decode one chunk using M2a (byte + bitmap + marker index stream).
    pub fn run_m2a(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        buf: &mut SparseOut,
    ) -> Result<(), Err> {
        self.run_inner::<false, false>(inp, bitpos, stop_bitpos, buf)
    }

    /// Decode one chunk using M2b (M2a + exact `live_markers` tracking + instant switch to u8).
    pub fn run_m2b(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        buf: &mut SparseOut,
    ) -> Result<(), Err> {
        self.run_inner::<true, false>(inp, bitpos, stop_bitpos, buf)
    }

    /// Decode one chunk using M2c (byte + coalesced span patch log `(out_off, win_idx, len)`).
    pub fn run_m2c(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        buf: &mut SparseOut,
    ) -> Result<(), Err> {
        self.run_inner::<false, true>(inp, bitpos, stop_bitpos, buf)
    }

    fn run_inner<const TRACK_LIVE: bool, const SPANS: bool>(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        buf: &mut SparseOut,
    ) -> Result<(), Err> {
        self.init_window();
        buf.reset();
        let mut b = Bits::at(inp, bitpos)?;
        let mut o = 0usize;
        let mut switched = false;

        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                buf.len = o;
                buf.end_bitpos = bp;
                buf.finished = false;
                if !SPANS {
                    let exact_words = (o + 63) / 64;
                    buf.out_bm.truncate(exact_words);
                }
                return Ok(());
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            match t {
                0 => {
                    buf.stored_blocks += 1;
                    if buf.out.len() < o + 65536 + SLACK {
                        buf.out.resize((buf.out.len() * 2).max(o + 65536 + SLACK), 0);
                    }
                    let lim = buf.out.len() - SLACK;
                    b.align();
                    let p = b.byte_pos();
                    let h = inp.get(p..p + 4).ok_or("input overrun")?;
                    let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                    if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                        return Err("stored length mismatch");
                    }
                    let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                    if o + len > lim {
                        return Err("output overrun");
                    }
                    buf.out[o..o + len].copy_from_slice(src);
                    if !switched {
                        if !SPANS {
                            ensure_out_bm(buf, o + len);
                        }
                        if TRACK_LIVE {
                            let c = bm_clear_range_count(&mut self.win_bm, o, len);
                            self.live_markers -= c;
                            if self.live_markers == 0 {
                                switched = true;
                                buf.switched_at = Some(o + len);
                            }
                        } else {
                            bm_clear_range(&mut self.win_bm, o, len);
                        }
                    }
                    o += len;
                    b = Bits {
                        inp,
                        pos: p + 4 + len,
                        bb: 0,
                        bc: 0,
                    };
                }
                1 | 2 => {
                    if t == 1 {
                        buf.fixed_blocks += 1;
                    } else {
                        buf.dynamic_blocks += 1;
                    }
                    self.tables.load(&mut b, t)?;
                    loop {
                        if buf.out.len() < o + (1 << 20) + SLACK {
                            buf.out
                                .resize((buf.out.len() * 2).max(o + (1 << 20) + SLACK), 0);
                        }
                        let lim = buf.out.len() - SLACK;
                        if switched {
                            let (ended, no) =
                                self.tables.body_u8(&mut b, &mut buf.out, o, lim, true)?;
                            o = no;
                            if ended {
                                break;
                            }
                        } else {
                            if !SPANS {
                                ensure_out_bm(buf, lim);
                            }
                            let (ended, no, did_switch) =
                                self.body_sparse::<TRACK_LIVE, SPANS>(&mut b, buf, o, lim)?;
                            o = no;
                            if did_switch {
                                switched = true;
                                buf.switched_at = Some(o);
                            }
                            if ended {
                                break;
                            }
                        }
                    }
                }
                _ => return Err("invalid block type"),
            }
            if last {
                b.align();
                buf.len = o;
                buf.end_bitpos = b.bitpos();
                buf.finished = true;
                if !SPANS {
                    let exact_words = (o + 63) / 64;
                    buf.out_bm.truncate(exact_words);
                }
                return Ok(());
            }
        }
    }

    #[inline(never)]
    fn body_sparse<const TRACK_LIVE: bool, const SPANS: bool>(
        &mut self,
        b: &mut Bits<'_>,
        buf: &mut SparseOut,
        mut o: usize,
        limit: usize,
    ) -> Result<(bool, usize, bool), Err> {
        let lit = &self.tables.lit;
        let dist = &self.tables.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        let out_end = limit.saturating_sub(OUT_MARGIN);
        let out = &mut buf.out;
        let out_bm = &mut buf.out_bm;
        let marker_idx = &mut buf.marker_idx;
        let spans = &mut buf.spans;
        let win_bm = &mut self.win_bm;
        let win_idx = &mut self.win_idx;
        let mut live = self.live_markers;
        let mut markers = buf.markers;

        #[inline(always)]
        fn push_marker_span(spans: &mut Vec<Span>, t: usize, wi: u16) {
            if let Some(last) = spans.last_mut() {
                if last.out_off as usize + last.len as usize == t
                    && last.win_idx as usize + last.len as usize == wi as usize
                    && last.len < u16::MAX
                {
                    last.len += 1;
                    return;
                }
            }
            spans.push(Span {
                out_off: t as u32,
                win_idx: wi,
                len: 1,
            });
        }

        macro_rules! clear_lit {
            ($idx:expr) => {{
                let r = $idx & MASK;
                let wi = r >> 6;
                let bit = 1u64 << (r & 63);
                if TRACK_LIVE {
                    let old = (win_bm[wi] >> (r & 63)) & 1;
                    live -= old as usize;
                }
                win_bm[wi] &= !bit;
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

        if !(pos > in_end || o > out_end) && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let mut switched_now = false;
        let ended = 'fast: loop {
            if pos > in_end || o > out_end {
                break false;
            }
            if TRACK_LIVE && live == 0 {
                switched_now = true;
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
                clear_lit!(o);
                o += 1;
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    out[o] = l;
                    clear_lit!(o);
                    o += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        out[o] = l;
                        clear_lit!(o);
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    out[o] = l;
                    clear_lit!(o);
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst > o + WINDOW {
                return Err("distance too far back");
            }
            // Preload next entry + refill before match copy
            e = lit[(bb & LM) as usize];
            refill!();

            // Check whether the source pattern contains any markers.
            let s0 = o.wrapping_sub(dst) & MASK;
            let check_len = len.min(dst);
            if !bm_any_range(win_bm, s0, check_len) {
                // Fast marker-free match! `dst <= o` is guaranteed because all slots < 0 are markers.
                copy_bytes_fast(out, o, dst, len);
                if TRACK_LIVE {
                    live -= bm_clear_range_count(win_bm, o, len);
                } else {
                    bm_clear_range(win_bm, o, len);
                }
            } else if dst == 1 {
                // Entire match is a repeat of a single marker slot.
                let wi = win_idx[s0];
                out[o..o + len].fill(0);
                if TRACK_LIVE {
                    live += bm_set_range_count(win_bm, o, len);
                } else {
                    bm_set_range(win_bm, o, len);
                }
                for k in 0..len {
                    win_idx[(o + k) & MASK] = wi;
                }
                if SPANS {
                    for k in 0..len {
                        push_marker_span(spans, o + k, wi);
                    }
                } else {
                    out_bm_set_range(out_bm, o, len);
                    marker_idx.resize(marker_idx.len() + len, wi);
                }
                markers += len;
            } else {
                // General match containing at least one marker (handles overlap dst < len and
                // wraparound cleanly: forward single-step never aliases dst > len).
                for k in 0..len {
                    let t = o + k;
                    let sr = t.wrapping_sub(dst) & MASK;
                    let tr = t & MASK;
                    if bm_get(win_bm, sr) {
                        let wi = win_idx[sr];
                        out[t] = 0;
                        if TRACK_LIVE {
                            let old = bm_get(win_bm, tr) as usize;
                            live = live + 1 - old;
                        }
                        bm_set(win_bm, tr);
                        win_idx[tr] = wi;
                        if SPANS {
                            push_marker_span(spans, t, wi);
                        } else {
                            out_bm[t >> 6] |= 1u64 << (t & 63);
                            marker_idx.push(wi);
                        }
                        markers += 1;
                    } else {
                        out[t] = out[t - dst];
                        if TRACK_LIVE {
                            let old = bm_get(win_bm, tr) as usize;
                            live -= old;
                        }
                        bm_clr(win_bm, tr);
                    }
                }
            }
            o += len;
            continue 'fast;
        };

        bc &= 0xff;
        self.live_markers = live;
        buf.markers = markers;
        if switched_now {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((false, o, true));
        }
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((true, o, false));
        }

        // ---- checked loop ----
        loop {
            if TRACK_LIVE && live == 0 {
                self.live_markers = 0;
                buf.markers = markers;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok((false, o, true));
            }
            if o + 258 > limit {
                self.live_markers = live;
                buf.markers = markers;
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok((false, o, false));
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                if o >= limit {
                    return Err("output overrun");
                }
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = (e >> 16) as u8;
                clear_lit!(o);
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
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o + WINDOW {
                return Err("distance too far back");
            }
            if o + len > limit {
                return Err("output overrun");
            }
            for k in 0..len {
                let t = o + k;
                let sr = t.wrapping_sub(dst) & MASK;
                let tr = t & MASK;
                if bm_get(win_bm, sr) {
                    let wi = win_idx[sr];
                    out[t] = 0;
                    if TRACK_LIVE {
                        let old = bm_get(win_bm, tr) as usize;
                        live = live + 1 - old;
                    }
                    bm_set(win_bm, tr);
                    win_idx[tr] = wi;
                    if SPANS {
                        push_marker_span(spans, t, wi);
                    } else {
                        out_bm[t >> 6] |= 1u64 << (t & 63);
                        marker_idx.push(wi);
                    }
                    markers += 1;
                } else {
                    out[t] = out[t - dst];
                    if TRACK_LIVE {
                        let old = bm_get(win_bm, tr) as usize;
                        live -= old;
                    }
                    bm_clr(win_bm, tr);
                }
            }
            o += len;
        }
        self.live_markers = live;
        buf.markers = markers;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((true, o, false))
    }
}

/// Patch M2a/M2b output buffer in-place using the 1-bit bitmap and marker index stream.
#[inline]
pub fn patch_m2a(out: &mut [u8], out_bm: &[u64], marker_idx: &[u16], win: &[u8; WINDOW]) -> usize {
    let mut mi = 0usize;
    for (wi, &word) in out_bm.iter().enumerate() {
        let mut bits = word;
        let base = wi * 64;
        while bits != 0 {
            let tz = bits.trailing_zeros() as usize;
            out[base + tz] = win[marker_idx[mi] as usize];
            mi += 1;
            bits &= bits - 1;
        }
    }
    mi
}

/// Patch M2c output buffer in-place using coalesced span descriptors.
#[inline]
pub fn patch_m2c(out: &mut [u8], spans: &[Span], win: &[u8; WINDOW]) -> usize {
    let mut patched = 0usize;
    for sp in spans {
        let o = sp.out_off as usize;
        let w = sp.win_idx as usize;
        let l = sp.len as usize;
        out[o..o + l].copy_from_slice(&win[w..w + l]);
        patched += l;
    }
    patched
}

/// Extract exact WindowMap for a chunk decoded with M0 (`sym` starts with `WINDOW` seed markers).
pub fn window_map_from_u16_sym(sym: &[u16], len: usize, dst: &mut WindowMap) {
    let tail = &sym[len..len + WINDOW];
    for (d, &v) in dst.slots.iter_mut().zip(tail) {
        *d = v;
    }
}

/// Resolve M0's `u16` symbols (`sym[WINDOW..WINDOW+len]`) to `bytes[..len]` given `win`.
#[inline]
pub fn resolve_m0(sym: &[u16], len: usize, win: &[u8; WINDOW], bytes: &mut [u8]) {
    for (d, &v) in bytes[..len].iter_mut().zip(&sym[WINDOW..WINDOW + len]) {
        *d = if v < REF_BASE {
            v as u8
        } else {
            win[(v - REF_BASE) as usize]
        };
    }
}

// ---------------------------------------------------------------------------
// F2 reference: cache-resident 32 KiB `u16` ring decoder (final WindowMap only)
// ---------------------------------------------------------------------------

pub struct U16RingDecoder {
    tables: Tables,
    ring: Box<[u16; WINDOW]>,
}

impl Default for U16RingDecoder {
    fn default() -> Self {
        Self {
            tables: Tables::default(),
            ring: vec![0u16; WINDOW].into_boxed_slice().try_into().unwrap(),
        }
    }
}

impl U16RingDecoder {
    fn init_ring(&mut self) {
        for (i, s) in self.ring.iter_mut().enumerate() {
            *s = REF_BASE + i as u16;
        }
    }

    pub fn run(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        out_map: &mut WindowMap,
    ) -> Result<(usize, u64, bool), Err> {
        self.init_ring();
        let mut b = Bits::at(inp, bitpos)?;
        let mut o = 0usize;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                self.extract_map(o, out_map);
                return Ok((o, bp, false));
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            match t {
                0 => {
                    b.align();
                    let p = b.byte_pos();
                    let h = inp.get(p..p + 4).ok_or("input overrun")?;
                    let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                    if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                        return Err("stored length mismatch");
                    }
                    let src = inp.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                    for (k, &x) in src.iter().enumerate() {
                        self.ring[(o + k) & MASK] = x as u16;
                    }
                    o += len;
                    b = Bits {
                        inp,
                        pos: p + 4 + len,
                        bb: 0,
                        bc: 0,
                    };
                }
                1 | 2 => {
                    self.tables.load(&mut b, t)?;
                    o = self.body_ring(&mut b, o)?;
                }
                _ => return Err("invalid block type"),
            }
            if last {
                b.align();
                self.extract_map(o, out_map);
                return Ok((o, b.bitpos(), true));
            }
        }
    }

    fn extract_map(&self, o: usize, out_map: &mut WindowMap) {
        let start = o & MASK;
        let first = WINDOW - start;
        out_map.slots[..first].copy_from_slice(&self.ring[start..]);
        out_map.slots[first..].copy_from_slice(&self.ring[..start]);
    }

    #[inline(never)]
    fn body_ring(&mut self, b: &mut Bits<'_>, mut o: usize) -> Result<usize, Err> {
        let lit = &self.tables.lit;
        let dist = &self.tables.dist;
        let ring = &mut *self.ring;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);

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

        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = ((e >> 16) & 0xff) as u16;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                ring[o & MASK] = l;
                o += 1;
                if e & LIT != 0 {
                    let l = ((e >> 16) & 0xff) as u16;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    ring[o & MASK] = l;
                    o += 1;
                    if e & LIT != 0 {
                        let l = ((e >> 16) & 0xff) as u16;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        ring[o & MASK] = l;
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = ((e >> 16) & 0xff) as u16;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    ring[o & MASK] = l;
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
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst > o + WINDOW {
                return Err("distance too far back");
            }
            e = lit[(bb & LM) as usize];
            refill!();
            let sr = o.wrapping_sub(dst) & MASK;
            let tr = o & MASK;
            if dst >= 4 && (WINDOW - dst) >= len && sr + len <= WINDOW && tr + len <= WINDOW {
                // Non-wrapping, non-overlapping within the 32 KiB ring: copy 4 u16s per step.
                let mut s = sr;
                let mut t = tr;
                let end_t = tr + len;
                while t + 4 <= end_t {
                    let w: [u16; 4] = ring[s..s + 4].try_into().unwrap();
                    ring[t..t + 4].copy_from_slice(&w);
                    s += 4;
                    t += 4;
                }
                while t < end_t {
                    ring[t] = ring[s];
                    s += 1;
                    t += 1;
                }
            } else {
                for k in 0..len {
                    ring[(o + k) & MASK] = ring[(o + k).wrapping_sub(dst) & MASK];
                }
            }
            o += len;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(o);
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
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                ring[o & MASK] = ((e >> 16) & 0xff) as u16;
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
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o + WINDOW {
                return Err("distance too far back");
            }
            for k in 0..len {
                ring[(o + k) & MASK] = ring[(o + k).wrapping_sub(dst) & MASK];
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(o)
    }
}
