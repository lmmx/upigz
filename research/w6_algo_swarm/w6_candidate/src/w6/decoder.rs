//! Wave 6 Dual-IR Decoder Kernels (`#![forbid(unsafe_code)]`):
//! 1. `body_clean_slice::<PAL_TRAP>` — Register-lean `direct_1t`-style `u8` decoder with
//!    zero-cost `PAL_COLL = 1<<12` cold-exit trapping.
//! 2. `body_tokens_ringfree` — 11-register `SF-TOK` L1-slab ring-free token constructor
//!    (zero `RingLinear`, zero `phi`, zero `u16` match copies).
//! 3. `body_tokens_phase_a` — L2-resident `192 KiB` `RingLinear` (`98,304 u16` entries,
//!    stride `65,214`) with `64 KiB` milestone checks for `K == 0` extinction and
//!    `1 <= K <= 128` palette collapse (`p_1 >= 32,768`).
//! 4. `replay_tokens_crc` — Fast `L2` token replay with 8-byte zero-padded `lits`,
//!    stripe-fused CRC-32, and strict `dist > o + hist_len` short-history guard.

use crate::base::fast_tables::{DB, DIST_ENOUGH, EOB, EXC, LB, LIT_ENOUGH, SUB};
use crate::base::l2_copy::{match_copy_u16_l2, match_copy_u8_l2};
use crate::base::Err;
use crate::w6::palette::{
    census_window_u16, compact_palette_dead, find_free_remap_byte, remap_window_single_byte,
    scan_window_u8_live, translate_window_u16_to_u8, CensusResult, PaletteMap, PaletteSlab,
    SlabPool, LIN_OUT_MARGIN, MAX_BAILOUTS, MAX_COLLISIONS, REMAP_COOLDOWN, SLAB_PAYLOAD, SYM_BASE,
    WINDOW,
};
use crate::w6::tables::{Bits, W6Tables, PAL_COLL};
use std::io::Write;

pub const MAX_LIT_RUN: u32 = 510;
pub const LIT_ONLY_TAG: u32 = 0xFF80_0000;
pub const MAX_LIT_ONLY: u32 = 0x007F_FFFF;
pub const STRIPE_64K: usize = 65_536;

/// Linear rewind ring (`196,608 u16` entries, stride `163,518`, matching W5 `R192K` to avoid
/// 2.5x excess `memmove` when staying in Phase A), with `64 KiB` early collapse milestone
/// (`RING_MILESTONE_STEP = 65,214`) so collapsing chunks touch only `<= 192 KiB` in L2!
pub const RING_192K_ENTRIES: usize = 196_608;
pub const RING_192K_REWIND_AT: usize = RING_192K_ENTRIES - LIN_OUT_MARGIN;
pub const RING_MILESTONE_STEP: usize = 65_214;

/// L4 streaming ring for Chunk 0 (`192 KiB` `u8`, L2-resident).
pub const L4_RING_CAP: usize = 192 * 1024;
pub const L4_RING_END: usize = L4_RING_CAP - LIN_OUT_MARGIN;

/// Minimum remaining compressed bytes in chunk before activating `K > 0` palette mode
/// (avoids paying transition cost on tiny chunk tails, per Adv 3 / `inv4`).
pub const MIN_REM_IN_FOR_PALETTE: usize = 16 * 1024;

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
fn copy_match_u8_base(out: &mut [u8], o: usize, len: usize, dist: usize) {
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
fn copy_match_u16_w5(buf: &mut [u16], o: usize, len: usize, dist: usize) {
    let mut s = o - dist;
    let mut t = o;
    let end = o + len;
    if dist >= 4 {
        macro_rules! w5 {
            () => {
                let w: [u16; 4] = buf[s..s + 4].try_into().unwrap();
                buf[t..t + 4].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 4..s + 8].try_into().unwrap();
                buf[t + 4..t + 8].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 8..s + 12].try_into().unwrap();
                buf[t + 8..t + 12].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 12..s + 16].try_into().unwrap();
                buf[t + 12..t + 16].copy_from_slice(&w);
                let w: [u16; 4] = buf[s + 16..s + 20].try_into().unwrap();
                buf[t + 16..t + 20].copy_from_slice(&w);
                s += 20;
                t += 20;
            };
        }
        w5!();
        while t < end {
            w5!();
        }
    } else if dist == 1 {
        let v = [buf[s]; 4];
        buf[t..t + 4].copy_from_slice(&v);
        buf[t + 4..t + 8].copy_from_slice(&v);
        buf[t + 8..t + 12].copy_from_slice(&v);
        buf[t + 12..t + 16].copy_from_slice(&v);
        t += 16;
        while t < end {
            buf[t..t + 4].copy_from_slice(&v);
            t += 4;
        }
    } else {
        while t < end {
            buf[t] = buf[s];
            s += 1;
            t += 1;
        }
    }
}

/// Strictly L2-resident `192 KiB` linear rewind ring (`98,304 u16` entries).
pub struct RingLinear192K {
    pub buf: Vec<u16>,
    pub o: usize,
    pub total_out: usize,
    pub next_milestone: usize,
}

impl RingLinear192K {
    pub fn new() -> Self {
        let mut buf = vec![0u16; RING_192K_ENTRIES];
        for i in 0..WINDOW {
            buf[i] = SYM_BASE | (i as u16);
        }
        Self {
            buf,
            o: WINDOW,
            total_out: 0,
            next_milestone: WINDOW + RING_MILESTONE_STEP,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        for i in 0..WINDOW {
            self.buf[i] = SYM_BASE | (i as u16);
        }
        self.o = WINDOW;
        self.total_out = 0;
        self.next_milestone = WINDOW + RING_MILESTONE_STEP;
    }

    /// Seed the ring from a `32 KiB` palette-encoded `u8` window upon monotonic bailout.
    #[inline]
    pub fn seed_from_palette_u8(&mut self, win_u8: &[u8], pal: &PaletteMap, total_out: usize) {
        debug_assert_eq!(win_u8.len(), WINDOW);
        let map = &pal.byte_to_sym;
        for (dst, &b) in self.buf[..WINDOW].iter_mut().zip(win_u8.iter()) {
            *dst = map[b as usize];
        }
        self.o = WINDOW;
        self.total_out = total_out;
        self.next_milestone = WINDOW + RING_MILESTONE_STEP;
    }

    #[inline(always)]
    pub fn push_stored(&mut self, src: &[u8]) {
        let mut rem = src;
        while !rem.is_empty() {
            if self.o >= RING_192K_REWIND_AT {
                self.buf.copy_within(self.o - WINDOW..self.o, 0);
                self.o = WINDOW;
                self.next_milestone = WINDOW + RING_MILESTONE_STEP;
            }
            let space = (RING_192K_REWIND_AT - self.o).max(1);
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
        phi.copy_from_slice(&self.buf[self.o - WINDOW..self.o]);
    }
}

/// Compact split-lane token stream (`lits` + `cmds`) with reversible 8-byte zero-padding.
#[derive(Default, Clone)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    pub lits_len: usize,
    pub cmds: Vec<u32>,
    pub out_len: usize,
    pub pending_lit_run: u32,
    pub finalized: bool,
}

impl TokenStream {
    #[inline]
    pub fn clear(&mut self) {
        self.lits.clear();
        self.lits_len = 0;
        self.cmds.clear();
        self.out_len = 0;
        self.pending_lit_run = 0;
        self.finalized = false;
    }

    #[inline]
    pub fn tok_bytes(&self) -> usize {
        let l = if self.finalized {
            self.lits_len
        } else {
            self.lits.len()
        };
        l + self.cmds.len() * 4
    }

    #[inline(always)]
    pub fn flush_pending_lits(&mut self) {
        let mut r = self.pending_lit_run;
        while r > MAX_LIT_RUN {
            let chunk = r.min(MAX_LIT_ONLY);
            self.cmds.push(LIT_ONLY_TAG | chunk);
            r -= chunk;
        }
        self.pending_lit_run = r;
    }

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

    /// Reversibly strip the 8-byte zero-pad so `run_continue` can seamlessly append more
    /// tokens on false-positive chunk recovery without losing or duplicating bytes.
    #[inline]
    pub fn unfinalize_for_continue(&mut self) {
        if self.finalized {
            self.lits.truncate(self.lits_len);
            self.finalized = false;
        }
    }
}

#[inline(always)]
fn flush_lits_vec(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let chunk = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | chunk);
        lit_run -= chunk;
    }
    lit_run
}

