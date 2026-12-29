#![forbid(unsafe_code)]
//! Cyclic history, offset-counted literal runs, bounded DEFLATE readers
//! and direct replay. Adapted from the frozen pay-once research kernels.

use std::sync::atomic::{AtomicU64, Ordering};

use upigz_w5_candidate::highthread::l2_copy::{match_copy_u16_l2, match_copy_u8_l2};
use upigz_w5_candidate::repairs::repaired_tables::{
    build_opt_inline_rfc, dist_entry, lit_entry, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT,
    LIT_ENOUGH, SUB,
};

pub type Err = &'static str;

pub const WINDOW: usize = 32_768;
pub const LIN_OUT_MARGIN: usize = 322;
pub const OUT_MARGIN: usize = 322;
pub const STRIPE: usize = 65_536;
pub const MAX_LIT_RUN: u32 = 510;
pub const LIT_ONLY_TAG: u32 = 0xFF80_0000;
pub const MAX_LIT_ONLY: u32 = 0x007F_FFFF;
pub const SYM_BASE: u16 = 0x8000;

/// Exact 128 KiB + margin (`65,858` x `u16` = `131,716` bytes) cyclic ring geometry (K1).
pub const RING_TOTAL_ELEMS: usize = 2 * WINDOW + LIN_OUT_MARGIN;
pub const RING_REWIND_AT: usize = RING_TOTAL_ELEMS - LIN_OUT_MARGIN;

/// Sentinel for `DirectFront` target bit position when finder has not published yet.
pub const TARGET_PENDING: u64 = u64::MAX;
/// Sentinel for `DirectFront` when no split target exists (decode straight to BFINAL=1).
pub const TARGET_NONE: u64 = u64::MAX - 1;

const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[inline(always)]
fn pre_entry(sym: usize, l: u32) -> u32 {
    ((sym as u32) << 16) | (l << 8) | l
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

#[inline(always)]
fn flush_lits(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let chunk = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | chunk);
        lit_run -= chunk;
    }
    lit_run
}

/// Strictly bounded bit reader: never inspects bytes at or past `data_end` (never touches `IN_PAD`).
pub struct Bits<'a> {
    pub inp: &'a [u8],
    pub data_end: usize,
    pub pos: usize,
    pub bb: u64,
    pub bc: u32,
}

impl<'a> Bits<'a> {
    #[inline(always)]
    pub fn from_byte(inp: &'a [u8], data_end: usize, start: usize) -> Result<Self, Err> {
        let safe_end = data_end.min(inp.len());
        if start > safe_end {
            return Err("input overrun");
        }
        Ok(Self {
            inp,
            data_end: safe_end,
            pos: start,
            bb: 0,
            bc: 0,
        })
    }

