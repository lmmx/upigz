//! Hardened In-Band Byte-Palette (`PALETTE-SLAB`) representation, window census,
//! collision handling, periodic compaction, and strictly single-pass `16 KiB` L1-hot
//! AVX2/LUT Pass-2 resolvers + fused CRC-32 (`#![forbid(unsafe_code)]`).
//!
//! Enforces every mandatory guard from Adversarial Reviews 1–3:
//! - Strictly single-pass Pass-2 resolvers (immune to `H[w_r] ∈ P` aliasing, Adv 1 Test 1).
//! - Arbitrary-code AVX2 `arb_cmp::<4/8/16>` padded with `(codes[0], vals[0])` and exact
//!   remainder loop (Adv 1 Tests 2a–2c, Adv 3 UTF-8 `42-free` support).
//! - Un-unrolled `lut256_u1` (`2.22 Ir/B` vs `3.19 Ir/B` unrolled).
//! - Non-panicking `Result<(), Err>` validation for `.bot` short-history references (Adv 1 Test 7d).
//! - Immutable recycled `512 KiB` slabs (`calloc`-allocated once, zero `memset` on reuse).
//! - Monotonic `MAX_COLLISIONS = 4`, `REMAP_COOLDOWN = 32768`, `MAX_BAILOUTS = 1` storm guard.

use crate::base::Err;
use std::io::Write;

pub const WINDOW: usize = 32_768;
pub const SYM_BASE: u16 = 0x8000;
pub const LIN_OUT_MARGIN: usize = 322;
/// Payload capacity per immutable recycled slab: 480 KiB (+ 32 KiB window + margin ≈ 512.3 KiB).
pub const SLAB_PAYLOAD: usize = 491_520;
pub const SLAB_ALLOC: usize = WINDOW + SLAB_PAYLOAD + LIN_OUT_MARGIN;
pub const STRIPE_16K: usize = 16_384;

pub const MAX_PALETTE_K: usize = 128;
pub const PALETTE_FREE_HEADROOM: usize = 16;
pub const MAX_COLLISIONS: u32 = 4;
pub const MAX_BAILOUTS: u32 = 1;
pub const REMAP_COOLDOWN: usize = WINDOW;

/// Active mutable palette state during Pass-1 Phase B decoding.
#[derive(Clone)]
pub struct PaletteMap {
    pub k: usize,
    pub codes: [u8; MAX_PALETTE_K],
    pub win_slots: [u16; MAX_PALETTE_K],
    pub is_pal: [bool; 256],
    /// Maps active palette byte `c -> SYM_BASE | w`; concrete bytes map to `c as u16`.
    pub byte_to_sym: [u16; 256],
}

impl Default for PaletteMap {
    fn default() -> Self {
        let mut byte_to_sym = [0u16; 256];
        for i in 0..256 {
            byte_to_sym[i] = i as u16;
        }
        Self {
            k: 0,
            codes: [0u8; MAX_PALETTE_K],
            win_slots: [0u16; MAX_PALETTE_K],
            is_pal: [false; 256],
            byte_to_sym,
        }
    }
}

impl PaletteMap {
    #[inline]
    pub fn reset(&mut self) {
        for i in 0..self.k {
            let c = self.codes[i] as usize;
            self.is_pal[c] = false;
            self.byte_to_sym[c] = c as u16;
        }
        self.k = 0;
    }

    /// Install a freshly built palette mapping `codes[0..k] <-> win_slots[0..k]`.
    pub fn install(&mut self, k: usize, codes: &[u8], win_slots: &[u16]) {
        self.reset();
        debug_assert!(k <= MAX_PALETTE_K);
        self.k = k;
        for i in 0..k {
            let c = codes[i];
            let w = win_slots[i];
            self.codes[i] = c;
            self.win_slots[i] = w;
            self.is_pal[c as usize] = true;
            self.byte_to_sym[c as usize] = SYM_BASE | w;
        }
    }