/// Ordered output segment of a decoded speculative chunk.
/// Guarantees exact byte ordering across `Tokens -> PaletteSlab* -> PostBailoutTokens -> ConcreteSlab*`.
pub enum ChunkSegment {
    Tokens(TokenStream),
    Slab(PaletteSlab),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgePhase {
    PhaseATokens,
    PhaseBPalette,
    PhaseCConcrete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyExit {
    Eob,
    SlabFull,
    PalColl(u8),
}

/// Complete per-chunk state for `W6` workers (`BridgePhi` or `RingFreeTok`).
/// Pooled and reused across chunks with zero `memset`.
pub struct W6Slot {
    pub tables: W6Tables,
    pub ring: RingLinear192K,
    pub phi: Box<[u16; WINDOW]>,
    pub has_phi: bool,
    pub is_ringfree: bool,
    pub phase: BridgePhase,
    pub pal: PaletteMap,
    pub collisions: u32,
    pub bailouts: u32,
    pub last_remap_out: usize,
    pub segments: Vec<ChunkSegment>,
    /// Active open token stream (when in `PhaseATokens` or `is_ringfree`).
    pub active_tok: TokenStream,
    /// Active open slab (when in `PhaseBPalette` or `PhaseCConcrete`; kept intact across
    /// `stop_bitpos` so `ContinueFront` FP recovery seamlessly resumes in the open slab!).
    pub active_slab: Option<PaletteSlab>,
    /// Running CRC hasher for the active Phase C (`k == 0`) slab.
    pub concrete_crc: crc32fast::Hasher,
    pub concrete_hashed: usize,
    pub total_out: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: u64,
    // Diagnostics
    pub palette_bytes: u64,
    pub concrete_bytes: u64,
    pub token_bytes_emitted: u64,
    pub entered_palette: bool,
    pub entered_concrete: bool,
    pub remaps: u32,
}

impl W6Slot {
    pub fn new() -> Self {
        Self {
            tables: W6Tables::default(),
            ring: RingLinear192K::new(),
            phi: vec![0u16; WINDOW].try_into().unwrap(),
            has_phi: false,
            is_ringfree: false,
            phase: BridgePhase::PhaseATokens,
            pal: PaletteMap::default(),
            collisions: 0,
            bailouts: 0,
            last_remap_out: 0,
            segments: Vec::new(),
            active_tok: TokenStream::default(),
            active_slab: None,
            concrete_crc: crc32fast::Hasher::new(),
            concrete_hashed: 0,
            total_out: 0,
            end_bitpos: 0,
            finished: false,
            blocks: 0,
            palette_bytes: 0,
            concrete_bytes: 0,
            token_bytes_emitted: 0,
            entered_palette: false,
            entered_concrete: false,
            remaps: 0,
        }
    }

    pub fn reset(&mut self, slab_pool: &mut SlabPool, is_ringfree: bool) {
        // Return any slabs back to the pool (zero `memset`).
        for seg in self.segments.drain(..) {
            if let ChunkSegment::Slab(s) = seg {
                slab_pool.release(s);
            }
        }
        if let Some(s) = self.active_slab.take() {
            slab_pool.release(s);
        }
        self.active_tok.clear();
        self.is_ringfree = is_ringfree;
        self.has_phi = !is_ringfree;
        if !is_ringfree {
            self.ring.reset();
        }
        self.phase = BridgePhase::PhaseATokens;
        self.pal.reset();
        self.collisions = 0;
        self.bailouts = 0;
        self.last_remap_out = 0;
        self.concrete_crc = crc32fast::Hasher::new();
        self.concrete_hashed = 0;
        self.total_out = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.palette_bytes = 0;
        self.concrete_bytes = 0;
        self.token_bytes_emitted = 0;
        self.entered_palette = false;
        self.entered_concrete = false;
        self.remaps = 0;
    }

    /// Seal all remaining open segments and extract exact `Φ_k` once the chunk is committed
    /// (called only after FP chaining confirms this chunk will NOT `run_continue`).
    pub fn seal_for_commit(&mut self) {
        if self.is_ringfree {
            self.active_tok.finalize_cmds();
            self.token_bytes_emitted = self.active_tok.tok_bytes() as u64;
            if self.active_tok.out_len > 0 || self.segments.is_empty() {
                let tok = std::mem::take(&mut self.active_tok);
                self.segments.push(ChunkSegment::Tokens(tok));
            }
            self.has_phi = false;
            return;
        }
        match self.phase {
            BridgePhase::PhaseATokens => {
                self.ring.finish(&mut self.phi);
                self.active_tok.finalize_cmds();
                self.token_bytes_emitted += self.active_tok.tok_bytes() as u64;
                if self.active_tok.out_len > 0 || self.segments.is_empty() {
                    let tok = std::mem::take(&mut self.active_tok);
                    self.segments.push(ChunkSegment::Tokens(tok));
                }
            }
            BridgePhase::PhaseBPalette => {
                if let Some(mut slab) = self.active_slab.take() {
                    let win_start = slab.len;
                    let win_u8 = &slab.buf[win_start..win_start + WINDOW];
                    self.pal.extract_phi_u8(win_u8, &mut self.phi);
                    slab.snapshot_palette(&self.pal);
                    self.palette_bytes += slab.len as u64;
                    if slab.len > 0 {
                        self.segments.push(ChunkSegment::Slab(slab));
                    } else {
                        // Keep empty slab dropped / caller returns to pool
                        self.active_slab = Some(slab);
                    }
                }
            }
            BridgePhase::PhaseCConcrete => {
                if let Some(mut slab) = self.active_slab.take() {
                    if self.concrete_hashed < slab.len {
                        let h0 = WINDOW + self.concrete_hashed;
                        let h1 = WINDOW + slab.len;
                        self.concrete_crc.update(&slab.buf[h0..h1]);
                        self.concrete_hashed = slab.len;
                    }
                    let win_start = slab.len;
                    let win_u8 = &slab.buf[win_start..win_start + WINDOW];
                    for (dst, &b) in self.phi.iter_mut().zip(win_u8.iter()) {
                        *dst = b as u16;
                    }
                    slab.k = 0;
                    slab.concrete_crc = self.concrete_crc.clone().finalize();
                    self.concrete_bytes += slab.len as u64;
                    if slab.len > 0 {
                        self.segments.push(ChunkSegment::Slab(slab));
                    } else {
                        self.active_slab = Some(slab);
                    }
                }
            }
        }
        self.has_phi = true;
    }

    fn flush_active_tok_segment(&mut self) {
        if self.active_tok.out_len > 0 {
            self.active_tok.finalize_cmds();
            self.token_bytes_emitted += self.active_tok.tok_bytes() as u64;
            let tok = std::mem::take(&mut self.active_tok);
            self.segments.push(ChunkSegment::Tokens(tok));
        } else {
            self.active_tok.clear();
        }
    }
}

/// Read an RFC 1951 stored block (`BTYPE=00`) strictly within `raw_end`.
#[inline(always)]
fn read_stored<'a>(b: &mut Bits<'a>) -> Result<&'a [u8], Err> {
    b.align();
    let len = b.take(16)? as u16;
    let nlen = b.take(16)? as u16;
    if len != !nlen {
        return Err("stored length mismatch");
    }
    let n = len as usize;
    let start = (b.bitpos() / 8) as usize;
    let end = start.checked_add(n).ok_or("input overrun")?;
    if end > b.raw_end || end > b.inp.len() {
        return Err("input overrun");
    }
    let src = &b.inp[start..end];
    b.pos = end;
    b.bb = 0;
    b.bc = 0;
    Ok(src)
}