    #[inline(always)]
    pub fn from_bitpos(inp: &'a [u8], data_end: usize, bp: u64) -> Result<Self, Err> {
        let safe_end = data_end.min(inp.len());
        let byte_pos = (bp / 8) as usize;
        let bit_off = (bp % 8) as u32;
        if byte_pos > safe_end {
            return Err("input overrun");
        }
        let mut b = Self {
            inp,
            data_end: safe_end,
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
    pub fn bit_pos(&self) -> u64 {
        (self.pos as u64) * 8 - (self.bc as u64)
    }

    #[inline(always)]
    pub fn byte_pos(&self) -> usize {
        self.pos - (self.bc / 8) as usize
    }

    #[inline(always)]
    pub fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    #[inline(always)]
    pub fn refill_slow(&mut self) {
        while self.bc <= 56 && self.pos < self.data_end {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }

    #[inline(always)]
    pub fn need(&mut self, n: u32) -> Result<(), Err> {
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
    pub fn take(&mut self, n: u32) -> Result<u32, Err> {
        self.need(n)?;
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
}

/// Shared K2 Huffman table builder (`BTYPE=1` fixed + `BTYPE=2` dynamic with 4-symbol unrolled
/// precode loop and strict RFC 1951 §3.2.7 completeness).
#[inline(never)]
pub fn decode_tables_k2(
    b: &mut Bits<'_>,
    btype: u32,
    lit: &mut [u32; LIT_ENOUGH],
    dist: &mut [u32; DIST_ENOUGH],
) -> Result<(), Err> {
    if btype == 1 {
        let mut l = [0u8; 320];
        l[..144].fill(8);
        l[144..256].fill(9);
        l[256..280].fill(7);
        l[280..288].fill(8);
        l[288..320].fill(5);
        build_opt_inline_rfc(lit, &l[..288], LB, lit_entry, false)?;
        build_opt_inline_rfc(dist, &l[288..320], DB, dist_entry, true)?;
        return Ok(());
    }
    if btype != 2 {
        return Err("invalid block type");
    }
    let hlit = b.take(5)? as usize + 257;
    let hdist = b.take(5)? as usize + 1;
    let hclen = b.take(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid dynamic header counts");
    }
    let mut pl = [0u8; 19];
    for &idx in &ORDER[..hclen] {
        pl[idx] = b.take(3)? as u8;
    }
    // Strict RFC 1951 §3.2.7 / zlib precode Kraft completeness (rejects incomplete 1-sym len-1 trees).
    {
        let mut count = [0u32; 8];
        for &len in &pl {
            count[len as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = (left << 1) - (c as i32);
            if left < 0 {
                return Err("over-subscribed precode");
            }
        }
        if left != 0 {
            return Err("incomplete precode");
        }
    }
    let mut pt = [INVALID; 128];
    build_opt_inline_rfc(&mut pt, &pl, 7, pre_entry, false)?;

    let total = hlit + hdist;
    // Extra 160-byte scratch tail allows branchless fixed-width fills in the 4-sym unrolled path.
    let mut l = [0u8; 320 + 160];
    let mut i = 0usize;

    // K2 fast 4-symbol unrolled precode decode whenever >= 8 real bytes remain in `b.inp[..b.data_end]`.
    // 4 precode symbols consume at most 4 * (7 + 7) = 56 bits, so a single refill guarantees >= 56 valid bits.
    let fast_end = b.data_end.saturating_sub(8);
    'fast_pre: while i < total && b.pos <= fast_end {
        if b.bc < 56 {
            let w: [u8; 8] = b.inp[b.pos..b.pos + 8].try_into().unwrap();
            b.bb |= u64::from_le_bytes(w).wrapping_shl(b.bc);
            b.pos += (7 - ((b.bc >> 3) & 7)) as usize;
            b.bc |= 56;
        }
        for _ in 0..4 {
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let sl = e & 0x3f;
            b.bb >>= sl;
            b.bc -= sl;
            let sym = (e >> 16) as usize;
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
            } else if sym == 18 {
                let n = 11 + (b.bb & 127) as usize;
                b.bb >>= 7;
                b.bc -= 7;
                l[i..i + 138].fill(0);
                i += n;
            } else {
                return Err("invalid precode symbol");
            }
            if i >= total {
                break 'fast_pre;
            }
        }
    }

    // Strict scalar tail when within 8 bytes of `data_end`.
    while i < total {
        if b.bc < 14 {
            b.refill_slow();
            if b.bc == 0 {
                return Err("input overrun");
            }
        }
        let e = pt[(b.bb & 127) as usize];
        if e & EXC != 0 {
            return Err("invalid precode");
        }
        let sl = e & 0x3f;
        if b.bc < sl {
            return Err("input overrun");
        }
        b.bb >>= sl;
        b.bc -= sl;
        let sym = (e >> 16) as usize;
        if sym < 16 {
            l[i] = sym as u8;
            i += 1;
        } else if sym == 16 {
            if i == 0 {
                return Err("repeat with no previous length");
            }
            let n = 3 + b.take(2)? as usize;
            if i + n > total {
                return Err("code lengths overflow");
            }
            let v = l[i - 1];
            l[i..i + n].fill(v);
            i += n;
        } else if sym == 17 {
            let n = 3 + b.take(3)? as usize;
            if i + n > total {
                return Err("code lengths overflow");
            }
            l[i..i + n].fill(0);
            i += n;
        } else if sym == 18 {
            let n = 11 + b.take(7)? as usize;
            if i + n > total {
                return Err("code lengths overflow");
            }
            l[i..i + n].fill(0);
            i += n;
        } else {
            return Err("invalid precode symbol");
        }
    }
    if i > total {
        return Err("code lengths overflow");
    }
    if l[256] == 0 {
        return Err("missing end-of-block symbol");
    }
    build_opt_inline_rfc(lit, &l[..hlit], LB, lit_entry, false)?;
    build_opt_inline_rfc(dist, &l[hlit..total], DB, dist_entry, true)?;
    Ok(())
}

#[inline(always)]
fn copy_match_u8_scalar(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
}

#[inline(always)]
fn copy_match_u16_scalar(buf: &mut [u16], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        buf.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            buf[o + i] = buf[s + i];
        }
    }
}

// ============================================================================
// 1. Pre-sized Recycled `TokenBuf` & True 128 KiB + margin `CyclicHistory` (K1 + K2 + K3 + K4)
// ============================================================================

/// Recycled compact split-lane token buffer (no `tail_buf`, reserved from the chunk estimate, growable).
pub struct TokenBuf {
    pub lits: Vec<u8>,
    pub lits_len: usize,
    pub cmds: Vec<u32>,
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub pending_lit_run: u32,
    pub finalized: bool,
}

impl TokenBuf {
    pub fn with_chunk_cap(eff_cb: usize) -> Self {
        Self::with_estimate(eff_cb, false)
    }

    /// Only initial reservations. Matcher, literal and continuation
    /// lengths are never limited by an expected expansion ratio.
    pub fn with_estimate(eff_cb: usize, high_expansion: bool) -> Self {
        let lits_cap = (eff_cb.saturating_add(8192)).clamp(64 * 1024, 2 * 1024 * 1024 + 8192);
        let cmds_cap = (eff_cb / 3)
            .saturating_add(4096)
            .clamp(16 * 1024, 768 * 1024);
        let (lits_cap, cmds_cap) = if high_expansion {
            // Keep space for a block straddling the nominal compressed cut.
            let l = eff_cb.saturating_mul(3) / 4;
            let c = eff_cb.saturating_mul(5) / 16;
            (
                l.saturating_add(8192).clamp(64 * 1024, lits_cap),
                c.clamp(16 * 1024, cmds_cap),
            )
        } else {
            (lits_cap, cmds_cap)
        };
        Self {
            lits: Vec::with_capacity(lits_cap),
            lits_len: 0,
            cmds: Vec::with_capacity(cmds_cap),
            out_len: 0,
            end_bitpos: 0,
            finished: false,
            pending_lit_run: 0,
            finalized: false,
        }
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.lits.clear();
        self.lits_len = 0;
        self.cmds.clear();
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.pending_lit_run = 0;
        self.finalized = false;
    }

    /// Flush any pending literal run and unconditionally append 8 zero-pad bytes so K4 Pass 2
    /// stays in the fast 8-byte-lit loop without runtime `PAD_LITS` branches.
    #[inline(always)]
    pub fn finalize_cmds(&mut self) {
        if self.finalized {
            return;
        }
        let mut r = self.pending_lit_run;
        while r > 0 {
            let chunk = r.min(MAX_LIT_ONLY);
            self.cmds.push(LIT_ONLY_TAG | chunk);
            r -= chunk;
        }
        self.pending_lit_run = 0;
        self.lits_len = self.lits.len();
        self.lits.extend_from_slice(&[0u8; 8]);
        self.finalized = true;
    }
}

/// Copy `32,768` `u16` elements (`64 KiB`) in 32-byte AVX2 chunks (avoids glibc ERMS `rep movsb`
/// 65,536-byte store inflation on L2-hot ring rewinds and `phi` snapshots).
#[inline(always)]
pub fn copy_window_u16_avx2(src: &[u16], dst: &mut [u16]) {
    debug_assert_eq!(src.len(), WINDOW);
    debug_assert_eq!(dst.len(), WINDOW);
    let (s_chunks, _) = src.as_chunks::<16>();
    let (d_chunks, _) = dst.as_chunks_mut::<16>();
    for (dc, sc) in d_chunks.iter_mut().zip(s_chunks.iter()) {
        *dc = *sc;
    }
}

/// Copy `32,768` `u8` elements (`32 KiB`) in 32-byte AVX2 chunks.
#[inline(always)]
pub fn copy_window_u8_avx2(src: &[u8; WINDOW], dst: &mut [u8; WINDOW]) {
    let (s_chunks, _) = src.as_chunks::<32>();
    let (d_chunks, _) = dst.as_chunks_mut::<32>();
    for (dc, sc) in d_chunks.iter_mut().zip(s_chunks.iter()) {
        *dc = *sc;
    }
}

// The maximum distance is half the physical ring. Spill only the bytes
// actually produced past its end, never a whole previous window.
#[cold]
fn fold_ring(buf: &mut [u16], o: usize) -> usize {
    buf.copy_within(RING_REWIND_AT..o, 0);
    o - RING_REWIND_AT
}
#[inline(always)]
fn cyclic_copy(buf: &mut [u16], o: usize, d: usize, n: usize) {
    // For vector matches mask the source once, without
    // distinguishing the current and previous laps. The physical ring
    // has twice the maximum distance. Short wild copies stay inside
    // the initialized margin and cannot overwrite any history.
    let src = o.wrapping_sub(d) & (RING_REWIND_AT - 1);
    // The length need not fit the distance. Each load is at most
    // 16 symbols, and at least its starting offset has been produced.
    // This also holds for the exact final load starting at n - 16.
    if d >= 16 && src <= RING_REWIND_AT - 258 {
        let x: [u16; 16] = buf[src..src + 16].try_into().unwrap();
        buf[o..o + 16].copy_from_slice(&x);
        if n > 16 {
            let mut i = 16;
            while i + 16 < n {
                let x: [u16; 16] = buf[src + i..src + i + 16].try_into().unwrap();
                buf[o + i..o + i + 16].copy_from_slice(&x);
                i += 16;
            }
            let x: [u16; 16] = buf[src + n - 16..src + n].try_into().unwrap();
            buf[o + n - 16..o + n].copy_from_slice(&x);
        }
    } else {
        exceptional_copy(buf, o, d, n);
    }
}
#[inline(never)]
fn exceptional_copy(buf: &mut [u16], o: usize, d: usize, n: usize) {
    if d <= o {
        if !match_copy_u16_l2(buf, o, d, n) {
            copy_match_u16_scalar(buf, o, n, d);
        }
    } else {
        let s = o + RING_REWIND_AT - d;
        // Source in preceding lap. First copy its non-wrapping prefix.
        // Any remainder starts at offset 0 and may overlap the new bytes.
        let head = n.min(d - o);
        buf.copy_within(s..s + head, o);
        if n > head {
            copy_match_u16_scalar(buf, o + head, n - head, d);
        }
    }
}

/// Validate a dynamic DEFLATE block header at `body` accepting BOTH `BFINAL=0` and `BFINAL=1`
/// (fixes `fast_bce::header_ok` rejecting single-block `BFINAL=1` gzip members such as BGZF 64K).
/// Strictly inspects bytes `< data_end.min(inp.len())` (never reads trailer or `IN_PAD`).
pub fn valid_dynamic_header_any_bfinal(inp: &[u8], body: usize, data_end: usize) -> bool {
    let safe_end = data_end.min(inp.len());
    let Some(min_end) = body.checked_add(4) else {
        return false;
    };
    if min_end > safe_end {
        return false;
    }
    let w = u16::from_le_bytes([inp[body], inp[body + 1]]);
    if ((w >> 1) & 3) != 2 {
        return false;
    }
    if ((w >> 3) & 31) > 29 || ((w >> 8) & 31) > 29 {
        return false;
    }
    let Ok(mut b) = Bits::from_bitpos(inp, safe_end, (body as u64) * 8 + 3) else {
        return false;
    };
    let mut lit = [INVALID; LIT_ENOUGH];
    let mut dist = [INVALID; DIST_ENOUGH];
    decode_tables_k2(&mut b, 2, &mut lit, &mut dist).is_ok()
}

/// True `128 KiB + margin` (`65,858` `u16` elements = `131,716 B`) worker-local Pass-1 cyclic ring (K1).
pub struct CyclicHistory {
    pub buf: Box<[u16; RING_TOTAL_ELEMS]>,
    pub o: usize,
    pub total_out: usize,
}

impl Default for CyclicHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl CyclicHistory {
    pub fn new() -> Self {
        let mut ring = Self::empty();
        ring.reset();
        ring
    }

    // The first start of a worker installs its symbolic prefix. Keep
    // the whole array initialized, avoiding an identical earlier seed.
    fn empty() -> Self {
        Self {
            buf: vec![0u16; RING_TOTAL_ELEMS].try_into().unwrap(),
            o: WINDOW,
            total_out: 0,
        }
    }

    #[inline(always)]
    pub fn reset(&mut self) {
        for i in 0..WINDOW {
            self.buf[i] = SYM_BASE | (i as u16);
        }
        self.o = WINDOW;
        self.total_out = 0;
    }

    /// Restore ring tail from a saved `phi` when continuing a chunk after FP recovery.
    #[inline(always)]
    pub fn restore_from_phi(&mut self, phi: &[u16; WINDOW], prior_out: usize) {
        copy_window_u16_avx2(phi, &mut self.buf[..WINDOW]);
        self.o = WINDOW;
        self.total_out = prior_out;
    }

    #[inline(always)]
    pub fn push_stored(&mut self, src: &[u8]) {
        let mut rem = src;
        while !rem.is_empty() {
            if self.o >= RING_REWIND_AT {
                self.o = fold_ring(self.buf.as_mut_slice(), self.o);
            }
            let space = (RING_REWIND_AT - self.o).max(1);
            let n = rem.len().min(space);
            for (dst, &b) in self.buf[self.o..self.o + n].iter_mut().zip(&rem[..n]) {
                *dst = b as u16;
            }
            self.o += n;
            self.total_out += n;
            rem = &rem[n..];
        }
    }

    #[inline(always)]
    pub fn finish(&self, phi: &mut [u16; WINDOW]) {
        if self.o >= WINDOW {
            copy_window_u16_avx2(&self.buf[self.o - WINDOW..self.o], phi);
        } else {
            let n = WINDOW - self.o;
            phi[..n].copy_from_slice(&self.buf[RING_REWIND_AT - n..RING_REWIND_AT]);
            phi[n..].copy_from_slice(&self.buf[..self.o]);
        }
    }
}

/// Worker-local Pass-1 token decoder owning Huffman tables (`11 KiB`) + true `128 KiB + margin` ring (`K1`).
pub struct Pass1Worker {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
    pub ring: CyclicHistory,
}

impl Default for Pass1Worker {
    fn default() -> Self {
        Self::new()
    }
}

impl Pass1Worker {
    /// A new decoder has no active chunk. Start a chunk before
    /// resolving its history or requesting a continuation.
    pub fn new() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
            ring: CyclicHistory::empty(),
        }
    }