    /// Remove a dead palette byte `b` (proven absent from the current 32 KiB window).
    pub fn remove_dead_code(&mut self, b: u8) {
        if !self.is_pal[b as usize] {
            return;
        }
        self.is_pal[b as usize] = false;
        self.byte_to_sym[b as usize] = b as u16;
        for i in 0..self.k {
            if self.codes[i] == b {
                self.k -= 1;
                if i < self.k {
                    self.codes[i] = self.codes[self.k];
                    self.win_slots[i] = self.win_slots[self.k];
                }
                break;
            }
        }
    }

    /// Remap live palette byte `old_b -> new_q` in place in the palette metadata.
    pub fn remap_code(&mut self, old_b: u8, new_q: u8) {
        debug_assert!(self.is_pal[old_b as usize]);
        debug_assert!(!self.is_pal[new_q as usize]);
        let sym = self.byte_to_sym[old_b as usize];
        self.is_pal[old_b as usize] = false;
        self.byte_to_sym[old_b as usize] = old_b as u16;
        self.is_pal[new_q as usize] = true;
        self.byte_to_sym[new_q as usize] = sym;
        for i in 0..self.k {
            if self.codes[i] == old_b {
                self.codes[i] = new_q;
                break;
            }
        }
    }

    /// Extract exact `u16` `WindowMap` `Φ_k` from a `32 KiB` palette-encoded `u8` window.
    #[inline(never)]
    pub fn extract_phi_u8(&self, win_u8: &[u8], phi: &mut [u16; WINDOW]) {
        debug_assert_eq!(win_u8.len(), WINDOW);
        let map = &self.byte_to_sym;
        for (dst, &b) in phi.iter_mut().zip(win_u8.iter()) {
            *dst = map[b as usize];
        }
    }

    /// Check if any byte in `src` collides with an active palette code.
    #[inline]
    pub fn find_first_collision(&self, src: &[u8]) -> Option<usize> {
        if self.k == 0 {
            return None;
        }
        let is_pal = &self.is_pal;
        for (idx, &b) in src.iter().enumerate() {
            if is_pal[b as usize] {
                return Some(idx);
            }
        }
        None
    }
}

/// Immutable sealed `512 KiB` palette slab (or concrete `k == 0` slab).
/// Recycled via `SlabPool` with ZERO `memset` / `.clear()` zeroing.
pub struct PaletteSlab {
    /// Fixed allocation of `SLAB_ALLOC` bytes (`calloc`-allocated once).
    /// `[0..WINDOW]` = incoming 32 KiB window; `[WINDOW..WINDOW + len]` = payload.
    pub buf: Vec<u8>,
    pub len: usize,
    pub k: usize,
    pub codes: [u8; MAX_PALETTE_K],
    pub win_slots: [u16; MAX_PALETTE_K],
    /// Precomputed CRC-32 over payload when `k == 0` (Phase C concrete); `0` when `k > 0`.
    pub concrete_crc: u32,
}

impl PaletteSlab {
    pub fn new_calloc() -> Self {
        // `vec![0u8; SLAB_ALLOC]` routes to OS `calloc` (zero-page CoW, 0 user `memset`!).
        Self {
            buf: vec![0u8; SLAB_ALLOC],
            len: 0,
            k: 0,
            codes: [0u8; MAX_PALETTE_K],
            win_slots: [0u16; MAX_PALETTE_K],
            concrete_crc: 0,
        }
    }

    #[inline(always)]
    pub fn payload(&self) -> &[u8] {
        &self.buf[WINDOW..WINDOW + self.len]
    }

    #[inline(always)]
    pub fn payload_mut(&mut self) -> &mut [u8] {
        let end = WINDOW + self.len;
        &mut self.buf[WINDOW..end]
    }

    #[inline(always)]
    pub fn snapshot_palette(&mut self, pal: &PaletteMap) {
        self.k = pal.k;
        if pal.k > 0 {
            self.codes[..pal.k].copy_from_slice(&pal.codes[..pal.k]);
            self.win_slots[..pal.k].copy_from_slice(&pal.win_slots[..pal.k]);
        }
    }
}

/// Reusable pool of `512 KiB` slabs (`calloc` on cold creation, zero `memset` on reuse).
#[derive(Default)]
pub struct SlabPool {
    free: Vec<PaletteSlab>,
}