/// Verified register-lean `clean_slice` `u8` DEFLATE body decoder (Adv 2 Probe 1:
/// `-0.79 Ir/B` on `cg_wd-16`, `-2.06 Ir/B` on `cg_binary-8`, `+0.0005 Ir/B` with `PAL_TRAP=true`).
///
/// Decodes into fixed slice `out_slice` starting at offset `o`, stopping cleanly at:
/// - `BodyExit::Eob` (block complete)
/// - `BodyExit::SlabFull` (`o >= out_slice.len() - LIN_OUT_MARGIN`, no partial symbol consumed!)
/// - `BodyExit::PalColl(sym)` (only when `PAL_TRAP == true`, after consuming `sym`'s bits)
///
/// `min_o` enforces strict distance bounds `dst <= o - min_o` (use `0` for slabs where
/// `out_slice[0..WINDOW]` is history and `o >= WINDOW`, or `0` on Chunk 0 fresh/stream).
#[inline(never)]
pub fn body_clean_slice<const PAL_TRAP: bool>(
    tables: &W6Tables,
    b: &mut Bits<'_>,
    out_slice: &mut [u8],
    mut o: usize,
    min_o: usize,
) -> Result<(usize, BodyExit), Err> {
    let lit: &[u32; LIT_ENOUGH] = &tables.lit;
    let dist: &[u32; DIST_ENOUGH] = &tables.dist;
    let inp = b.inp;
    let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
    let in_end = b.fast_in_end();
    let out_end = out_slice.len().saturating_sub(LIN_OUT_MARGIN);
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

    if o >= out_end {
        return Ok((o, BodyExit::SlabFull));
    }

    let exit_opt: Option<BodyExit> = if pos >= in_end {
        None
    } else {
        if (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        'fast: loop {
            if o >= out_end {
                break Some(BodyExit::SlabFull);
            }
            if pos >= in_end {
                break None;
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
                        if let Some(d3) =
                            out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<3>())
                        {
                            *d3 = [l0, l1, l2];
                        } else {
                            break Some(BodyExit::SlabFull);
                        }
                        o += 3;
                        if pos >= in_end {
                            break None;
                        }
                        refill!();
                        continue;
                    }
                    if let Some(d2) = out_slice.get_mut(o..).and_then(|s| s.first_chunk_mut::<2>())
                    {
                        *d2 = [l0, l1];
                    } else {
                        break Some(BodyExit::SlabFull);
                    }
                    o += 2;
                } else {
                    if let Some(slot) = out_slice.get_mut(o) {
                        *slot = l0;
                    } else {
                        break Some(BodyExit::SlabFull);
                    }
                    o += 1;
                }
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        break Some(BodyExit::Eob);
                    }
                    if PAL_TRAP && (e & PAL_COLL != 0) {
                        break Some(BodyExit::PalColl((e >> 16) as u8));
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
                    if let Some(slot) = out_slice.get_mut(o) {
                        *slot = l;
                    } else {
                        break Some(BodyExit::SlabFull);
                    }
                    o += 1;
                    if pos >= in_end {
                        break None;
                    }
                    refill!();
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break Some(BodyExit::Eob);
                    }
                    if PAL_TRAP && (e & PAL_COLL != 0) {
                        break Some(BodyExit::PalColl((e >> 16) as u8));
                    }
                    return Err("invalid literal/length code");
                }
            }
            let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
            if pos >= in_end {
                // Restore bitpos cleanly before match distance decode? No: we already consumed
                // the length symbol, so finish this single match in safe scalar tail below!
                let mut tmp_b = Bits {
                    inp,
                    raw_end: b.raw_end,
                    pos,
                    bb,
                    bc: bc & 0xff,
                };
                if tmp_b.bc < 32 {
                    tmp_b.refill()?;
                }
                let mut d = dist[(tmp_b.bb & DM) as usize];
                if d & SUB != 0 {
                    let c = d & 0x3f;
                    if tmp_b.bc < c {
                        return Err("input overrun");
                    }
                    tmp_b.bb >>= c;
                    tmp_b.bc -= c;
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (tmp_b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                }
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
                let need = d & 0x3f;
                if tmp_b.bc < need {
                    tmp_b.refill()?;
                    if tmp_b.bc < need {
                        return Err("input overrun");
                    }
                }
                let saved_d = tmp_b.bb;
                tmp_b.bb >>= need;
                tmp_b.bc -= need;
                let dst = (d >> 16) as usize + extra(saved_d, d);
                if dst == 0 || dst > o - min_o {
                    return Err("distance too far back");
                }
                copy_match_u8_base(out_slice, o, len, dst);
                o += len;
                pos = tmp_b.pos;
                bb = tmp_b.bb;
                bc = tmp_b.bc;
                break None;
            }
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
            if dst == 0 || dst > o - min_o {
                return Err("distance too far back");
            }
            if !match_copy_u8_l2(out_slice, o, dst, len) {
                copy_match_u8_base(out_slice, o, len, dst);
            }
            o += len;
            if pos >= in_end {
                break None;
            }
            e = lit[(bb & LM) as usize];
            refill!();
            continue 'fast;
        }
    };

    bc &= 0xff;
    if let Some(ex) = exit_opt {
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        return Ok((o, ex));
    }

    // Strict bounded scalar tail (handles near-EOF input cleanly without reading past `raw_end`)
    b.pos = pos;
    b.bb = bb;
    b.bc = bc;
    loop {
        if o >= out_end {
            return Ok((o, BodyExit::SlabFull));
        }
        if b.bc < 32 {
            b.refill()?;
        }
        let mut e = lit[(b.bb & LM) as usize];
        if e & SUB != 0 {
            let c = e & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((e >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
        }
        let need = e & 0x3f;
        if b.bc < need {
            b.refill()?;
            if b.bc < need {
                return Err("input overrun");
            }
        }
        if (e as i32) < 0 {
            b.bb >>= need;
            b.bc -= need;
            out_slice[o] = (e >> 16) as u8;
            o += 1;
            continue;
        }
        if e & EXC != 0 {
            if e & EOB != 0 {
                b.bb >>= need;
                b.bc -= need;
                return Ok((o, BodyExit::Eob));
            }
            if PAL_TRAP && (e & PAL_COLL != 0) {
                b.bb >>= need;
                b.bc -= need;
                return Ok((o, BodyExit::PalColl((e >> 16) as u8)));
            }
            return Err("invalid literal/length code");
        }
        let saved = b.bb;
        b.bb >>= need;
        b.bc -= need;
        let len = (e >> 16) as usize + extra(saved, e);
        if b.bc < 32 {
            b.refill()?;
        }
        let mut d = dist[(b.bb & DM) as usize];
        if d & SUB != 0 {
            let c = d & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((d >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
            d = *dist.get(sub_idx).ok_or("invalid distance code")?;
        }
        if d & EXC != 0 {
            return Err("invalid distance code");
        }
        let dneed = d & 0x3f;
        if b.bc < dneed {
            b.refill()?;
            if b.bc < dneed {
                return Err("input overrun");
            }
        }
        let saved_d = b.bb;
        b.bb >>= dneed;
        b.bc -= dneed;
        let dst = (d >> 16) as usize + extra(saved_d, d);
        if dst == 0 || dst > o - min_o {
            return Err("distance too far back");
        }
        copy_match_u8_base(out_slice, o, len, dst);
        o += len;
    }
}

/// **Survivor #2 (`SF-TOK`)**: 11-register Ring-Free L1-Slab Token Constructor!
/// Zero `RingLinear(u16)`, zero `u16` match copies, zero rewinds, zero `phi`.
/// Fixes Adv 1 Test 5 (`total_out` incremented on EVERY literal and match, never lost on `lit_run > 510`).
#[inline(never)]
pub fn body_tokens_ringfree(
    tables: &W6Tables,
    b: &mut Bits<'_>,
    tok: &mut TokenStream,
) -> Result<(), Err> {
    let lit: &[u32; LIT_ENOUGH] = &tables.lit;
    let dist: &[u32; DIST_ENOUGH] = &tables.dist;
    let inp = b.inp;
    let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
    let in_end = b.fast_in_end();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;

    const LIT_SLAB: usize = 16_384;
    const CMD_SLAB: usize = 4_096;
    if tok.lits.capacity() == 0 {
        tok.lits.reserve(131_072);
    }
    if tok.cmds.capacity() == 0 {
        tok.cmds.reserve(32_768);
    }
    let mut lit_slab = [0u8; LIT_SLAB];
    let mut cmd_slab = [0u32; CMD_SLAB];
    let mut lp = 0usize;
    let mut cp = 0usize;
    let mut lit_run: u32 = tok.pending_lit_run;
    let mut written: usize = 0;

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
    macro_rules! flush_slabs {
        () => {{
            #[allow(unused_assignments)]
            {
                if lp > 0 {
                    tok.lits.extend_from_slice(&lit_slab[..lp]);
                    lp = 0;
                }
                if cp > 0 {
                    tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                    cp = 0;
                }
            }
        }};
    }

    let ended = if pos >= in_end {
        false
    } else {
        if (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        'fast: loop {
            if pos >= in_end {
                break false;
            }
            if lp >= LIT_SLAB - 8 {
                tok.lits.extend_from_slice(&lit_slab[..lp]);
                lp = 0;
            }
            if cp >= CMD_SLAB - 4 {
                tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                cp = 0;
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
                        lit_slab[lp] = l0;
                        lit_slab[lp + 1] = l1;
                        lit_slab[lp + 2] = l2;
                        lp += 3;
                        lit_run += 3;
                        written += 3;
                        if pos >= in_end {
                            break false;
                        }
                        refill!();
                        continue;
                    }
                    lit_slab[lp] = l0;
                    lit_slab[lp + 1] = l1;
                    lp += 2;
                    lit_run += 2;
                    written += 2;
                } else {
                    lit_slab[lp] = l0;
                    lp += 1;
                    lit_run += 1;
                    written += 1;
                }
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    flush_slabs!();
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
                    lit_slab[lp] = l;
                    lp += 1;
                    lit_run += 1;
                    written += 1;
                    if pos >= in_end {
                        break false;
                    }
                    refill!();
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    flush_slabs!();
                    return Err("invalid literal/length code");
                }
            }
            let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
            if pos >= in_end {
                let mut tmp_b = Bits {
                    inp,
                    raw_end: b.raw_end,
                    pos,
                    bb,
                    bc: bc & 0xff,
                };
                if tmp_b.bc < 32 {
                    tmp_b.refill()?;
                }
                let mut d = dist[(tmp_b.bb & DM) as usize];
                if d & SUB != 0 {
                    let c = d & 0x3f;
                    if tmp_b.bc < c {
                        return Err("input overrun");
                    }
                    tmp_b.bb >>= c;
                    tmp_b.bc -= c;
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (tmp_b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                }
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
                let need = d & 0x3f;
                if tmp_b.bc < need {
                    tmp_b.refill()?;
                    if tmp_b.bc < need {
                        return Err("input overrun");
                    }
                }
                let saved_d = tmp_b.bb;
                tmp_b.bb >>= need;
                tmp_b.bc -= need;
                let dst = (d >> 16) as usize + extra(saved_d, d);
                if dst == 0 || dst > WINDOW {
                    return Err("distance too far back");
                }
                while lit_run > MAX_LIT_RUN {
                    let chunk = lit_run.min(MAX_LIT_ONLY);
                    if cp >= CMD_SLAB - 2 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
                    }
                    cmd_slab[cp] = LIT_ONLY_TAG | chunk;
                    cp += 1;
                    lit_run -= chunk;
                }
                cmd_slab[cp] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                cp += 1;
                lit_run = 0;
                written += len;
                pos = tmp_b.pos;
                bb = tmp_b.bb;
                bc = tmp_b.bc;
                break false;
            }
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    flush_slabs!();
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
                    flush_slabs!();
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved_d = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved_d, d);
            if dst == 0 || dst > WINDOW {
                flush_slabs!();
                return Err("distance too far back");
            }
            if lit_run > MAX_LIT_RUN {
                while lit_run > MAX_LIT_RUN {
                    let chunk = lit_run.min(MAX_LIT_ONLY);
                    if cp >= CMD_SLAB - 2 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
                    }
                    cmd_slab[cp] = LIT_ONLY_TAG | chunk;
                    cp += 1;
                    lit_run -= chunk;
                }
            }
            cmd_slab[cp] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
            cp += 1;
            lit_run = 0;
            written += len;
            if pos >= in_end {
                break false;
            }
            e = lit[(bb & LM) as usize];
            refill!();
            continue 'fast;
        }
    };

    flush_slabs!();
    bc &= 0xff;
    b.pos = pos;
    b.bb = bb;
    b.bc = bc;
    tok.out_len += written;
    tok.pending_lit_run = lit_run;
    if ended {
        return Ok(());
    }

    // Strict bounded scalar tail
    loop {
        if b.bc < 32 {
            b.refill()?;
        }
        let mut e = lit[(b.bb & LM) as usize];
        if e & SUB != 0 {
            let c = e & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((e >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
        }
        let need = e & 0x3f;
        if b.bc < need {
            b.refill()?;
            if b.bc < need {
                return Err("input overrun");
            }
        }
        if (e as i32) < 0 {
            b.bb >>= need;
            b.bc -= need;
            tok.lits.push((e >> 16) as u8);
            tok.pending_lit_run += 1;
            tok.out_len += 1;
            continue;
        }
        if e & EXC != 0 {
            if e & EOB != 0 {
                b.bb >>= need;
                b.bc -= need;
                return Ok(());
            }
            return Err("invalid literal/length code");
        }
        let saved = b.bb;
        b.bb >>= need;
        b.bc -= need;
        let len = (e >> 16) as usize + extra(saved, e);
        if b.bc < 32 {
            b.refill()?;
        }
        let mut d = dist[(b.bb & DM) as usize];
        if d & SUB != 0 {
            let c = d & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((d >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
            d = *dist.get(sub_idx).ok_or("invalid distance code")?;
        }
        if d & EXC != 0 {
            return Err("invalid distance code");
        }
        let dneed = d & 0x3f;
        if b.bc < dneed {
            b.refill()?;
            if b.bc < dneed {
                return Err("input overrun");
            }
        }
        let saved_d = b.bb;
        b.bb >>= dneed;
        b.bc -= dneed;
        let dst = (d >> 16) as usize + extra(saved_d, d);
        if dst == 0 || dst > WINDOW {
            return Err("distance too far back");
        }
        tok.pending_lit_run = flush_lits_vec(&mut tok.cmds, tok.pending_lit_run);
        tok.cmds.push((tok.pending_lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
        tok.pending_lit_run = 0;
        tok.out_len += len;
    }
}

pub enum PhaseAExit {
    Eob,
    /// Reached `64 KiB` rewind milestone with `ring.total_out >= WINDOW`; caller checks census!
    Milestone,
}

/// Phase A (`BridgePhi`) L2-resident `192 KiB` `RingLinear` token constructor.
/// When `CHECK_MILESTONE == true`, exits cleanly at each `64 KiB` rewind boundary once
/// `ring.total_out >= WINDOW` so the caller can run `census_window_u16` (zero census code
/// inside `'fast` — zero register spill!).
#[inline(never)]
pub fn body_tokens_phase_a<const CHECK_MILESTONE: bool>(
    tables: &W6Tables,
    b: &mut Bits<'_>,
    tok: &mut TokenStream,
    ring: &mut RingLinear192K,
) -> Result<PhaseAExit, Err> {
    let lit: &[u32; LIT_ENOUGH] = &tables.lit;
    let dist: &[u32; DIST_ENOUGH] = &tables.dist;
    let inp = b.inp;
    let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
    let in_end = b.fast_in_end();
    const LM: u64 = (1 << LB) - 1;
    const DM: u64 = (1 << DB) - 1;
    const LIT_SLAB: usize = 4096;
    const CMD_SLAB: usize = 1024;

    if tok.lits.capacity() == 0 {
        tok.lits.reserve(131_072);
    }
    if tok.cmds.capacity() == 0 {
        tok.cmds.reserve(32_768);
    }

    let mut lit_slab = [0u8; LIT_SLAB];
    let mut cmd_slab = [0u32; CMD_SLAB];
    let mut lp = 0usize;
    let mut cp = 0usize;

    let buf: &mut [u16; RING_192K_ENTRIES] = ring.buf.as_mut_slice().try_into().unwrap();
    let mut o = ring.o;
    let stop_o = if CHECK_MILESTONE {
        ring.next_milestone.min(RING_192K_REWIND_AT)
    } else {
        RING_192K_REWIND_AT
    };
    let mut written = 0usize;
    let mut lit_run = tok.pending_lit_run;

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
    macro_rules! flush_slabs {
        () => {{
            #[allow(unused_assignments)]
            {
                if lp > 0 {
                    tok.lits.extend_from_slice(&lit_slab[..lp]);
                    lp = 0;
                }
                if cp > 0 {
                    tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                    cp = 0;
                }
            }
        }};
    }

    let exit_fast: Option<PhaseAExit> = if pos >= in_end {
        None
    } else {
        if (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        'fast: loop {
            if o >= stop_o {
                if CHECK_MILESTONE && ring.total_out + written >= WINDOW {
                    break Some(PhaseAExit::Milestone);
                }
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
            }
            if pos >= in_end {
                break None;
            }
            if lp >= LIT_SLAB - 8 {
                tok.lits.extend_from_slice(&lit_slab[..lp]);
                lp = 0;
            }
            if cp >= CMD_SLAB - 8 {
                tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                cp = 0;
            }
            let mut saved = bb;
            consume!(e);
            if (e as i32) < 0 {
                let l0 = (e >> 16) as u8;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                lit_slab[lp] = l0;
                buf[o] = l0 as u16;
                if (e as i32) < 0 {
                    let l1 = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lit_slab[lp + 1] = l1;
                    buf[o + 1] = l1 as u16;
                    if (e as i32) < 0 {
                        let l2 = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        lit_slab[lp + 2] = l2;
                        buf[o + 2] = l2 as u16;
                        lp += 3;
                        o += 3;
                        written += 3;
                        lit_run += 3;
                        if pos >= in_end {
                            break None;
                        }
                        refill!();
                        continue;
                    }
                    lp += 2;
                    o += 2;
                    written += 2;
                    lit_run += 2;
                } else {
                    lp += 1;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                }
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        break Some(PhaseAExit::Eob);
                    }
                    flush_slabs!();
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
                    lit_slab[lp] = l;
                    buf[o] = l as u16;
                    lp += 1;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                    if pos >= in_end {
                        break None;
                    }
                    refill!();
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break Some(PhaseAExit::Eob);
                    }
                    flush_slabs!();
                    return Err("invalid literal/length code");
                }
            }
            let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
            if pos >= in_end {
                flush_slabs!();
                let mut tmp_b = Bits {
                    inp,
                    raw_end: b.raw_end,
                    pos,
                    bb,
                    bc: bc & 0xff,
                };
                if tmp_b.bc < 32 {
                    tmp_b.refill()?;
                }
                let mut d = dist[(tmp_b.bb & DM) as usize];
                if d & SUB != 0 {
                    let c = d & 0x3f;
                    if tmp_b.bc < c {
                        return Err("input overrun");
                    }
                    tmp_b.bb >>= c;
                    tmp_b.bc -= c;
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (tmp_b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                }
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
                let need = d & 0x3f;
                if tmp_b.bc < need {
                    tmp_b.refill()?;
                    if tmp_b.bc < need {
                        return Err("input overrun");
                    }
                }
                let saved_d = tmp_b.bb;
                tmp_b.bb >>= need;
                tmp_b.bc -= need;
                let dst = (d >> 16) as usize + extra(saved_d, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                copy_match_u16_w5(buf, o, len, dst);
                o += len;
                written += len;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits_vec(&mut tok.cmds, lit_run);
                }
                tok.cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                pos = tmp_b.pos;
                bb = tmp_b.bb;
                bc = tmp_b.bc;
                break None;
            }
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    flush_slabs!();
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
                    flush_slabs!();
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved_d = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved_d, d);
            if dst == 0 || dst > o {
                flush_slabs!();
                return Err("distance too far back");
            }
            if !match_copy_u16_l2(buf, o, dst, len) {
                copy_match_u16_w5(buf, o, len, dst);
            }
            o += len;
            written += len;
            if lit_run > MAX_LIT_RUN {
                while lit_run > MAX_LIT_RUN {
                    if cp >= CMD_SLAB - 2 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
                    }
                    let chunk = lit_run.min(MAX_LIT_ONLY);
                    cmd_slab[cp] = LIT_ONLY_TAG | chunk;
                    cp += 1;
                    lit_run -= chunk;
                }
            }
            cmd_slab[cp] = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
            cp += 1;
            lit_run = 0;
            if pos >= in_end {
                break None;
            }
            e = lit[(bb & LM) as usize];
            refill!();
            continue 'fast;
        }
    };

    flush_slabs!();
    bc &= 0xff;
    ring.o = o;
    ring.total_out += written;
    tok.out_len += written;
    tok.pending_lit_run = lit_run;
    b.pos = pos;
    b.bb = bb;
    b.bc = bc;
    if let Some(ex) = exit_fast {
        return Ok(ex);
    }

    // Strict bounded scalar tail
    loop {
        if ring.o >= stop_o {
            if CHECK_MILESTONE && ring.total_out >= WINDOW {
                return Ok(PhaseAExit::Milestone);
            }
            ring.buf.copy_within(ring.o - WINDOW..ring.o, 0);
            ring.o = WINDOW;
        }
        if b.bc < 32 {
            b.refill()?;
        }
        let mut e = lit[(b.bb & LM) as usize];
        if e & SUB != 0 {
            let c = e & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((e >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
            e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
        }
        let need = e & 0x3f;
        if b.bc < need {
            b.refill()?;
            if b.bc < need {
                return Err("input overrun");
            }
        }
        if (e as i32) < 0 {
            let l = (e >> 16) as u8;
            b.bb >>= need;
            b.bc -= need;
            tok.lits.push(l);
            ring.buf[ring.o] = l as u16;
            ring.o += 1;
            ring.total_out += 1;
            tok.out_len += 1;
            tok.pending_lit_run += 1;
            continue;
        }
        if e & EXC != 0 {
            if e & EOB != 0 {
                b.bb >>= need;
                b.bc -= need;
                return Ok(PhaseAExit::Eob);
            }
            return Err("invalid literal/length code");
        }
        let saved = b.bb;
        b.bb >>= need;
        b.bc -= need;
        let len = (e >> 16) as usize + extra(saved, e);
        if b.bc < 32 {
            b.refill()?;
        }
        let mut d = dist[(b.bb & DM) as usize];
        if d & SUB != 0 {
            let c = d & 0x3f;
            if b.bc < c {
                return Err("input overrun");
            }
            b.bb >>= c;
            b.bc -= c;
            let sub_idx = ((d >> 16) & 0x7fff) as usize
                + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
            d = *dist.get(sub_idx).ok_or("invalid distance code")?;
        }
        if d & EXC != 0 {
            return Err("invalid distance code");
        }
        let dneed = d & 0x3f;
        if b.bc < dneed {
            b.refill()?;
            if b.bc < dneed {
                return Err("input overrun");
            }
        }
        let saved_d = b.bb;
        b.bb >>= dneed;
        b.bc -= dneed;
        let dst = (d >> 16) as usize + extra(saved_d, d);
        if dst == 0 || dst > ring.o {
            return Err("distance too far back");
        }
        copy_match_u16_w5(&mut ring.buf, ring.o, len, dst);
        ring.o += len;
        ring.total_out += len;
        tok.out_len += len;
        tok.pending_lit_run = flush_lits_vec(&mut tok.cmds, tok.pending_lit_run);
        tok.cmds.push((tok.pending_lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
        tok.pending_lit_run = 0;
    }
}

// =========================================================================
// Chunk Runners: DirectC0 (Stream & Fresh), SF-TOK RingFree, Bridge Palette
// =========================================================================

pub struct DirectC0Result {
    pub out_bytes: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub crc: u32,
    pub win: Box<[u8; WINDOW]>,
    pub hist_len: usize,
    pub blocks: u64,
}

/// Chunk 0 (`stream`): 1-pass `clean_slice` L4 `192 KiB` streaming ring directly to `writer`
/// (zero heap `tail_buf`, zero `memset`, inline stripe CRC-32).
pub fn run_direct_c0_stream<W: Write>(
    inp: &[u8],
    raw_end: usize,
    start_bp: u64,
    stop_bp: u64,
    tables: &mut W6Tables,
    ring_buf: &mut [u8],
    writer: &mut W,
) -> Result<DirectC0Result, Err> {
    debug_assert!(ring_buf.len() >= L4_RING_CAP);
    let mut b = Bits::at(inp, raw_end, start_bp)?;
    let mut o = 0usize;
    let mut flushed = 0usize;
    let mut total_out = 0usize;
    let mut crc = crc32fast::Hasher::new();
    let mut finished = false;
    let mut blocks = 0u64;

    macro_rules! flush_ring {
        ($final_flush:expr) => {{
            #[allow(unused_assignments)]
            if $final_flush {
                if o > flushed {
                    let s = &ring_buf[flushed..o];
                    crc.update(s);
                    writer.write_all(s).map_err(|_| "write failed")?;
                    flushed = o;
                }
            } else if o > WINDOW {
                let keep_start = o - WINDOW;
                if keep_start > flushed {
                    let s = &ring_buf[flushed..keep_start];
                    crc.update(s);
                    writer.write_all(s).map_err(|_| "write failed")?;
                }
                ring_buf.copy_within(keep_start..o, 0);
                o = WINDOW;
                flushed = flushed.saturating_sub(keep_start);
            }
        }};
    }

    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        blocks += 1;
        if btype == 0 {
            let mut src = read_stored(&mut b)?;
            total_out += src.len();
            while !src.is_empty() {
                if o >= L4_RING_END {
                    flush_ring!(false);
                }
                let space = (L4_RING_END - o).max(1);
                let n = src.len().min(space);
                ring_buf[o..o + n].copy_from_slice(&src[..n]);
                o += n;
                src = &src[n..];
            }
        } else {
            tables.load_block(&mut b, btype, None)?;
            loop {
                let before = o;
                let (new_o, ex) =
                    body_clean_slice::<false>(tables, &mut b, &mut ring_buf[..L4_RING_CAP], o, 0)?;
                o = new_o;
                total_out += o - before;
                match ex {
                    BodyExit::Eob => break,
                    BodyExit::SlabFull => {
                        flush_ring!(false);
                    }
                    BodyExit::PalColl(_) => unreachable!(),
                }
            }
        }
        if bfinal != 0 {
            finished = true;
            break;
        }
    }

    let hist_len = total_out.min(WINDOW);
    let mut win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    if hist_len > 0 {
        win[WINDOW - hist_len..WINDOW].copy_from_slice(&ring_buf[o - hist_len..o]);
    }
    flush_ring!(true);

    Ok(DirectC0Result {
        out_bytes: total_out,
        end_bitpos: b.bitpos(),
        finished,
        crc: crc.finalize(),
        win,
        hist_len,
        blocks,
    })
}

/// Chunk 0 (`fresh`): 1-pass `clean_slice` decoding DIRECTLY into bomb-safe `calloc` `out`
/// starting at `base_off` (zero Pass 2, zero copy, zero `F9` double-write!).
pub fn run_direct_c0_fresh(
    inp: &[u8],
    raw_end: usize,
    start_bp: u64,
    stop_bp: u64,
    tables: &mut W6Tables,
    out: &mut Vec<u8>,
    base_off: usize,
) -> Result<DirectC0Result, Err> {
    let mut b = Bits::at(inp, raw_end, start_bp)?;
    let mut o = base_off;
    let mut hashed = base_off;
    let mut crc = crc32fast::Hasher::new();
    let mut finished = false;
    let mut blocks = 0u64;

    if out.len() < base_off + STRIPE_64K + LIN_OUT_MARGIN {
        out.resize(base_off + STRIPE_64K + LIN_OUT_MARGIN, 0);
    }

    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        blocks += 1;
        if btype == 0 {
            let src = read_stored(&mut b)?;
            let need = o + src.len() + LIN_OUT_MARGIN;
            if out.len() < need {
                let next = (out.len() * 2).max(need + STRIPE_64K);
                out.resize(next, 0);
            }
            out[o..o + src.len()].copy_from_slice(src);
            o += src.len();
            if o - hashed >= STRIPE_64K {
                crc.update(&out[hashed..o]);
                hashed = o;
            }
        } else {
            tables.load_block(&mut b, btype, None)?;
            loop {
                let end = (o + STRIPE_64K + LIN_OUT_MARGIN).min(out.len());
                let (new_o, ex) = body_clean_slice::<false>(tables, &mut b, &mut out[..end], o, base_off)?;
                o = new_o;
                if o - hashed >= STRIPE_64K {
                    crc.update(&out[hashed..o]);
                    hashed = o;
                }
                match ex {
                    BodyExit::Eob => break,
                    BodyExit::SlabFull => {
                        if o + STRIPE_64K + LIN_OUT_MARGIN > out.len() {
                            let next = (out.len() * 2).max(o + 2 * STRIPE_64K + LIN_OUT_MARGIN);
                            out.resize(next, 0);
                        }
                    }
                    BodyExit::PalColl(_) => unreachable!(),
                }
            }
        }
        if bfinal != 0 {
            finished = true;
            break;
        }
    }

    if o > hashed {
        crc.update(&out[hashed..o]);
    }
    let total_out = o - base_off;
    let hist_len = total_out.min(WINDOW);
    let mut win: Box<[u8; WINDOW]> = vec![0u8; WINDOW].try_into().unwrap();
    if hist_len > 0 {
        win[WINDOW - hist_len..WINDOW].copy_from_slice(&out[o - hist_len..o]);
    }

    Ok(DirectC0Result {
        out_bytes: total_out,
        end_bitpos: b.bitpos(),
        finished,
        crc: crc.finalize(),
        win,
        hist_len,
        blocks,
    })
}

/// Continue Chunk 0 in `fresh` mode (when Chunk 1 was a false positive).
pub fn continue_direct_c0_fresh(
    inp: &[u8],
    raw_end: usize,
    prev: &mut DirectC0Result,
    stop_bp: u64,
    tables: &mut W6Tables,
    out: &mut Vec<u8>,
    base_off: usize,
) -> Result<(), Err> {
    let mut b = Bits::at(inp, raw_end, prev.end_bitpos)?;
    let mut o = base_off + prev.out_bytes;
    let mut hashed = o;
    let mut crc = crc32fast::Hasher::new_with_initial_len(prev.crc, prev.out_bytes as u64);

    if out.len() < o + STRIPE_64K + LIN_OUT_MARGIN {
        out.resize(o + STRIPE_64K + LIN_OUT_MARGIN, 0);
    }

    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        prev.blocks += 1;
        if btype == 0 {
            let src = read_stored(&mut b)?;
            let need = o + src.len() + LIN_OUT_MARGIN;
            if out.len() < need {
                let next = (out.len() * 2).max(need + STRIPE_64K);
                out.resize(next, 0);
            }
            out[o..o + src.len()].copy_from_slice(src);
            o += src.len();
            if o - hashed >= STRIPE_64K {
                crc.update(&out[hashed..o]);
                hashed = o;
            }
        } else {
            tables.load_block(&mut b, btype, None)?;
            loop {
                let end = (o + STRIPE_64K + LIN_OUT_MARGIN).min(out.len());
                let (new_o, ex) = body_clean_slice::<false>(tables, &mut b, &mut out[..end], o, base_off)?;
                o = new_o;
                if o - hashed >= STRIPE_64K {
                    crc.update(&out[hashed..o]);
                    hashed = o;
                }
                match ex {
                    BodyExit::Eob => break,
                    BodyExit::SlabFull => {
                        if o + STRIPE_64K + LIN_OUT_MARGIN > out.len() {
                            let next = (out.len() * 2).max(o + 2 * STRIPE_64K + LIN_OUT_MARGIN);
                            out.resize(next, 0);
                        }
                    }
                    BodyExit::PalColl(_) => unreachable!(),
                }
            }
        }
        if bfinal != 0 {
            prev.finished = true;
            break;
        }
    }

    if o > hashed {
        crc.update(&out[hashed..o]);
    }
    let total_out = o - base_off;
    let hist_len = total_out.min(WINDOW);
    if hist_len > 0 {
        prev.win[WINDOW - hist_len..WINDOW].copy_from_slice(&out[o - hist_len..o]);
    }
    prev.out_bytes = total_out;
    prev.end_bitpos = b.bitpos();
    prev.crc = crc.finalize();
    prev.hist_len = hist_len;
    Ok(())
}

/// Run or continue a `RingFreeTok` (`SF-TOK`) chunk: pure Huffman -> L1 slabs -> `TokenStream`.
pub fn run_chunk_ringfree(
    inp: &[u8],
    raw_end: usize,
    start_bp: u64,
    stop_bp: u64,
    slot: &mut W6Slot,
    is_continue: bool,
) -> Result<(), Err> {
    if is_continue {
        slot.active_tok.unfinalize_for_continue();
    }
    let mut b = Bits::at(inp, raw_end, start_bp)?;
    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        slot.blocks += 1;
        if btype == 0 {
            let src = read_stored(&mut b)?;
            slot.active_tok.lits.extend_from_slice(src);
            slot.active_tok.pending_lit_run += src.len() as u32;
            slot.active_tok.out_len += src.len();
            slot.active_tok.flush_pending_lits();
        } else {
            slot.tables.load_block(&mut b, btype, None)?;
            body_tokens_ringfree(&slot.tables, &mut b, &mut slot.active_tok)?;
        }
        if bfinal != 0 {
            slot.finished = true;
            break;
        }
    }
    slot.total_out = slot.active_tok.out_len;
    slot.end_bitpos = b.bitpos();
    Ok(())
}

/// Run or continue a `BridgePhi` chunk in `fresh` mode (`192 KiB` L2 `RingLinear`, zero `tail_buf` F9!).
pub fn run_chunk_bridge_fresh(
    inp: &[u8],
    raw_end: usize,
    start_bp: u64,
    stop_bp: u64,
    slot: &mut W6Slot,
    is_continue: bool,
) -> Result<(), Err> {
    if is_continue {
        slot.active_tok.unfinalize_for_continue();
    }
    let mut b = Bits::at(inp, raw_end, start_bp)?;
    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        slot.blocks += 1;
        if btype == 0 {
            let src = read_stored(&mut b)?;
            slot.ring.push_stored(src);
            slot.active_tok.lits.extend_from_slice(src);
            slot.active_tok.pending_lit_run += src.len() as u32;
            slot.active_tok.out_len += src.len();
            slot.active_tok.flush_pending_lits();
        } else {
            slot.tables.load_block(&mut b, btype, None)?;
            let ex = body_tokens_phase_a::<false>(
                &slot.tables,
                &mut b,
                &mut slot.active_tok,
                &mut slot.ring,
            )?;
            debug_assert!(matches!(ex, PhaseAExit::Eob));
        }
        if bfinal != 0 {
            slot.finished = true;
            break;
        }
    }
    slot.total_out = slot.ring.total_out;
    slot.end_bitpos = b.bitpos();
    Ok(())
}