    pub fn run_start(
        &mut self,
        inp: &[u8],
        data_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenBuf,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        self.start_held(inp, data_end, bitpos, stop_bitpos, tok)?;
        self.ring.finish(phi);
        Ok(())
    }

    /// Continue a chunk past a false-positive boundary (`phi` holds the chunk's end window).
    pub fn run_continue(
        &mut self,
        inp: &[u8],
        data_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenBuf,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        self.ring.restore_from_phi(phi, tok.out_len);
        self.resume_held(inp, data_end, stop_bitpos, tok)?;
        self.ring.finish(phi);
        Ok(())
    }

    /// Keep the live history with the in-flight token slot up to commit.
    pub fn start_held(
        &mut self,
        inp: &[u8],
        end: usize,
        bp: u64,
        stop: u64,
        tok: &mut TokenBuf,
    ) -> Result<(), Err> {
        tok.clear();
        self.ring.reset();
        self.run_inner(inp, end, bp, stop, tok)
    }

    /// Continue with exactly the same state, even on a different thread.
    pub fn resume_held(
        &mut self,
        inp: &[u8],
        end: usize,
        stop: u64,
        tok: &mut TokenBuf,
    ) -> Result<(), Err> {
        self.run_inner(inp, end, tok.end_bitpos, stop, tok)
    }