impl SlabPool {
    #[inline]
    pub fn acquire(&mut self) -> PaletteSlab {
        if let Some(mut s) = self.free.pop() {
            s.len = 0;
            s.k = 0;
            s.concrete_crc = 0;
            s
        } else {
            PaletteSlab::new_calloc()
        }
    }

    #[inline]
    pub fn release(&mut self, mut s: PaletteSlab) {
        s.len = 0;
        s.k = 0;
        s.concrete_crc = 0;
        if self.free.len() < 128 {
            self.free.push(s);
        }
    }

    #[inline]
    pub fn release_all(&mut self, slabs: &mut Vec<PaletteSlab>) {
        while let Some(s) = slabs.pop() {
            self.release(s);
        }
    }

    #[inline]
    pub fn pop_existing(&mut self) -> Option<PaletteSlab> {
        self.free.pop().map(|mut s| {
            s.len = 0;
            s.k = 0;
            s.concrete_crc = 0;
            s
        })
    }

    #[inline]
    pub fn drain_into(&mut self, dst: &mut SlabPool) {
        while let Some(s) = self.free.pop() {
            dst.release(s);
        }
    }

    #[inline]
    pub fn take_up_to(&mut self, dst: &mut SlabPool, max_n: usize) {
        for _ in 0..max_n {
            if let Some(s) = self.free.pop() {
                dst.release(s);
            } else {
                break;
            }
        }
    }
}

/// Early-exit vectorized bitwise-OR concreteness check over a `32 KiB` `u16` window.
/// Returns `true` iff every slot `< SYM_BASE` (`K == 0`, exact marker extinction).
#[inline(never)]
pub fn window_is_concrete_early_exit(win: &[u16]) -> bool {
    debug_assert_eq!(win.len(), WINDOW);
    const CHUNK: usize = 64;
    let mut chunks = win.chunks_exact(CHUNK);
    for ch in &mut chunks {
        let mut acc = [0u16; 16];
        for lane in 0..16 {
            acc[lane] = ch[lane] | ch[lane + 16] | ch[lane + 32] | ch[lane + 48];
        }
        let mut or_all = 0u16;
        for lane in 0..16 {
            or_all |= acc[lane];
        }
        if or_all & SYM_BASE != 0 {
            return false;
        }
    }
    let mut rem = 0u16;
    for &x in chunks.remainder() {
        rem |= x;
    }
    rem & SYM_BASE == 0
}

pub enum CensusResult {
    /// `K == 0`: exact marker extinction (promote straight to Phase C concrete `u8`!).
    Concrete,
    /// `1 <= K <= min(128, free - headroom)`: ready to enter Phase B `Palette-Direct`!
    Collapse {
        k: usize,
        codes: [u8; MAX_PALETTE_K],
        win_slots: [u16; MAX_PALETTE_K],
    },
    /// Too many surviving markers or insufficient free bytes; stay in Phase A.
    TooMany,
}

/// Pick `k` unused `u8` codes from `!used[256]`, preferring contiguous `[0x80..0xFF]` first,
/// then valid UTF-8 forbidden bytes (`0xC0, 0xC1, 0xF5..0xFF`), then remaining unused bytes.
fn select_free_codes(used: &[bool; 256], k: usize, out_codes: &mut [u8; MAX_PALETTE_K]) -> bool {
    let mut n = 0usize;
    // Pass 1: high bytes 0x80..=0xFF (contiguous on ASCII/JSON/source!)
    for b in 128..256 {
        if !used[b] {
            out_codes[n] = b as u8;
            n += 1;
            if n == k {
                return true;
            }
        }
    }
    // Pass 2: low control/unused bytes 0x00..=0x7F
    for b in 0..128 {
        if !used[b] {
            out_codes[n] = b as u8;
            n += 1;
            if n == k {
                return true;
            }
        }
    }
    false
}