/// Helper: seal the currently open Phase B slab (if non-empty) and acquire a fresh slab
/// seeded with its final `32 KiB` window. Optionally runs periodic re-compaction.
fn seal_and_rotate_palette_slab(
    slot: &mut W6Slot,
    slab_pool: &mut SlabPool,
    do_compact: bool,
) {
    let mut old = slot.active_slab.take().expect("active_slab in PhaseB");
    let win_start = old.len;
    let mut next = slab_pool.acquire();
    next.buf[..WINDOW].copy_from_slice(&old.buf[win_start..win_start + WINDOW]);

    if old.len > 0 {
        old.snapshot_palette(&slot.pal);
        slot.palette_bytes += old.len as u64;
        slot.segments.push(ChunkSegment::Slab(old));
    } else {
        slab_pool.release(old);
    }

    if do_compact {
        let (live, present) = scan_window_u8_live(&next.buf[..WINDOW], &slot.pal);
        if live == 0 {
            // Promoted to exact K == 0 concrete!
            slot.pal.reset();
            slot.tables.sync_pal_traps(None);
            slot.phase = BridgePhase::PhaseCConcrete;
            slot.entered_concrete = true;
            slot.concrete_crc = crc32fast::Hasher::new();
            slot.concrete_hashed = 0;
        } else if compact_palette_dead(&mut slot.pal, &present) {
            slot.tables.sync_pal_traps(Some(&slot.pal.is_pal));
        }
    }
    slot.active_slab = Some(next);
}