    /// Resolve the live trailing window from at most two contiguous slices.
    /// Before the first fold the initialized symbolic prefix is on the same
    /// lap. After a fold the older part ends at RING_REWIND_AT. An overshoot
    /// is still contiguous in the initialized margin until the next fold.
    pub fn resolve_held(&self, prev: &[u8; WINDOW], hist: usize, out: &mut [u8; WINDOW]) -> usize {
        let size = hist.saturating_add(self.ring.total_out).min(WINDOW);
        let end = self.ring.o;
        let n = end.min(size);
        let before = size - n;
        let buf = self.ring.buf.as_slice();
        let (older, newer) = out[WINDOW - size..].split_at_mut(before);
        if before > 0 {
            resolve_part(&buf[RING_REWIND_AT - before..RING_REWIND_AT], prev, older);
        }
        resolve_part(&buf[end - n..end], prev, newer);
        size
    }

    fn read_stored<'a>(&self, b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
        b.align();
        let p = b.byte_pos();
        if p + 4 > b.data_end {
            return Err("input overrun");
        }
        let len = u16::from_le_bytes([b.inp[p], b.inp[p + 1]]);
        let nlen = u16::from_le_bytes([b.inp[p + 2], b.inp[p + 3]]);
        if len != !nlen {
            return Err("stored length mismatch");
        }
        let start = p + 4;
        let end = start.checked_add(len as usize).ok_or("input overrun")?;
        if end > b.data_end {
            return Err("input overrun");
        }
        let src = &b.inp[start..end];
        b.pos = end;
        b.bb = 0;
        b.bc = 0;
        Ok(src)
    }

    fn run_inner(
        &mut self,
        inp: &[u8],
        data_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenBuf,
    ) -> Result<(), Err> {
        let mut b = Bits::from_bitpos(inp, data_end, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        loop {
            let bp = b.bit_pos();
            if bp >= stop_bitpos {
                tok.pending_lit_run = lit_run;
                tok.out_len = self.ring.total_out;
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b)?;
                tok.lits.extend_from_slice(src);
                self.ring.push_stored(src);
                let mut tot: u64 = (lit_run as u64) + (src.len() as u64);
                while tot > MAX_LIT_ONLY as u64 {
                    tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                    tot -= MAX_LIT_ONLY as u64;
                }
                lit_run = tot as u32;
            } else {
                decode_tables_k2(&mut b, t, &mut self.lit, &mut self.dist)?;
                lit_run = self.body_tokens_k3(&mut b, tok, lit_run)?;
            }
            if last {
                b.align();
                tok.pending_lit_run = lit_run;
                tok.out_len = self.ring.total_out;
                tok.end_bitpos = b.bit_pos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    /// K3 Pass-1 hot loop: L2 `u16` match copy + hoisted `lit` load & refill BEFORE match copy,
    /// strictly bounded to `b.data_end` (never reads `IN_PAD`).
    #[inline(never)]
    fn body_tokens_k3(
        &mut self,
        b: &mut Bits<'_>,
        tok: &mut TokenBuf,
        lit_run: u32,
    ) -> Result<u32, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let safe_in = b.data_end;
        // 24-byte headroom ensures up to 2 refills inside one fast iteration never touch `data_end`.
        let in_end = safe_in.saturating_sub(24);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let mut o = self.ring.o;
        // Keep the base fixed within each lap. It may be negative
        // modulo usize in the first lap because history precedes output.
        let mut lap = self.ring.total_out.wrapping_sub(o);
        let buf = self.ring.buf.as_mut_slice();
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;
        // A pending literal run always ends at the append cursor. No
        // second counter is updated by every literal. Flush at least
        // every lap, so the difference fits u32 even for huge blocks.
        let mut start = lits.len() - lit_run as usize;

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

        let ended = if safe_in < 24 || pos > in_end {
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
                if o >= RING_REWIND_AT {
                    lap = lap.wrapping_add(RING_REWIND_AT);
                    o = fold_ring(buf, o);
                    if lits.len() - start > MAX_LIT_ONLY as usize {
                        let remaining = flush_lits(cmds, (lits.len() - start) as u32);
                        start = lits.len() - remaining as usize;
                    }
                }
                let mut saved = bb;
                consume!(e);
                if (e as i32) < 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    buf[o] = l as u16;
                    o += 1;

                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;

                        if (e as i32) < 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            lits.push(l);
                            buf[o] = l as u16;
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
                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        lits.push(l);
                        buf[o] = l as u16;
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
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst == 0 || dst > WINDOW {
                    return Err("distance too far back");
                }
                // K3: hoist next `lit` load and refill BEFORE `match_copy_u16_l2`.
                e = lit[(bb & LM) as usize];
                refill!();
                cyclic_copy(buf, o, dst, len);
                o += len;

                let mut lit_run = (lits.len() - start) as u32;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits(cmds, lit_run);
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                start = lits.len();
                continue 'fast;
            }
        };

        bc &= 0xff;
        if ended {
            self.ring.o = o;
            self.ring.total_out = lap.wrapping_add(o);
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lits.len() - start) as u32);
        }

        // Strict scalar tail (never reads past `safe_in`).
        loop {
            if o >= RING_REWIND_AT {
                lap = lap.wrapping_add(RING_REWIND_AT);
                o = fold_ring(buf, o);
                if lits.len() - start > MAX_LIT_ONLY as usize {
                    let remaining = flush_lits(cmds, (lits.len() - start) as u32);
                    start = lits.len() - remaining as usize;
                }
            }
            if bc < 28 {
                while bc < 56 && pos < safe_in {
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
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & EXC != 0 && e & EOB == 0 {
                return Err("invalid literal/length code");
            }
            let total_l = e & 0x3f;
            if bc < total_l {
                while bc < total_l && pos < safe_in {
                    bb |= (inp[pos] as u64) << bc;
                    pos += 1;
                    bc += 8;
                }
                if bc < total_l {
                    return Err("input overrun");
                }
            }
            if e & LIT != 0 {
                let l = (e >> 16) as u8;
                bb >>= total_l;
                bc -= total_l;
                lits.push(l);
                buf[o] = l as u16;
                o += 1;

                continue;
            }
            if e & EOB != 0 {
                bb >>= total_l;
                bc -= total_l;
                break;
            }
            let len = ((e >> 16) as usize + extra(bb, e)).min(258);
            bb >>= total_l;
            bc -= total_l;

            while bc < 28 && pos < safe_in {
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
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let total_d = d & 0x3f;
            if bc < total_d {
                while bc < total_d && pos < safe_in {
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
            if dst == 0 || dst > WINDOW {
                return Err("distance too far back");
            }
            cyclic_copy(buf, o, dst, len);
            o += len;

            let mut lit_run = (lits.len() - start) as u32;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            start = lits.len();
        }
        self.ring.o = o;
        self.ring.total_out = lap.wrapping_add(o);
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lits.len() - start) as u32)
    }
}

/// A literal has no high bit. Test a 16-way OR before indexing
/// the predecessor. This also works on copied marker runs and on
/// any prefix with less than a full external window.
#[inline(never)]
fn resolve_part(src: &[u16], prev: &[u8; WINDOW], out: &mut [u8]) {
    fn scalar(src: &[u16], prev: &[u8; WINDOW], out: &mut [u8]) {
        for (dest, &v) in out.iter_mut().zip(src) {
            *dest = if v & SYM_BASE == 0 {
                v as u8
            } else {
                prev[(v & 0x7fff) as usize]
            };
        }
    }
    assert_eq!(src.len(), out.len());
    let (lanes, rem) = src.as_chunks::<16>();
    let (dest, tail) = out.as_chunks_mut::<16>();
    for (v, d) in lanes.iter().zip(dest) {
        if v.iter().fold(0u16, |x, y| x | y) & SYM_BASE == 0 {
            *d = v.map(|x| x as u8);
        } else {
            scalar(v, prev, d);
        }
    }
    scalar(rem, prev, tail);
}

/// Branchless symbolic window composition (`phi` x `prev_win` -> `out_win`).
#[inline(never)]
pub fn resolve_phi_valid(
    phi: &[u16; WINDOW],
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    chunk_len: usize,
    out_win: &mut [u8; WINDOW],
) -> usize {
    let new_hist = (hist_len + chunk_len).min(WINDOW);
    let start = WINDOW - new_hist;
    for i in start..WINDOW {
        let v = phi[i];
        out_win[i] = if v & SYM_BASE == 0 {
            v as u8
        } else {
            prev_win[(v & 0x7FFF) as usize]
        };
    }
    new_hist
}

#[inline(never)]
fn copy_match_with_window(
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
    o: usize,
    len: usize,
    dist: usize,
) -> Result<(), Err> {
    if dist == 0 || dist > o + hist_len {
        return Err("distance too far back");
    }
    if dist <= o {
        copy_match_u8_scalar(out, o, len, dist);
        return Ok(());
    }
    let from_win = (dist - o).min(len);
    let win_start = WINDOW - (dist - o);
    out[o..o + from_win].copy_from_slice(&window[win_start..win_start + from_win]);
    if from_win < len {
        let rem = len - from_win;
        for i in 0..rem {
            out[o + from_win + i] = out[i];
        }
    }
    Ok(())
}

/// K4 clean Pass-2 replay directly into exact output slice `out[..tok.out_len]` with stripe-fused
/// 64 KiB CRC-32 and unconditional 8-byte zero-padded `tok.lits`.
#[inline(never)]
pub fn replay_tokens_k4(
    tok: &TokenBuf,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let out_len = tok.out_len;
    let lits_len = tok.lits_len;
    if out_len == 0 {
        if lits_len != 0 || !tok.cmds.is_empty() {
            return Err("token stream length mismatch");
        }
        return Ok(0);
    }
    if out.len() < out_len || tok.lits.len() < lits_len + 8 {
        return Err("token stream length mismatch");
    }
    let out = &mut out[..out_len];
    let lits = &tok.lits;
    let cmds = &tok.cmds;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: `o < WINDOW` (matches may read from `window` with exact `hist_len` BOT guard).
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            copy_match_with_window(window, hist_len, out, o, len, dist)?;
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    // Phase 2: fast L2 + 8-byte literal loop (`o >= WINDOW` guarantees all `dist <= 32768 <= o`).
    if out_len > LIN_OUT_MARGIN {
        let out_safe = out_len - LIN_OUT_MARGIN;
        while ci < cmds.len() && o <= out_safe && lp <= lits_len {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if lit_run <= 8 {
                    let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                    *dw = *lw;
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits_len {
                        ci -= 1;
                        break;
                    }
                    out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                }
                lp += lit_run;
                o += lit_run;
                if !match_copy_u8_l2(out, o, dist, len) {
                    copy_match_u8_scalar(out, o, len, dist);
                }
                o += len;
                if o - hashed >= STRIPE {
                    h.update(&out[hashed..o]);
                    hashed = o;
                }
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
                if o - hashed >= STRIPE {
                    h.update(&out[hashed..o]);
                    hashed = o;
                }
                if o > out_safe {
                    break;
                }
            }
        }
        if lp > lits_len {
            return Err("token stream length mismatch");
        }
    }

    // Phase 3: exact scalar tail.
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run > 0 {
                if lp + lit_run > lits_len || o + lit_run > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                return Err("token stream length mismatch");
            }
            if o < WINDOW {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
            } else {
                if dist == 0 || dist > o {
                    return Err("distance too far back");
                }
                copy_match_u8_scalar(out, o, len, dist);
            }
            o += len;
        }
        if o - hashed >= STRIPE {
            h.update(&out[hashed..o]);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < out_len {
        h.update(&out[hashed..out_len]);
    }
    Ok(h.finalize())
}