/// Fast L1-resident (`4 KiB` bitset) active-domain census over a `32 KiB` `u16` window.
/// Always checks `K == 0` extinction first; gates `K > 0` census on `allow_palette` and
/// `blk_free_count > PALETTE_FREE_HEADROOM` (or `is_fixed`, since fixed blocks have
/// `PAL_COLL` trapping!).
#[inline(never)]
pub fn census_window_u16(
    win: &[u16],
    blk_used: &[bool; 256],
    blk_free_count: usize,
    is_fixed: bool,
    allow_palette: bool,
) -> CensusResult {
    debug_assert_eq!(win.len(), WINDOW);
    if window_is_concrete_early_exit(win) {
        return CensusResult::Concrete;
    }
    if !allow_palette {
        return CensusResult::TooMany;
    }
    // For dynamic blocks with dense 256-byte alphabet (`blk_free_count <= HEADROOM`),
    // skip the 4 KiB bitset scan in O(1) (zero overhead on binary/ELF!).
    // Note: for fixed blocks (`is_fixed == true`), `blk_used` is all-true only because
    // the static Huffman tree codes all 256 symbols; actual window bytes may be pure ASCII!
    if !is_fixed && blk_free_count <= PALETTE_FREE_HEADROOM {
        return CensusResult::TooMany;
    }

    let mut seen_marker = [0u64; 512]; // 4 KiB L1-resident bitset for 32,768 slots
    let mut win_slots = [0u16; MAX_PALETTE_K];
    let mut k = 0usize;
    let mut used = if is_fixed { [false; 256] } else { *blk_used };

    for &v in win {
        if v & SYM_BASE != 0 {
            let slot = (v & 0x7FFF) as usize;
            let word = slot >> 6;
            let bit = 1u64 << (slot & 63);
            if seen_marker[word] & bit == 0 {
                if k >= MAX_PALETTE_K {
                    return CensusResult::TooMany;
                }
                seen_marker[word] |= bit;
                win_slots[k] = slot as u16;
                k += 1;
            }
        } else {
            used[v as usize] = true;
        }
    }
    if k == 0 {
        return CensusResult::Concrete;
    }
    let free = used.iter().filter(|&&u| !u).count();
    if free < k + PALETTE_FREE_HEADROOM {
        return CensusResult::TooMany;
    }
    let mut codes = [0u8; MAX_PALETTE_K];
    if !select_free_codes(&used, k, &mut codes) {
        return CensusResult::TooMany;
    }
    CensusResult::Collapse {
        k,
        codes,
        win_slots,
    }
}

/// Translate a `32 KiB` `u16` window into a `32 KiB` `u8` window using `pal`.
#[inline(never)]
pub fn translate_window_u16_to_u8(win_u16: &[u16], pal: &PaletteMap, dst_u8: &mut [u8]) {
    debug_assert_eq!(win_u16.len(), WINDOW);
    debug_assert_eq!(dst_u8.len(), WINDOW);
    if pal.k == 0 {
        for (d, &s) in dst_u8.iter_mut().zip(win_u16.iter()) {
            *d = s as u8;
        }
        return;
    }
    // Build compact reverse lookup on stack? 32 KiB `u8` array is 32 KiB (L1-resident!).
    let mut slot_to_code = [0u8; WINDOW];
    for i in 0..pal.k {
        slot_to_code[pal.win_slots[i] as usize] = pal.codes[i];
    }
    for (d, &s) in dst_u8.iter_mut().zip(win_u16.iter()) {
        *d = if s & SYM_BASE == 0 {
            s as u8
        } else {
            slot_to_code[(s & 0x7FFF) as usize]
        };
    }
}

/// Scan a `32 KiB` palette-encoded `u8` window for live palette codes and concrete bytes.
/// Returns `(live_count, byte_present[256])`.
#[inline(never)]
pub fn scan_window_u8_live(win_u8: &[u8], pal: &PaletteMap) -> (usize, [bool; 256]) {
    debug_assert_eq!(win_u8.len(), WINDOW);
    let mut present = [false; 256];
    for &b in win_u8 {
        present[b as usize] = true;
    }
    let mut live = 0usize;
    for i in 0..pal.k {
        if present[pal.codes[i] as usize] {
            live += 1;
        }
    }
    (live, present)
}

/// Remap a single byte `old_b -> new_q` across a `32 KiB` `u8` window (auto-vectorized AVX2 `vpcmpeqb+vpblendvb`, ~8K Ir).
#[inline(never)]
pub fn remap_window_single_byte(win_u8: &mut [u8], old_b: u8, new_q: u8) {
    debug_assert_eq!(win_u8.len(), WINDOW);
    for ch in win_u8.chunks_exact_mut(32) {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            if *x == old_b {
                *x = new_q;
            }
        }
    }
}