/// Helper: seal the currently open Phase C (`k == 0`) slab and rotate to a fresh one.
fn seal_and_rotate_concrete_slab(slot: &mut W6Slot, slab_pool: &mut SlabPool) {
    let mut old = slot.active_slab.take().expect("active_slab in PhaseC");
    if slot.concrete_hashed < old.len {
        let h0 = WINDOW + slot.concrete_hashed;
        let h1 = WINDOW + old.len;
        slot.concrete_crc.update(&old.buf[h0..h1]);
        slot.concrete_hashed = old.len;
    }
    let win_start = old.len;
    let mut next = slab_pool.acquire();
    next.buf[..WINDOW].copy_from_slice(&old.buf[win_start..win_start + WINDOW]);

    if old.len > 0 {
        old.k = 0;
        old.concrete_crc = slot.concrete_crc.clone().finalize();
        slot.concrete_bytes += old.len as u64;
        slot.segments.push(ChunkSegment::Slab(old));
    } else {
        slab_pool.release(old);
    }
    slot.concrete_crc = crc32fast::Hasher::new();
    slot.concrete_hashed = 0;
    slot.active_slab = Some(next);
}

/// 4-tier hardened collision handler (`dead-all -> K=0`, `dead-b -> zero-copy reclaim`,
/// `live-b -> seal slab + 32 KiB remap` with `MAX_COLLISIONS=4` & `REMAP_COOLDOWN=32K`,
/// else monotonic bailout `MAX_BAILOUTS=1` back to Phase A `RingLinear`).
/// Writes the colliding concrete literal `sym` after resolving the collision.
#[inline(never)]
fn handle_palette_collision_byte(
    slot: &mut W6Slot,
    slab_pool: &mut SlabPool,
    sym: u8,
) {
    let slab = slot.active_slab.as_ref().expect("active_slab in PhaseB");
    let win_start = slab.len;
    let (live, present) = scan_window_u8_live(&slab.buf[win_start..win_start + WINDOW], &slot.pal);

    // Tier 1: all markers died -> promote to Phase C (`K == 0`)!
    if live == 0 {
        seal_and_rotate_palette_slab(slot, slab_pool, false);
        slot.pal.reset();
        slot.tables.sync_pal_traps(None);
        slot.phase = BridgePhase::PhaseCConcrete;
        slot.entered_concrete = true;
        slot.concrete_crc = crc32fast::Hasher::new();
        slot.concrete_hashed = 0;
        let s = slot.active_slab.as_mut().unwrap();
        s.buf[WINDOW + s.len] = sym;
        s.len += 1;
        slot.total_out += 1;
        return;
    }

    // Tier 2: `sym` itself is dead in the 32 KiB window -> seal slab immutably, reclaim `sym`!
    if !present[sym as usize] {
        seal_and_rotate_palette_slab(slot, slab_pool, false);
        slot.pal.remove_dead_code(sym);
        slot.tables.sync_pal_traps(Some(&slot.pal.is_pal));
        let s = slot.active_slab.as_mut().unwrap();
        s.buf[WINDOW + s.len] = sym;
        s.len += 1;
        slot.total_out += 1;
        return;
    }

    // Tier 3: `sym` is live -> remap `sym -> q` on a fresh sealed slab if under collision & thrash caps!
    let cooled = slot.remaps == 0 || slot.total_out.saturating_sub(slot.last_remap_out) >= REMAP_COOLDOWN;
    if slot.collisions < MAX_COLLISIONS && cooled {
        if let Some(q) = find_free_remap_byte(
            &slot.pal,
            &present,
            &slot.tables.blk_used,
            slot.tables.is_fixed,
            sym,
        ) {
            slot.collisions += 1;
            slot.remaps += 1;
            slot.last_remap_out = slot.total_out;
            seal_and_rotate_palette_slab(slot, slab_pool, false);
            let s = slot.active_slab.as_mut().unwrap();
            remap_window_single_byte(&mut s.buf[..WINDOW], sym, q);
            slot.pal.remap_code(sym, q);
            slot.tables.sync_pal_traps(Some(&slot.pal.is_pal));
            s.buf[WINDOW + s.len] = sym;
            s.len += 1;
            slot.total_out += 1;
            return;
        }
    }

    // Tier 4: Monotonic bailout back to Phase A (`RingLinear192K`), never re-entering K>0 palette!
    slot.bailouts += 1;
    let mut old = slot.active_slab.take().expect("active_slab in PhaseB");
    let win_start = old.len;
    slot.ring
        .seed_from_palette_u8(&old.buf[win_start..win_start + WINDOW], &slot.pal, slot.total_out);
    if old.len > 0 {
        old.snapshot_palette(&slot.pal);
        slot.palette_bytes += old.len as u64;
        slot.segments.push(ChunkSegment::Slab(old));
    } else {
        slab_pool.release(old);
    }
    slot.pal.reset();
    slot.tables.sync_pal_traps(None);
    slot.phase = BridgePhase::PhaseATokens;
    slot.active_tok.clear();
    // Emit the colliding literal `sym` into the fresh Phase A segment!
    slot.ring.buf[slot.ring.o] = sym as u16;
    slot.ring.o += 1;
    slot.ring.total_out += 1;
    slot.active_tok.lits.push(sym);
    slot.active_tok.pending_lit_run += 1;
    slot.active_tok.out_len += 1;
    slot.total_out += 1;
}