// ============================================================================
// 2. Member-Isolated 1-Pass `DirectSliceDecoder` (o = 0, zero distance leak!)
// ============================================================================

enum BodyStop {
    End(usize),
    Full(usize),
}

/// Outcome of `DirectSliceDecoder::decode_member_exact_slice`.
pub enum ExactSliceOutcome {
    Done {
        out_len: usize,
        end_byte: usize,
        crc32: u32,
    },
    Overflow,
}

/// Action returned by the Direct-Front block-boundary target resolver callback.
pub enum TargetAction {
    /// Continue decoding up to the next target bit position.
    Continue(u64),
    /// Exact hit on chunk `target_idx` at current bit position `bp`!
    Hit(usize),
}

/// Outcome of Worker 0's `DirectSliceDecoder::decode_front_direct`.
pub struct FrontResult {
    /// If `Some(idx)`, Worker 0 stopped cleanly at `starts[idx]`; if `None`, Worker 0 hit `BFINAL=1`.
    pub hit_idx: Option<usize>,
    /// Bytes written directly into the caller's `&mut [u8]` slice (`<= out.len()`).
    pub direct_len: usize,
    /// Overflow segments written ONLY if the upfront `ISIZE` hint was too small (empty on all normal files).
    pub extra_segs: Vec<Vec<u8>>,
    /// Total output bytes produced by the front (`direct_len + sum(extra_segs)`).
    pub total_len: usize,
    /// Bit position where the front stopped (exact `starts[idx]` or byte-aligned `BFINAL` end).
    pub end_bp: u64,
    /// Exact CRC-32 of the front output (`total_len` bytes).
    pub crc32: u32,
    /// Trailing concrete 32 KiB window (`last_win[WINDOW - hist_len .. WINDOW]` valid).
    pub last_win: Box<[u8; WINDOW]>,
    pub hist_len: usize,
}