/// Compact `pal` by dropping dead palette codes absent from `present`, returning `true` if `k` changed.
pub fn compact_palette_dead(pal: &mut PaletteMap, present: &[bool; 256]) -> bool {
    let old_k = pal.k;
    let mut new_codes = [0u8; MAX_PALETTE_K];
    let mut new_slots = [0u16; MAX_PALETTE_K];
    let mut nk = 0usize;
    for i in 0..old_k {
        let c = pal.codes[i];
        if present[c as usize] {
            new_codes[nk] = c;
            new_slots[nk] = pal.win_slots[i];
            nk += 1;
        }
    }
    if nk < old_k {
        pal.install(nk, &new_codes[..nk], &new_slots[..nk]);
        true
    } else {
        false
    }
}

/// Find a free byte `q` unused in both the active palette AND `present` AND `blk_used` (if dynamic).
pub fn find_free_remap_byte(
    pal: &PaletteMap,
    present: &[bool; 256],
    blk_used: &[bool; 256],
    is_fixed: bool,
    avoid_b: u8,
) -> Option<u8> {
    for b in (128..256).chain(0..128) {
        let bu = b as u8;
        if bu == avoid_b || pal.is_pal[b] || present[b] {
            continue;
        }
        if !is_fixed && blk_used[b] {
            continue;
        }
        return Some(bu);
    }
    None
}

// =========================================================================
// Strictly Single-Pass Pass-2 Resolvers (16 KiB L1-Hot Stripes + Fused CRC)
// =========================================================================
//
// EVERY kernel compares against `orig = *x` (NEVER sequentially mutating `x`
// across multiple passes), making it 100% immune to `H[w_r] ∈ P` aliasing!
// Unused lanes `k..TIER` are padded with `(codes[0], vals[0])` so NO concrete
// byte can ever collide with a padding lane (Adv 1 Test 2c).

#[inline(never)]
pub fn arb_cmp_inplace<const TIER: usize>(buf: &mut [u8], codes: &[u8; TIER], vals: &[u8; TIER]) {
    let c = *codes;
    let v = *vals;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let orig = *x;
            let mut r = orig;
            for i in 0..TIER {
                if orig == c[i] {
                    r = v[i];
                }
            }
            *x = r;
        }
    }
    for x in chunks.into_remainder() {
        let orig = *x;
        let mut r = orig;
        for i in 0..TIER {
            if orig == c[i] {
                r = v[i];
            }
        }
        *x = r;
    }
}

#[inline(never)]
pub fn arb_cmp_to_dst<const TIER: usize>(
    src: &[u8],
    dst: &mut [u8],
    codes: &[u8; TIER],
    vals: &[u8; TIER],
) {
    debug_assert_eq!(src.len(), dst.len());
    let c = *codes;
    let v = *vals;
    let mut sc = src.chunks_exact(32);
    let mut dc = dst.chunks_exact_mut(32);
    for (s32, d32) in sc.by_ref().zip(dc.by_ref()) {
        let sa: &[u8; 32] = s32.try_into().unwrap();
        let da: &mut [u8; 32] = d32.try_into().unwrap();
        for lane in 0..32 {
            let orig = sa[lane];
            let mut r = orig;
            for i in 0..TIER {
                if orig == c[i] {
                    r = v[i];
                }
            }
            da[lane] = r;
        }
    }
    for (&orig, d) in sc.remainder().iter().zip(dc.into_remainder().iter_mut()) {
        let mut r = orig;
        for i in 0..TIER {
            if orig == c[i] {
                r = v[i];
            }
        }
        *d = r;
    }
}

/// Un-unrolled 256-byte LUT (Adv 1 & Adv 3 verified: LLVM emits optimal `movzbl+vpinsrb`
/// at `2.22 Ir/B` vs `3.19 Ir/B` for manually unrolled 8-way!).
#[inline(never)]
pub fn lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    for b in buf.iter_mut() {
        *b = lut[*b as usize];
    }
}