/// Transition from Phase A (`RingLinear192K`) at a `64 KiB` milestone into Phase C (`K == 0`)
/// or Phase B (`1 <= K <= 128` Palette-Direct), if the window qualifies.
fn try_transition_from_phase_a(
    slot: &mut W6Slot,
    slab_pool: &mut SlabPool,
    rem_in_bytes: usize,
    enable_palette: bool,
) {
    let allow_pal = enable_palette
        && slot.bailouts < MAX_BAILOUTS
        && rem_in_bytes >= MIN_REM_IN_FOR_PALETTE;
    let res = {
        let win = &slot.ring.buf[slot.ring.o - WINDOW..slot.ring.o];
        census_window_u16(
            win,
            &slot.tables.blk_used,
            slot.tables.blk_free_count,
            slot.tables.is_fixed,
            allow_pal,
        )
    };
    match res {
        CensusResult::Concrete => {
            slot.flush_active_tok_segment();
            let mut slab = slab_pool.acquire();
            let win = &slot.ring.buf[slot.ring.o - WINDOW..slot.ring.o];
            for (d, &s) in slab.buf[..WINDOW].iter_mut().zip(win.iter()) {
                *d = s as u8;
            }
            slot.pal.reset();
            slot.tables.sync_pal_traps(None);
            slot.phase = BridgePhase::PhaseCConcrete;
            slot.entered_concrete = true;
            slot.concrete_crc = crc32fast::Hasher::new();
            slot.concrete_hashed = 0;
            slot.active_slab = Some(slab);
        }
        CensusResult::Collapse {
            k,
            codes,
            win_slots,
        } => {
            slot.flush_active_tok_segment();
            slot.pal.install(k, &codes[..k], &win_slots[..k]);
            let mut slab = slab_pool.acquire();
            let win = &slot.ring.buf[slot.ring.o - WINDOW..slot.ring.o];
            translate_window_u16_to_u8(win, &slot.pal, &mut slab.buf[..WINDOW]);
            slot.tables.sync_pal_traps(Some(&slot.pal.is_pal));
            slot.phase = BridgePhase::PhaseBPalette;
            slot.entered_palette = true;
            slot.active_slab = Some(slab);
        }
        CensusResult::TooMany => {
            // Only rewind `RingLinear` when reaching `RING_192K_REWIND_AT` (163 KiB stride,
            // 2.5x fewer memmoves!), while still probing `census_window_u16` every 64 KiB!
            let o = slot.ring.o;
            if o >= RING_192K_REWIND_AT {
                slot.ring.buf.copy_within(o - WINDOW..o, 0);
                slot.ring.o = WINDOW;
                slot.ring.next_milestone = WINDOW + RING_MILESTONE_STEP;
            } else {
                slot.ring.next_milestone = (o + RING_MILESTONE_STEP).min(RING_192K_REWIND_AT);
            }
        }
    }
}