/// 1-pass safe-Rust DEFLATE decoder that ALWAYS decodes a member starting at `o = 0` on its own
/// slice, eliminating cross-member back-reference leaks structurally.
pub struct DirectSliceDecoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Default for DirectSliceDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectSliceDecoder {
    pub fn new() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
        }
    }

    /// Hot `u8` body decoder starting at `o` inside `out[..safe_limit]`.
    /// `hist_base` is `0` for direct slice mode (member isolated at index 0) or `0` for
    /// rolling overflow segments where `out[..WINDOW]` carries the previous window.
    /// `min_hist_base` enforces `dst <= o - min_hist_base` (`0` normally).
    #[inline(never)]
    fn body_u8(
        &self,
        b: &mut Bits<'_>,
        out: &mut [u8],
        mut o: usize,
        limit: usize,
        stop_on_full: bool,
    ) -> Result<BodyStop, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let safe_in = b.data_end;
        let in_end = safe_in.saturating_sub(24);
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
        let ended = if safe_in < 24
            || safe_limit <= OUT_MARGIN
            || pos > in_end
            || o > safe_limit - OUT_MARGIN
        {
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
                            out_slice[o] = l0;
                            out_slice[o + 1] = l1;
                            out_slice[o + 2] = l2;
                            o += 3;
                            continue;
                        }
                        out_slice[o] = l0;
                        out_slice[o + 1] = l1;
                        o += 2;
                    } else {
                        out_slice[o] = l0;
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
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                    saved = bb;
                    consume!(e);
                    if (e as i32) < 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        out_slice[o] = l;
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
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                if !match_copy_u8_l2(out_slice, o, dst, len) {
                    copy_match_u8_scalar(out_slice, o, len, dst);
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

        // Exact scalar tail (never reads past `safe_in`, never writes past `safe_limit`).
        loop {
            if stop_on_full && o + 258 > safe_limit {
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::Full(o));
            }
            if bc < 28 {
                while bc < 56 && pos < safe_in {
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
                let sub_idx =
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
            }
            if e & EXC != 0 && e & EOB == 0 {
                return Err("invalid literal/length code");
            }
            let total_l = e & 0x3f;
            if bc < total_l {
                while bc < total_l && pos < safe_in {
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
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    return Ok(BodyStop::Full(o));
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

            while bc < 28 && pos < safe_in {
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
                let sub_idx =
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                d = *dist.get(sub_idx).ok_or("invalid distance code")?;
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let total_d = d & 0x3f;
            if bc < total_d {
                while bc < total_d && pos < safe_in {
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
                b.pos = pos;
                b.bb = bb;
                b.bc = bc;
                return Ok(BodyStop::Full(o));
            }
            let s = o - dst;
            for i in 0..len {
                out_slice[o + i] = out_slice[s + i];
            }
            o += len;
        }
    }

    /// Decode a single member directly into an exact fixed slice `out[..]` (`o = 0`, zero
    /// reallocation, zero cross-member distance leak, inline 64 KiB stripe CRC).
    /// Returns `Ok(ExactSliceOutcome::Overflow)` if the member produces more bytes than `out.len()`.
    pub fn decode_member_exact_slice(
        &mut self,
        inp: &[u8],
        body_start: usize,
        data_end: usize,
        out: &mut [u8],
    ) -> Result<ExactSliceOutcome, Err> {
        let mut b = Bits::from_byte(inp, data_end, body_start)?;
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut hasher = crc32fast::Hasher::new();
        let lim = out.len();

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
                if o + len > lim {
                    return Ok(ExactSliceOutcome::Overflow);
                }
                out[o..o + len].copy_from_slice(&inp[p + 4..p + 4 + len]);
                o += len;
                b = Bits::from_byte(inp, b.data_end, p + 4 + len)?;
            } else {
                decode_tables_k2(&mut b, t, &mut self.lit, &mut self.dist)?;
                match self.body_u8(&mut b, out, o, lim, false)? {
                    BodyStop::End(n) => o = n,
                    BodyStop::Full(_) => return Ok(ExactSliceOutcome::Overflow),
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
                return Ok(ExactSliceOutcome::Done {
                    out_len: o,
                    end_byte: b.byte_pos(),
                    crc32: hasher.finalize(),
                });
            }
        }
    }

    /// Decode a single member into a growing `Vec<u8>` starting at `o = 0` (`base_off = 0` always!).
    /// Caller may pass a pre-allocated `vec![0u8; cap + OUT_MARGIN]` (`calloc`) for zero eager memset.
    /// Returns `(end_byte, member_len, crc32)`.
    pub fn decode_member_grow(
        &mut self,
        inp: &[u8],
        body_start: usize,
        data_end: usize,
        out: &mut Vec<u8>,
        max_bytes: Option<usize>,
    ) -> Result<(usize, usize, u32), Err> {
        let mut b = Bits::from_byte(inp, data_end, body_start)?;
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut hasher = crc32fast::Hasher::new();

        let cap_alloc_limit = max_bytes.map(|m| m.saturating_add(OUT_MARGIN + 258));
        if out.len() < OUT_MARGIN + 1024 {
            let mut target = out.capacity().max(64 * 1024 + OUT_MARGIN);
            if let Some(cl) = cap_alloc_limit {
                target = target.min(cl).max(OUT_MARGIN + 258);
            }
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
                if let Some(lim) = max_bytes {
                    if o.saturating_add(len) > lim {
                        return Err("member cap exceeded");
                    }
                }
                let need = o.saturating_add(len).saturating_add(OUT_MARGIN);
                if out.len() < need {
                    let mut grow_to = (out.len().saturating_mul(2)).max(need);
                    if let Some(cl) = cap_alloc_limit {
                        grow_to = grow_to.min(cl).max(need);
                    }
                    out.resize(grow_to, 0);
                }
                out[o..o + len].copy_from_slice(&inp[p + 4..p + 4 + len]);
                o += len;
                b = Bits::from_byte(inp, b.data_end, p + 4 + len)?;
            } else {
                decode_tables_k2(&mut b, t, &mut self.lit, &mut self.dist)?;
                loop {
                    let lim = match cap_alloc_limit {
                        Some(cl) => out.len().min(cl),
                        None => out.len(),
                    };
                    match self.body_u8(&mut b, out, o, lim, true)? {
                        BodyStop::End(n) => {
                            o = n;
                            if let Some(m) = max_bytes {
                                if o > m {
                                    return Err("member cap exceeded");
                                }
                            }
                            break;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            if let Some(m) = max_bytes {
                                if o >= m {
                                    return Err("member cap exceeded");
                                }
                            }
                            if o - hashed >= STRIPE {
                                hasher.update(&out[hashed..o]);
                                hashed = o;
                            }
                            let mut grow_to = (out.len().saturating_mul(2))
                                .max(o.saturating_add(64 * 1024 + OUT_MARGIN));
                            if let Some(cl) = cap_alloc_limit {
                                grow_to = grow_to.min(cl);
                                if grow_to <= out.len() {
                                    return Err("member cap exceeded");
                                }
                            }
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
                return Ok((b.byte_pos(), o, hasher.finalize()));
            }
        }
    }

    /// Worker 0 `Direct-Front`: decodes directly into `out[..]` (`o = 0`) while checking the
    /// lock-free `next_target_bp` at every DEFLATE block boundary.
    /// - Fast path (`bp < target`): 1 relaxed atomic load per block, ZERO locks, ZERO copies.
    /// - Hit or FP crossed (`bp >= target`): invokes `resolve_target(bp)` to either stop cleanly
    ///   at `Hit(idx)` or advance past false positives (`Continue(new_target)`).
    /// - Overflow path (only on forged small `ISIZE` or `>4 GiB` wrap): seamlessly switches into
    ///   rolling `256 KiB` `extra_segs` carrying a 32 KiB bridge window so LZ77 back-references
    ///   across the boundary stay 100% exact without reallocating `out`.
    pub fn decode_front_direct<F>(
        &mut self,
        inp: &[u8],
        body_start: usize,
        data_end: usize,
        out: &mut [u8],
        next_target_bp: &AtomicU64,
        mut resolve_target: F,
    ) -> Result<FrontResult, Err>
    where
        F: FnMut(u64) -> TargetAction,
    {
        let mut b = Bits::from_byte(inp, data_end, body_start)?;
        let mut o = 0usize;
        let mut hashed = 0usize;
        let mut hasher = crc32fast::Hasher::new();
        let lim = out.len();

        // Cold overflow state (only allocated if `out` fills up!).
        let mut overflowing = false;
        let mut direct_len = 0usize;
        let mut extra_segs: Vec<Vec<u8>> = Vec::new();
        let mut roll: Vec<u8> = Vec::new();
        let mut roll_o: usize = 0;
        let mut roll_hashed: usize = 0;
        let mut roll_base_hist: usize = 0; // valid history bytes before `roll[WINDOW]`
        let mut cached_target = next_target_bp.load(Ordering::Acquire);

        let finalize_result = |hit_idx: Option<usize>,
                               end_bp: u64,
                               overflowing: bool,
                               out: &[u8],
                               o: usize,
                               hashed: usize,
                               direct_len: usize,
                               mut extra_segs: Vec<Vec<u8>>,
                               roll: &[u8],
                               roll_o: usize,
                               roll_hashed: usize,
                               roll_base_hist: usize,
                               mut hasher: crc32fast::Hasher|
         -> FrontResult {
            let mut last_win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
            if !overflowing {
                if o > hashed {
                    hasher.update(&out[hashed..o]);
                }
                let hist_len = o.min(WINDOW);
                if hist_len > 0 {
                    last_win[WINDOW - hist_len..WINDOW].copy_from_slice(&out[o - hist_len..o]);
                }
                FrontResult {
                    hit_idx,
                    direct_len: o,
                    extra_segs,
                    total_len: o,
                    end_bp,
                    crc32: hasher.finalize(),
                    last_win,
                    hist_len,
                }
            } else {
                if roll_o > roll_hashed {
                    hasher.update(&roll[roll_hashed..roll_o]);
                }
                if roll_o > WINDOW {
                    extra_segs.push(roll[WINDOW..roll_o].to_vec());
                }
                let total_extra: usize = extra_segs.iter().map(|s| s.len()).sum();
                let total_len = direct_len + total_extra;
                let hist_len = total_len.min(WINDOW);
                if hist_len > 0 {
                    let avail_in_roll = (roll_o - WINDOW) + roll_base_hist;
                    let copy_n = hist_len.min(avail_in_roll);
                    last_win[WINDOW - copy_n..WINDOW]
                        .copy_from_slice(&roll[roll_o - copy_n..roll_o]);
                }
                FrontResult {
                    hit_idx,
                    direct_len,
                    extra_segs,
                    total_len,
                    end_bp,
                    crc32: hasher.finalize(),
                    last_win,
                    hist_len,
                }
            }
        };

        const ROLL_CAP: usize = WINDOW + 256 * 1024 + OUT_MARGIN;

        let enter_overflow = |out: &[u8],
                              o: usize,
                              hashed: &mut usize,
                              hasher: &mut crc32fast::Hasher,
                              overflowing: &mut bool,
                              direct_len: &mut usize,
                              roll: &mut Vec<u8>,
                              roll_o: &mut usize,
                              roll_hashed: &mut usize,
                              roll_base_hist: &mut usize| {
            if o > *hashed {
                hasher.update(&out[*hashed..o]);
                *hashed = o;
            }
            *direct_len = o;
            *overflowing = true;
            *roll = vec![0u8; ROLL_CAP];
            let copy_h = o.min(WINDOW);
            if copy_h > 0 {
                roll[WINDOW - copy_h..WINDOW].copy_from_slice(&out[o - copy_h..o]);
            }
            *roll_o = WINDOW;
            *roll_hashed = WINDOW;
            *roll_base_hist = copy_h;
        };

        let flush_roll_seg = |roll: &mut [u8],
                              roll_o: &mut usize,
                              roll_hashed: &mut usize,
                              roll_base_hist: &mut usize,
                              hasher: &mut crc32fast::Hasher,
                              extra_segs: &mut Vec<Vec<u8>>| {
            let end = *roll_o;
            if end > *roll_hashed {
                hasher.update(&roll[*roll_hashed..end]);
                *roll_hashed = end;
            }
            if end > WINDOW {
                extra_segs.push(roll[WINDOW..end].to_vec());
                let valid = (*roll_base_hist + (end - WINDOW)).min(WINDOW);
                roll.copy_within(end - valid..end, WINDOW - valid);
                *roll_base_hist = valid;
                *roll_o = WINDOW;
                *roll_hashed = WINDOW;
            }
        };

        loop {
            let bp = b.bit_pos();
            if cached_target == TARGET_PENDING {
                cached_target = next_target_bp.load(Ordering::Acquire);
            }
            if cached_target != TARGET_PENDING
                && cached_target != TARGET_NONE
                && bp >= cached_target
            {
                match resolve_target(bp) {
                    TargetAction::Hit(idx) => {
                        return Ok(finalize_result(
                            Some(idx),
                            bp,
                            overflowing,
                            out,
                            o,
                            hashed,
                            direct_len,
                            extra_segs,
                            &roll,
                            roll_o,
                            roll_hashed,
                            roll_base_hist,
                            hasher,
                        ));
                    }
                    TargetAction::Continue(new_t) => {
                        cached_target = new_t;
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
                let src = &inp[p + 4..p + 4 + len];
                if !overflowing && o + len <= lim {
                    out[o..o + len].copy_from_slice(src);
                    o += len;
                } else {
                    if !overflowing {
                        enter_overflow(
                            out,
                            o,
                            &mut hashed,
                            &mut hasher,
                            &mut overflowing,
                            &mut direct_len,
                            &mut roll,
                            &mut roll_o,
                            &mut roll_hashed,
                            &mut roll_base_hist,
                        );
                    }
                    let mut sp = 0usize;
                    while sp < len {
                        let avail = ROLL_CAP - roll_o;
                        if avail == 0 {
                            flush_roll_seg(
                                &mut roll,
                                &mut roll_o,
                                &mut roll_hashed,
                                &mut roll_base_hist,
                                &mut hasher,
                                &mut extra_segs,
                            );
                            continue;
                        }
                        let take = (len - sp).min(avail);
                        roll[roll_o..roll_o + take].copy_from_slice(&src[sp..sp + take]);
                        roll_o += take;
                        sp += take;
                    }
                }
                b = Bits::from_byte(inp, b.data_end, p + 4 + len)?;
            } else {
                decode_tables_k2(&mut b, t, &mut self.lit, &mut self.dist)?;
                if !overflowing {
                    match self.body_u8(&mut b, out, o, lim, true)? {
                        BodyStop::End(n) => {
                            o = n;
                        }
                        BodyStop::Full(n) => {
                            o = n;
                            enter_overflow(
                                out,
                                o,
                                &mut hashed,
                                &mut hasher,
                                &mut overflowing,
                                &mut direct_len,
                                &mut roll,
                                &mut roll_o,
                                &mut roll_hashed,
                                &mut roll_base_hist,
                            );
                            loop {
                                let valid_start = WINDOW - roll_base_hist;
                                match self.body_u8(
                                    &mut b,
                                    &mut roll[valid_start..],
                                    roll_o - valid_start,
                                    ROLL_CAP - valid_start,
                                    true,
                                )? {
                                    BodyStop::End(n2) => {
                                        roll_o = valid_start + n2;
                                        break;
                                    }
                                    BodyStop::Full(n2) => {
                                        roll_o = valid_start + n2;
                                        flush_roll_seg(
                                            &mut roll,
                                            &mut roll_o,
                                            &mut roll_hashed,
                                            &mut roll_base_hist,
                                            &mut hasher,
                                            &mut extra_segs,
                                        );
                                    }
                                }
                            }
                        }
                    }
                } else {
                    loop {
                        let valid_start = WINDOW - roll_base_hist;
                        match self.body_u8(
                            &mut b,
                            &mut roll[valid_start..],
                            roll_o - valid_start,
                            ROLL_CAP - valid_start,
                            true,
                        )? {
                            BodyStop::End(n2) => {
                                roll_o = valid_start + n2;
                                break;
                            }
                            BodyStop::Full(n2) => {
                                roll_o = valid_start + n2;
                                flush_roll_seg(
                                    &mut roll,
                                    &mut roll_o,
                                    &mut roll_hashed,
                                    &mut roll_base_hist,
                                    &mut hasher,
                                    &mut extra_segs,
                                );
                            }
                        }
                    }
                }
            }

            if !overflowing {
                if o - hashed >= STRIPE {
                    hasher.update(&out[hashed..o]);
                    hashed = o;
                }
            } else if roll_o - roll_hashed >= STRIPE {
                hasher.update(&roll[roll_hashed..roll_o]);
                roll_hashed = roll_o;
            }

            if last {
                b.align();
                return Ok(finalize_result(
                    None,
                    b.bit_pos(),
                    overflowing,
                    out,
                    o,
                    hashed,
                    direct_len,
                    extra_segs,
                    &roll,
                    roll_o,
                    roll_hashed,
                    roll_base_hist,
                    hasher,
                ));
            }
        }
    }
}

#[cfg(test)]
mod ring_test {
    use super::*;
    #[test]
    fn lap_and_overlap() {
        let mut r = CyclicHistory::new();
        let mut phi = [0; WINDOW];
        let mut model = (0..WINDOW).map(|i| i as u16 | SYM_BASE).collect::<Vec<_>>();
        for i in 0..40000usize {
            if r.o >= RING_REWIND_AT {
                r.o = fold_ring(r.buf.as_mut_slice(), r.o);
            }
            let d = [
                1,
                2,
                3,
                7,
                15,
                16,
                17,
                257,
                258,
                WINDOW - 1,
                WINDOW,
                1 + i * 347 % WINDOW,
            ][i % 12];
            let n = 3 + (i * 173) % 256;
            cyclic_copy(r.buf.as_mut_slice(), r.o, d, n);
            r.o += n;
            for _ in 0..n {
                model.push(model[model.len() - d]);
            }
            let l = i.to_le_bytes();
            r.push_stored(&l);
            model.extend(l.map(u16::from));
            if i % 83 == 0 || r.o < 300 {
                r.finish(&mut phi);
                assert_eq!(phi[..], model[model.len() - WINDOW..]);
            }
        }
    }
}