#[inline(never)]
pub fn lut256_to_dst(src: &[u8], dst: &mut [u8], lut: &[u8; 256]) {
    debug_assert_eq!(src.len(), dst.len());
    for (&s, d) in src.iter().zip(dst.iter_mut()) {
        *d = lut[s as usize];
    }
}

/// Validate `.bot` short-history safety (`win_slots[i] >= WINDOW - hist_len`, non-panicking!)
/// and resolve a slab in-place in `16 KiB` L1-hot stripes, returning its exact CRC-32.
pub fn resolve_slab_inplace_crc(
    slab: &mut PaletteSlab,
    prev_win: &[u8; WINDOW],
    hist_len: usize,
) -> Result<u32, Err> {
    let k = slab.k;
    if k == 0 {
        return Ok(slab.concrete_crc);
    }
    let min_valid_slot = (WINDOW - hist_len.min(WINDOW)) as u16;
    for i in 0..k {
        if slab.win_slots[i] < min_valid_slot {
            return Err("distance too far back");
        }
    }
    if slab.len == 0 {
        return Ok(0);
    }
    let mut h = crc32fast::Hasher::new();
    let codes_slice = slab.codes;
    let slots_slice = slab.win_slots;
    let payload = slab.payload_mut();
    if k <= 4 {
        let mut c = [codes_slice[0]; 4];
        let mut v = [prev_win[slots_slice[0] as usize]; 4];
        for i in 0..k {
            c[i] = codes_slice[i];
            v[i] = prev_win[slots_slice[i] as usize];
        }
        for st in payload.chunks_mut(STRIPE_16K) {
            arb_cmp_inplace::<4>(st, &c, &v);
            h.update(st);
        }
    } else if k <= 8 {
        let mut c = [codes_slice[0]; 8];
        let mut v = [prev_win[slots_slice[0] as usize]; 8];
        for i in 0..k {
            c[i] = codes_slice[i];
            v[i] = prev_win[slots_slice[i] as usize];
        }
        for st in payload.chunks_mut(STRIPE_16K) {
            arb_cmp_inplace::<8>(st, &c, &v);
            h.update(st);
        }
    } else if k <= 16 {
        let mut c = [codes_slice[0]; 16];
        let mut v = [prev_win[slots_slice[0] as usize]; 16];
        for i in 0..k {
            c[i] = codes_slice[i];
            v[i] = prev_win[slots_slice[i] as usize];
        }
        for st in payload.chunks_mut(STRIPE_16K) {
            arb_cmp_inplace::<16>(st, &c, &v);
            h.update(st);
        }
    } else {
        let mut lut = [0u8; 256];
        for i in 0..256 {
            lut[i] = i as u8;
        }
        for i in 0..k {
            lut[codes_slice[i] as usize] = prev_win[slots_slice[i] as usize];
        }
        for st in payload.chunks_mut(STRIPE_16K) {
            lut256_inplace(st, &lut);
            h.update(st);
        }
    }
    Ok(h.finalize())
}