/// **Survivor #1 (`Hardened Palette-Direct`)**: Run or continue a `BridgePhi` chunk in `stream`
/// mode through Phase A (`RingLinear`) -> Phase B (`PALETTE-SLAB` + `clean_slice` + `PAL_COLL`)
/// -> Phase C (`K == 0` concrete `clean_slice` + inline CRC), with full `ContinueFront` FP safety!
pub fn run_chunk_bridge_palette(
    inp: &[u8],
    raw_end: usize,
    start_bp: u64,
    stop_bp: u64,
    slot: &mut W6Slot,
    slab_pool: &mut SlabPool,
    enable_palette: bool,
    is_continue: bool,
) -> Result<(), Err> {
    if is_continue && slot.phase == BridgePhase::PhaseATokens {
        slot.active_tok.unfinalize_for_continue();
    }
    let mut b = Bits::at(inp, raw_end, start_bp)?;
    let stop_byte = if stop_bp == u64::MAX {
        raw_end
    } else {
        ((stop_bp + 7) / 8) as usize
    };

    loop {
        let bp = b.bitpos();
        if bp >= stop_bp {
            break;
        }
        let bfinal = b.take(1)?;
        let btype = b.take(2)?;
        slot.blocks += 1;

        if btype == 0 {
            let src = read_stored(&mut b)?;
            match slot.phase {
                BridgePhase::PhaseATokens => {
                    if src.len() >= WINDOW && slot.total_out + src.len() >= WINDOW {
                        // Stored block >= 32 KiB guarantees instant K == 0 extinction!
                        slot.ring.push_stored(src);
                        slot.active_tok.lits.extend_from_slice(src);
                        slot.active_tok.pending_lit_run += src.len() as u32;
                        slot.active_tok.out_len += src.len();
                        slot.active_tok.flush_pending_lits();
                        slot.total_out = slot.ring.total_out;
                        slot.flush_active_tok_segment();
                        let mut slab = slab_pool.acquire();
                        slab.buf[..WINDOW].copy_from_slice(&src[src.len() - WINDOW..]);
                        slot.pal.reset();
                        slot.phase = BridgePhase::PhaseCConcrete;
                        slot.entered_concrete = true;
                        slot.concrete_crc = crc32fast::Hasher::new();
                        slot.concrete_hashed = 0;
                        slot.active_slab = Some(slab);
                    } else {
                        slot.ring.push_stored(src);
                        slot.active_tok.lits.extend_from_slice(src);
                        slot.active_tok.pending_lit_run += src.len() as u32;
                        slot.active_tok.out_len += src.len();
                        slot.active_tok.flush_pending_lits();
                        slot.total_out = slot.ring.total_out;
                    }
                }
                BridgePhase::PhaseBPalette => {
                    if src.len() >= WINDOW {
                        // Stored block >= 32 KiB overwrites the whole 32 KiB window -> instant K == 0!
                        seal_and_rotate_palette_slab(slot, slab_pool, false);
                        slot.pal.reset();
                        slot.phase = BridgePhase::PhaseCConcrete;
                        slot.entered_concrete = true;
                        slot.concrete_crc = crc32fast::Hasher::new();
                        slot.concrete_hashed = 0;
                        append_stored_concrete(slot, slab_pool, src);
                    } else {
                        // Check stored bytes against active palette (Adv 1 Test 3c guard!)
                        let mut rem = src;
                        while !rem.is_empty() {
                            match slot.phase {
                                BridgePhase::PhaseBPalette => {
                                    if let Some(ci) = slot.pal.find_first_collision(rem) {
                                        if ci > 0 {
                                            append_stored_palette_clean(slot, slab_pool, &rem[..ci]);
                                        }
                                        handle_palette_collision_byte(slot, slab_pool, rem[ci]);
                                        rem = &rem[ci + 1..];
                                    } else {
                                        append_stored_palette_clean(slot, slab_pool, rem);
                                        break;
                                    }
                                }
                                BridgePhase::PhaseCConcrete => {
                                    append_stored_concrete(slot, slab_pool, rem);
                                    break;
                                }
                                BridgePhase::PhaseATokens => {
                                    slot.ring.push_stored(rem);
                                    slot.active_tok.lits.extend_from_slice(rem);
                                    slot.active_tok.pending_lit_run += rem.len() as u32;
                                    slot.active_tok.out_len += rem.len();
                                    slot.active_tok.flush_pending_lits();
                                    slot.total_out = slot.ring.total_out;
                                    break;
                                }
                            }
                        }
                    }
                }
                BridgePhase::PhaseCConcrete => {
                    append_stored_concrete(slot, slab_pool, src);
                }
            }
        } else {
            // Load fixed (1) or dynamic (2) block tables with active palette mask (if Phase B).
            let pal_mask = if slot.phase == BridgePhase::PhaseBPalette {
                Some(&slot.pal.is_pal)
            } else {
                None
            };
            slot.tables.load_block(&mut b, btype, pal_mask)?;

            // Decode this block across any mid-block phase transitions!
            loop {
                match slot.phase {
                    BridgePhase::PhaseATokens => {
                        match body_tokens_phase_a::<true>(
                            &slot.tables,
                            &mut b,
                            &mut slot.active_tok,
                            &mut slot.ring,
                        )? {
                            PhaseAExit::Eob => {
                                slot.total_out = slot.ring.total_out;
                                break;
                            }
                            PhaseAExit::Milestone => {
                                slot.total_out = slot.ring.total_out;
                                let rem_in = stop_byte.saturating_sub(b.pos);
                                try_transition_from_phase_a(slot, slab_pool, rem_in, enable_palette);
                            }
                        }
                    }
                    BridgePhase::PhaseBPalette => {
                        let (new_len, ex) = {
                            let slab = slot.active_slab.as_mut().unwrap();
                            let start_o = WINDOW + slab.len;
                            // If first slab entered with K > 16, compact early at 128 KiB so
                            // subsequent megabytes drop into AVX2 `arb_cmp::<8/16>` whenever K decays!
                            let slice_end = if slot.palette_bytes == 0 && slot.pal.k > 16 {
                                (WINDOW + 131_072 + LIN_OUT_MARGIN).min(slab.buf.len())
                            } else {
                                slab.buf.len()
                            };
                            let (end_o, ex) = body_clean_slice::<true>(
                                &slot.tables,
                                &mut b,
                                &mut slab.buf[..slice_end],
                                start_o,
                                0,
                            )?;
                            (end_o - WINDOW, ex)
                        };
                        let added = new_len - slot.active_slab.as_ref().unwrap().len;
                        slot.active_slab.as_mut().unwrap().len = new_len;
                        slot.total_out += added;
                        match ex {
                            BodyExit::Eob => break,
                            BodyExit::SlabFull => {
                                // Seal slab & run periodic compaction!
                                seal_and_rotate_palette_slab(slot, slab_pool, true);
                            }
                            BodyExit::PalColl(sym) => {
                                handle_palette_collision_byte(slot, slab_pool, sym);
                            }
                        }
                    }
                    BridgePhase::PhaseCConcrete => {
                        let (new_len, ex) = {
                            let slab = slot.active_slab.as_mut().unwrap();
                            let start_o = WINDOW + slab.len;
                            let (end_o, ex) = body_clean_slice::<false>(
                                &slot.tables,
                                &mut b,
                                &mut slab.buf[..],
                                start_o,
                                0,
                            )?;
                            (end_o - WINDOW, ex)
                        };
                        let slab = slot.active_slab.as_mut().unwrap();
                        let added = new_len - slab.len;
                        slab.len = new_len;
                        slot.total_out += added;
                        if slab.len - slot.concrete_hashed >= STRIPE_64K {
                            let h0 = WINDOW + slot.concrete_hashed;
                            let h1 = WINDOW + slab.len;
                            slot.concrete_crc.update(&slab.buf[h0..h1]);
                            slot.concrete_hashed = slab.len;
                        }
                        match ex {
                            BodyExit::Eob => break,
                            BodyExit::SlabFull => {
                                seal_and_rotate_concrete_slab(slot, slab_pool);
                            }
                            BodyExit::PalColl(_) => unreachable!(),
                        }
                    }
                }
            }
        }

        if bfinal != 0 {
            slot.finished = true;
            break;
        }
    }

    slot.end_bitpos = b.bitpos();
    Ok(())
}

fn append_stored_palette_clean(slot: &mut W6Slot, slab_pool: &mut SlabPool, mut rem: &[u8]) {
    while !rem.is_empty() {
        let space = {
            let s = slot.active_slab.as_ref().unwrap();
            SLAB_PAYLOAD.saturating_sub(s.len)
        };
        if space == 0 {
            seal_and_rotate_palette_slab(slot, slab_pool, true);
            if slot.phase == BridgePhase::PhaseCConcrete {
                append_stored_concrete(slot, slab_pool, rem);
                return;
            }
            continue;
        }
        let n = rem.len().min(space);
        let s = slot.active_slab.as_mut().unwrap();
        let off = WINDOW + s.len;
        s.buf[off..off + n].copy_from_slice(&rem[..n]);
        s.len += n;
        slot.total_out += n;
        rem = &rem[n..];
    }
}

fn append_stored_concrete(slot: &mut W6Slot, slab_pool: &mut SlabPool, mut rem: &[u8]) {
    while !rem.is_empty() {
        let space = {
            let s = slot.active_slab.as_ref().unwrap();
            SLAB_PAYLOAD.saturating_sub(s.len)
        };
        if space == 0 {
            seal_and_rotate_concrete_slab(slot, slab_pool);
            continue;
        }
        let n = rem.len().min(space);
        let s = slot.active_slab.as_mut().unwrap();
        let off = WINDOW + s.len;
        s.buf[off..off + n].copy_from_slice(&rem[..n]);
        s.len += n;
        slot.total_out += n;
        if s.len - slot.concrete_hashed >= STRIPE_64K {
            let h0 = WINDOW + slot.concrete_hashed;
            let h1 = WINDOW + s.len;
            slot.concrete_crc.update(&s.buf[h0..h1]);
            slot.concrete_hashed = s.len;
        }
        rem = &rem[n..];
    }
}

// =========================================================================
// Pass 2: Window Composition (`resolve_phi_valid`) & Fast Token Replay
// =========================================================================

/// Resolve symbolic `u16` `Φ_k` against concrete `prev_win` with non-panicking `.bot` check.
/// Returns `Ok(new_hist_len)` or `Err("distance too far back")` if any live slot in `Φ_k`
/// references an absent short-history position (`slot < WINDOW - hist_len`, Adv 1 Test 7d!).
#[inline(never)]
pub fn resolve_phi_checked(
    phi: &[u16; WINDOW],
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    chunk_len: usize,
    out_win: &mut [u8; WINDOW],
) -> Result<usize, Err> {
    let new_hist = (hist_len + chunk_len).min(WINDOW);
    let start = WINDOW - new_hist;
    let min_valid_slot = (WINDOW - hist_len.min(WINDOW)) as u16;
    for i in start..WINDOW {
        let v = phi[i];
        if v & SYM_BASE == 0 {
            out_win[i] = v as u8;
        } else {
            let slot = v & 0x7FFF;
            if slot < min_valid_slot {
                return Err("distance too far back");
            }
            out_win[i] = prev_win[slot as usize];
        }
    }
    Ok(new_hist)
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
        copy_match_u8_base(out, o, len, dist);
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

/// Fast Pass-2 token replay into `out[..tok.out_len]` (requires `out.len() >= tok.out_len`
/// and `tok.finalized == true` with 8-byte zero-padded `lits`).
/// Computes stripe-fused CRC-32 (`64 KiB` stripes) and strictly enforces `dist <= o + hist_len`.
#[inline(never)]
pub fn replay_tokens_crc(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    debug_assert!(tok.finalized);
    let expected = tok.out_len;
    if expected == 0 {
        return Ok(0);
    }
    if out.len() < expected {
        return Err("replay buffer too small");
    }
    let lits = &tok.lits[..];
    let lits_len = tok.lits_len;
    let mut lp = 0usize;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut crc = crc32fast::Hasher::new();

    // Fast BCE loop when `out` has `LIN_OUT_MARGIN` headroom and `o >= WINDOW`
    let fast_o_end = out.len().saturating_sub(LIN_OUT_MARGIN);

    for &cmd in &tok.cmds {
        let tag = cmd >> 23;
        if tag == (LIT_ONLY_TAG >> 23) {
            let lr = (cmd & MAX_LIT_ONLY) as usize;
            if lp + lr > lits_len || o + lr > expected {
                return Err("token stream corrupt");
            }
            out[o..o + lr].copy_from_slice(&lits[lp..lp + lr]);
            lp += lr;
            o += lr;
        } else {
            let lr = tag as usize;
            let len = (((cmd >> 15) & 0xFF) as usize) + 3;
            let dist = ((cmd & 0x7FFF) as usize) + 1;
            if lr > 0 {
                if lp + lr > lits_len || o + lr > expected {
                    return Err("token stream corrupt");
                }
                if lr <= 8 && o + 8 <= out.len() {
                    let w: [u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                    out[o..o + 8].copy_from_slice(&w);
                } else {
                    out[o..o + lr].copy_from_slice(&lits[lp..lp + lr]);
                }
                lp += lr;
                o += lr;
            }
            if o + len > expected {
                return Err("token stream corrupt");
            }
            if dist <= o && o <= fast_o_end {
                if !match_copy_u8_l2(out, o, dist, len) {
                    copy_match_u8_base(out, o, len, dist);
                }
            } else {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
            }
            o += len;
        }
        if o - hashed >= STRIPE_64K {
            crc.update(&out[hashed..o]);
            hashed = o;
        }
    }
    if o != expected || lp != lits_len {
        return Err("token length mismatch");
    }
    if o > hashed {
        crc.update(&out[hashed..o]);
    }
    Ok(crc.finalize())
}