/// Resolve an immutable L3-hot `PaletteSlab` directly into a caller-owned disjoint `&mut [u8]`
/// output slice in `16 KiB` L1-hot stripes + fused CRC-32 (zero slab mutation, zero intermediate
/// copy — used by bounded-LLC `pipelined_t` `fresh`!).
pub fn resolve_slab_to_dst_slice_crc(
    slab: &PaletteSlab,
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    dst: &mut [u8],
) -> Result<u32, Err> {
    debug_assert_eq!(dst.len(), slab.len);
    let k = slab.k;
    if k == 0 {
        if slab.len > 0 {
            dst.copy_from_slice(slab.payload());
        }
        return Ok(slab.concrete_crc);
    }
    let min_valid_slot = (WINDOW - hist_len.min(WINDOW)) as u16;
    for i in 0..k {
        if slab.win_slots[i] < min_valid_slot {
            return Err("distance too far back");
        }
    }
    if slab.len == 0 {
        return Ok(0);
    }
    let mut h = crc32fast::Hasher::new();
    let payload = slab.payload();
    if k <= 4 {
        let mut c = [slab.codes[0]; 4];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 4];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for (st, dt) in payload.chunks(STRIPE_16K).zip(dst.chunks_mut(STRIPE_16K)) {
            arb_cmp_to_dst::<4>(st, dt, &c, &v);
            h.update(dt);
        }
    } else if k <= 8 {
        let mut c = [slab.codes[0]; 8];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 8];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for (st, dt) in payload.chunks(STRIPE_16K).zip(dst.chunks_mut(STRIPE_16K)) {
            arb_cmp_to_dst::<8>(st, dt, &c, &v);
            h.update(dt);
        }
    } else if k <= 16 {
        let mut c = [slab.codes[0]; 16];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 16];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for (st, dt) in payload.chunks(STRIPE_16K).zip(dst.chunks_mut(STRIPE_16K)) {
            arb_cmp_to_dst::<16>(st, dt, &c, &v);
            h.update(dt);
        }
    } else {
        let mut lut = [0u8; 256];
        for i in 0..256 {
            lut[i] = i as u8;
        }
        for i in 0..k {
            lut[slab.codes[i] as usize] = prev_win[slab.win_slots[i] as usize];
        }
        for (st, dt) in payload.chunks(STRIPE_16K).zip(dst.chunks_mut(STRIPE_16K)) {
            lut256_to_dst(st, dt, &lut);
            h.update(dt);
        }
    }
    Ok(h.finalize())
}

/// Zero-writeback Pass-2 resolution into a `16 KiB` L1-resident sink buffer -> CRC -> `Write`
/// (never mutates `slab.buf`, eliminating `-1.0 B/B` DRAM writeback on LLC-evicted slabs!).
pub fn resolve_slab_to_sink_crc<W: Write>(
    slab: &PaletteSlab,
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    sink_16k: &mut [u8; STRIPE_16K],
    writer: &mut W,
) -> Result<u32, Err> {
    let k = slab.k;
    if k == 0 {
        if slab.len > 0 {
            writer.write_all(slab.payload()).map_err(|_| "write failed")?;
        }
        return Ok(slab.concrete_crc);
    }
    let min_valid_slot = (WINDOW - hist_len.min(WINDOW)) as u16;
    for i in 0..k {
        if slab.win_slots[i] < min_valid_slot {
            return Err("distance too far back");
        }
    }
    if slab.len == 0 {
        return Ok(0);
    }
    let mut h = crc32fast::Hasher::new();
    let payload = slab.payload();
    if k <= 4 {
        let mut c = [slab.codes[0]; 4];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 4];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for st in payload.chunks(STRIPE_16K) {
            let dst = &mut sink_16k[..st.len()];
            arb_cmp_to_dst::<4>(st, dst, &c, &v);
            h.update(dst);
            writer.write_all(dst).map_err(|_| "write failed")?;
        }
    } else if k <= 8 {
        let mut c = [slab.codes[0]; 8];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 8];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for st in payload.chunks(STRIPE_16K) {
            let dst = &mut sink_16k[..st.len()];
            arb_cmp_to_dst::<8>(st, dst, &c, &v);
            h.update(dst);
            writer.write_all(dst).map_err(|_| "write failed")?;
        }
    } else if k <= 16 {
        let mut c = [slab.codes[0]; 16];
        let mut v = [prev_win[slab.win_slots[0] as usize]; 16];
        for i in 0..k {
            c[i] = slab.codes[i];
            v[i] = prev_win[slab.win_slots[i] as usize];
        }
        for st in payload.chunks(STRIPE_16K) {
            let dst = &mut sink_16k[..st.len()];
            arb_cmp_to_dst::<16>(st, dst, &c, &v);
            h.update(dst);
            writer.write_all(dst).map_err(|_| "write failed")?;
        }
    } else {
        let mut lut = [0u8; 256];
        for i in 0..256 {
            lut[i] = i as u8;
        }
        for i in 0..k {
            lut[slab.codes[i] as usize] = prev_win[slab.win_slots[i] as usize];
        }
        for st in payload.chunks(STRIPE_16K) {
            let dst = &mut sink_16k[..st.len()];
            lut256_to_dst(st, dst, &lut);
            h.update(dst);
            writer.write_all(dst).map_err(|_| "write failed")?;
        }
    }
    Ok(h.finalize())
}
