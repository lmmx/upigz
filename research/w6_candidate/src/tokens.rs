//! Composed safe-Rust M3a-lin token producer, 6A Direct-After-Death decoder,
//! L2 two-tier match copy integration, 3-step-preserving L983 refill cleanup,
//! and 8-byte zero-padded `TokenStream.lits` replay (`lp <= lits_len`).
//! Zero `unsafe`.

use crate::fast_tables::{
    build_opt, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    SUB,
};
use crate::l2_copy::{match_copy_u16_l2, match_copy_u8_l2, COPY_WIN_U16, COPY_WIN_U8};

pub const WINDOW: usize = 32768;
pub const SYM_BASE: u16 = 0x8000;
pub const LIN_OUT_MARGIN: usize = 322;
pub const MAX_LIT_RUN: u32 = 510;
pub const LIT_ONLY_TAG: u32 = 0xFF80_0000;
pub const MAX_LIT_ONLY: u32 = 0x007F_FFFF;
pub const STRIPE: usize = 65536;

/// Poolable linear ring buffer size (default `R192K`, matching W3/W4 winners).
/// W6-M1: Exact L2-resident 192 KiB ring (`98_304 u16`, stride `65_214`),
/// alongside W5's accidental 384 KiB (`196_608 u16`) for isolated ablation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewindSize {
    R192K,
    R384KW5Bug,
}

impl Default for RewindSize {
    fn default() -> Self {
        RewindSize::R192K
    }
}

impl RewindSize {
    #[inline(always)]
    pub const fn cap_u16(self) -> usize {
        match self {
            RewindSize::R192K => 98_304,
            RewindSize::R384KW5Bug => 196_608,
        }
    }

    #[inline(always)]
    pub const fn rewind_at(self) -> usize {
        self.cap_u16() - LIN_OUT_MARGIN
    }

    #[inline(always)]
    pub const fn buf_bytes(self) -> usize {
        self.cap_u16() * 2
    }
}

/// Early-exit vectorized bitwise-OR concreteness check over a 32 KiB `u16` window.
/// Returns `true` iff every slot `< SYM_BASE` (no symbolic back-references remain).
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

#[derive(Clone)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    /// Exact unpadded literal count. When `finalize_cmds()` runs, 8 trailing zero bytes are
    /// appended to `lits` so Pass 2's AVX2 loop never falls into the scalar tail on
    /// literal-depleted chunks (`lit_run == 0, lp == lits_len`).
    pub lits_len: usize,
    pub cmds: Vec<u32>,
    pub prefix_len: usize,
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: u64,
    pub pending_lit_run: u32,
    pub finalized: bool,
    // --- Mechanism 6A (Direct-After-Death) state ---
    pub extinct: bool,
    pub extinct_by_stored: bool,
    /// When `true`, chunk started directly as Chunk 0 (no prior history window).
    pub direct_c0: bool,
    /// When `true`, chunk was decoded via ring-free `SF-TOK` (`RingFreeTok`: no `RingLinear`, no `phi`).
    pub ringfree: bool,
    /// When `true`, chunk started under `ProbeBridgeToRf` and must continue via `run_continue_probe_rf`.
    pub probe_active: bool,
    pub phi_ready: bool,
    pub late_ext_next_check: usize,
    pub bt_calls: u64,
    pub bt_extinct: u64,
    pub bt_aborted: u64,
    pub bt_cmds_visited: u64,
    pub bt_bytes_walked: u64,
    pub late_extinct: u64,
    /// Reusable buffer:
    /// - `tail_buf[..WINDOW]` holds the 32 KiB concrete window at `prefix_len`
    ///   (unused when `direct_c0 == true` or `extinct_by_stored == true`).
    /// - `tail_buf[WINDOW..WINDOW + tail_len]` holds concrete tail bytes.
    pub tail_buf: Vec<u8>,
    pub tail_len: usize,
    pub tail_hashed: usize,
    pub tail_crc: crc32fast::Hasher,
}

impl Default for TokenStream {
    fn default() -> Self {
        Self {
            lits: Vec::new(),
            lits_len: 0,
            cmds: Vec::new(),
            prefix_len: 0,
            out_len: 0,
            end_bitpos: 0,
            finished: false,
            blocks: 0,
            pending_lit_run: 0,
            finalized: false,
            extinct: false,
            extinct_by_stored: false,
            direct_c0: false,
            ringfree: false,
            probe_active: false,
            phi_ready: false,
            late_ext_next_check: 0,
            bt_calls: 0,
            bt_extinct: 0,
            bt_aborted: 0,
            bt_cmds_visited: 0,
            bt_bytes_walked: 0,
            late_extinct: 0,
            tail_buf: Vec::new(),
            tail_len: 0,
            tail_hashed: 0,
            tail_crc: crc32fast::Hasher::new(),
        }
    }
}

impl TokenStream {
    #[inline(always)]
    pub fn clear(&mut self) {
        self.lits.clear();
        self.lits_len = 0;
        self.cmds.clear();
        self.prefix_len = 0;
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.pending_lit_run = 0;
        self.finalized = false;
        self.extinct = false;
        self.extinct_by_stored = false;
        self.direct_c0 = false;
        self.ringfree = false;
        self.probe_active = false;
        self.phi_ready = false;
        self.late_ext_next_check = 0;
        self.bt_calls = 0;
        self.bt_extinct = 0;
        self.bt_aborted = 0;
        self.bt_cmds_visited = 0;
        self.bt_bytes_walked = 0;
        self.late_extinct = 0;
        // Preserve `self.tail_buf` allocation/capacity without zero-refilling!
        self.tail_len = 0;
        self.tail_hashed = 0;
        self.tail_crc = crc32fast::Hasher::new();
    }

    #[inline(always)]
    pub fn tok_bytes(&self) -> usize {
        self.lits_len + self.cmds.len() * 4
    }

    #[inline(always)]
    pub fn tail_bytes(&self) -> &[u8] {
        &self.tail_buf[WINDOW..WINDOW + self.tail_len]
    }

    /// Flush pending literal run into `cmds`, record exact `lits_len`, and append
    /// 8 trailing zero pad bytes onto `lits` so Pass 2's AVX2 loop stays hot even
    /// when `lp == lits_len` (`lit_run == 0`).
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

    /// Finalize incremental CRC-32 covering `tail_buf[WINDOW..WINDOW + tail_len]`.
    #[inline(always)]
    pub fn finalize_tail_crc(&mut self) -> u32 {
        if self.tail_hashed < self.tail_len {
            let start = WINDOW + self.tail_hashed;
            let end = WINDOW + self.tail_len;
            self.tail_crc.update(&self.tail_buf[start..end]);
            self.tail_hashed = self.tail_len;
        }
        self.tail_crc.clone().finalize()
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

#[inline(always)]
pub(crate) fn ensure_tail_cap(buf: &mut Vec<u8>, need: usize) {
    if buf.len() < need {
        let next = (buf.len().saturating_mul(2)).max(need).max(262_144);
        buf.resize(next, 0);
    }
}

#[derive(Clone)]
pub struct RingLinear {
    pub buf: Vec<u16>,
    pub o: usize,
    pub total_out: usize,
    pub rewind_at: usize,
}

impl RingLinear {
    pub fn new(rewind: RewindSize) -> Self {
        let rewind_at = rewind.rewind_at();
        let mut buf = vec![0u16; rewind_at + LIN_OUT_MARGIN];
        for i in 0..WINDOW {
            buf[i] = SYM_BASE | i as u16;
        }
        Self {
            buf,
            o: WINDOW,
            total_out: 0,
            rewind_at,
        }
    }

    #[inline(always)]
    pub fn reset(&mut self) {
        for i in 0..WINDOW {
            self.buf[i] = SYM_BASE | i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
    }

    #[inline(always)]
    pub fn push_stored(&mut self, src: &[u8]) {
        let mut rem = src;
        while !rem.is_empty() {
            if self.o >= self.rewind_at {
                self.buf.copy_within(self.o - WINDOW..self.o, 0);
                self.o = WINDOW;
            }
            let space = (self.rewind_at - self.o).max(1);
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
    pub fn len(&self) -> usize {
        self.total_out
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.total_out == 0
    }

    #[inline(always)]
    pub fn finish(&self, phi: &mut [u16; WINDOW]) {
        phi.copy_from_slice(&self.buf[self.o - WINDOW..self.o]);
    }
}

#[inline(always)]
fn copy_window_u16_to_u8(src: &[u16], dst: &mut [u8]) {
    debug_assert_eq!(src.len(), WINDOW);
    debug_assert_eq!(dst.len(), WINDOW);
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = s as u8;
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

#[inline(always)]
pub(crate) fn copy_match_u16_w5_pub(buf: &mut [u16], o: usize, len: usize, dist: usize) {
    copy_match_u16_w5(buf, o, len, dist);
}

#[inline(always)]
pub(crate) fn copy_match_u8_base(out: &mut [u8], o: usize, len: usize, dist: usize) {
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
fn copy_match_u8_4way_base(out: &mut [u8], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    let (hist, tail) = out.split_at_mut(o);
    if let Some(dest) = tail
        .get_mut(..COPY_WIN_U8)
        .and_then(|sl| <&mut [u8; COPY_WIN_U8]>::try_from(sl).ok())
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
                            let sa: &[u8; 32] =
                                hist[s + filled..s + filled + 32].try_into().unwrap();
                            let da: &mut [u8; 32] =
                                (&mut dest[filled..filled + 32]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dst {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 32] =
                                l[filled - dst..filled - dst + 32].try_into().unwrap();
                            let da: &mut [u8; 32] = (&mut r[..32]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let h_n = (dst - filled).min(step);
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
        copy_match_u8_base(out, o, len, dst);
    }
}

#[inline(always)]
fn copy_match_u16_4way_base(buf: &mut [u16], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    let (hist, tail) = buf.split_at_mut(o);
    if let Some(dest) = tail
        .get_mut(..COPY_WIN_U16)
        .and_then(|sl| <&mut [u16; COPY_WIN_U16]>::try_from(sl).ok())
    {
        if dst >= 16 {
            if len <= 16 {
                let sa: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
                let da: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
                *da = *sa;
            } else {
                let rounded = (len + 15) & !15;
                if dst >= rounded {
                    for (sc, dc) in hist[s..s + rounded]
                        .chunks_exact(16)
                        .zip(dest[..rounded].chunks_exact_mut(16))
                    {
                        let sa: &[u16; 16] = sc.try_into().unwrap();
                        let da: &mut [u16; 16] = dc.try_into().unwrap();
                        *da = *sa;
                    }
                } else {
                    let sa0: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
                    let da0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
                    *da0 = *sa0;
                    let mut filled = 16usize;
                    while filled < len {
                        let step = 16.min(len - filled);
                        if filled + 16 <= dst {
                            let sa: &[u16; 16] =
                                hist[s + filled..s + filled + 16].try_into().unwrap();
                            let da: &mut [u16; 16] =
                                (&mut dest[filled..filled + 16]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dst {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u16; 16] =
                                l[filled - dst..filled - dst + 16].try_into().unwrap();
                            let da: &mut [u16; 16] = (&mut r[..16]).try_into().unwrap();
                            *da = *sa;
                        } else {
                            let h_n = (dst - filled).min(step);
                            dest[filled..filled + h_n]
                                .copy_from_slice(&hist[s + filled..s + filled + h_n]);
                            if step > h_n {
                                let rem = step - h_n;
                                let (l, r) = dest.split_at_mut(filled + h_n);
                                r[..rem].copy_from_slice(&l[..rem]);
                            }
                        }
                        filled += 16;
                    }
                }
            }
        } else if dst == 1 {
            let pat = [hist[s]; 16];
            let d0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
            *d0 = pat;
            if len > 16 {
                let rounded = (len + 15) & !15;
                for dc in dest[16..rounded].chunks_exact_mut(16) {
                    let da: &mut [u16; 16] = dc.try_into().unwrap();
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
        copy_match_u16_w5(buf, o, len, dst);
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
        let rem = (bitpos % 8) as u32;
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
        if rem > 0 {
            if b.bc < rem {
                return Err("input overrun");
            }
            b.bb >>= rem;
            b.bc -= rem;
        }
        Ok(b)
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }

    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        while self.bc <= 56 && self.pos < self.inp.len() {
            self.bb |= (self.inp[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, Err> {
        if self.bc < n {
            self.refill()?;
            if self.bc < n {
                return Err("input overrun");
            }
        }
        let v = self.bb & ((1u64 << n) - 1);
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

#[derive(Clone)]
pub struct TokenDecoder {
    lit: [u32; LIT_ENOUGH],
    dist: [u32; DIST_ENOUGH],
}

impl Default for TokenDecoder {
    fn default() -> Self {
        Self {
            lit: [INVALID; LIT_ENOUGH],
            dist: [INVALID; DIST_ENOUGH],
        }
    }
}

impl TokenDecoder {
    fn read_stored<'a>(&self, b: &mut Bits<'a>, raw_end: usize) -> Result<&'a [u8], Err> {
        b.align();
        let len = b.take(16)? as u16;
        let nlen = b.take(16)? as u16;
        if len != !nlen {
            return Err("stored length mismatch");
        }
        let n = len as usize;
        let start = (b.bitpos() / 8) as usize;
        let end = start.checked_add(n).ok_or("input overrun")?;
        if end > raw_end || end > b.inp.len() {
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
                build_opt(&mut self.lit[..], &l, LB, lit_entry)?;
                build_opt(&mut self.dist[..], &d, DB, dist_entry)?;
                Ok(())
            }
            2 => self.dynamic_header_opt(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header_opt(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        const ORDER: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        if hlit > 286 || hdist > 30 {
            return Err("invalid dynamic header counts");
        }
        let mut pl = [0u8; 19];
        for i in 0..hclen {
            pl[ORDER[i]] = b.take(3)? as u8;
        }
        let mut pt = [INVALID; 128];
        upigz_w5_candidate::repairs::repaired_tables::build_opt_inline_rfc(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l, false)?;

        let total = hlit + hdist;
        let mut l = [0u8; 316];
        let mut i = 0usize;
        while i < total {
            b.refill()?;
            let e = pt[(b.bb & 127) as usize];
            if e & EXC != 0 {
                return Err("invalid precode");
            }
            let cl = e & 0xff;
            if b.bc < cl {
                return Err("input overrun");
            }
            b.bb >>= cl;
            b.bc -= cl;
            let sym = (e >> 16) as usize;
            if sym < 16 {
                l[i] = sym as u8;
                i += 1;
            } else {
                let (val, rep) = match sym {
                    16 => {
                        if i == 0 {
                            return Err("repeat with no previous length");
                        }
                        (l[i - 1], 3 + b.take(2)? as usize)
                    }
                    17 => (0u8, 3 + b.take(3)? as usize),
                    18 => (0u8, 11 + b.take(7)? as usize),
                    _ => return Err("invalid precode symbol"),
                };
                if i + rep > total {
                    return Err("code length overflow");
                }
                l[i..i + rep].fill(val);
                i += rep;
            }
        }
        if l[256] == 0 {
            return Err("missing end-of-block symbol");
        }
        upigz_w5_candidate::repairs::repaired_tables::build_opt_inline_rfc(&mut self.lit[..], &l[..hlit], LB, lit_entry, false)?;
        build_opt(&mut self.dist[..], &l[hlit..total], DB, dist_entry)?;
        Ok(())
    }

    pub fn run_start<const EXT: bool, const L2: bool, const L983_FIX: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        tok.clear();
        ring.reset();
        self.run_inner::<EXT, L2, L983_FIX, false>(inp, raw_end, bitpos, stop_bitpos, tok, ring, phi)
    }

    pub fn run_continue<const EXT: bool, const L2: bool, const L983_FIX: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        if tok.direct_c0 {
            self.run_inner::<true, L2, L983_FIX, true>(inp, raw_end, bp, stop_bitpos, tok, ring, phi)
        } else {
            self.run_inner::<EXT, L2, L983_FIX, false>(inp, raw_end, bp, stop_bitpos, tok, ring, phi)
        }
    }

    /// Start Chunk 0 directly in 1-pass `u8` mode (zero `u16` ring, zero tokens, zero Pass 2).
    pub fn run_direct_c0<const L2: bool, const L983_FIX: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        tok.clear();
        tok.extinct = true;
        tok.direct_c0 = true;
        tok.tail_len = 0;
        tok.tail_hashed = 0;
        tok.tail_crc = crc32fast::Hasher::new();
        tok.finalized = true;
        self.run_inner::<true, L2, L983_FIX, true>(inp, raw_end, bitpos, stop_bitpos, tok, ring, phi)
    }

    #[inline(always)]
    fn append_stored_direct(&self, tok: &mut TokenStream, src: &[u8]) {
        let dst_start = WINDOW + tok.tail_len;
        let dst_end = dst_start + src.len();
        ensure_tail_cap(&mut tok.tail_buf, dst_end + LIN_OUT_MARGIN);
        tok.tail_buf[dst_start..dst_end].copy_from_slice(src);
        tok.tail_len += src.len();
        if tok.tail_len - tok.tail_hashed >= STRIPE {
            let h0 = WINDOW + tok.tail_hashed;
            let h1 = WINDOW + tok.tail_len;
            tok.tail_crc.update(&tok.tail_buf[h0..h1]);
            tok.tail_hashed = tok.tail_len;
        }
    }

    fn run_inner<const EXT: bool, const L2: bool, const L983_FIX: bool, const C0_GUARD: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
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
                if tok.extinct {
                    tok.out_len = tok.prefix_len + tok.tail_len;
                } else {
                    tok.pending_lit_run = lit_run;
                    tok.prefix_len = ring.len();
                    tok.out_len = tok.prefix_len;
                    ring.finish(phi);
                }
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b, raw_end)?;
                if EXT && tok.extinct {
                    self.append_stored_direct(tok, src);
                } else if EXT && src.len() >= WINDOW {
                    // O(1) extinction trigger: stored block >= 32 KiB overwrites the entire window.
                    tok.prefix_len = ring.len();
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    lit_run = 0;
                    tok.extinct = true;
                    tok.extinct_by_stored = true;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    self.append_stored_direct(tok, src);
                } else {
                    tok.lits.extend_from_slice(src);
                    ring.push_stored(src);
                    lit_run = lit_run.saturating_add(src.len() as u32);
                    while lit_run > MAX_LIT_ONLY {
                        tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                }
            } else {
                self.tables_opt(&mut b, t)?;
                if EXT && tok.extinct {
                    self.body_direct_u8::<L2, L983_FIX, C0_GUARD>(&mut b, tok)?;
                } else {
                    lit_run =
                        self.body_tokens::<EXT, L2, L983_FIX>(&mut b, tok, ring, lit_run)?;
                }
            }
            if last {
                b.align();
                if tok.extinct {
                    tok.out_len = tok.prefix_len + tok.tail_len;
                } else {
                    tok.pending_lit_run = lit_run;
                    tok.prefix_len = ring.len();
                    tok.out_len = tok.prefix_len;
                    ring.finish(phi);
                }
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    /// 1-pass direct `u8` decoder with optional L2 2-tier match copy, 3-step-preserving
    /// L983 single-refill cleanup, and Chunk-0 empty-history guard (`C0_GUARD`).
    #[inline(never)]
    fn body_direct_u8<const L2: bool, const L983_FIX: bool, const C0_GUARD: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
    ) -> Result<(), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let hist_base: usize = if C0_GUARD { WINDOW } else { 0 };

        let mut o = WINDOW + tok.tail_len;
        ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
        let mut out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
        let mut tail_hashed = tok.tail_hashed;
        let tail_crc = &mut tok.tail_crc;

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
                if o >= out_safe {
                    let cur_tail = o - WINDOW;
                    if cur_tail - tail_hashed >= STRIPE {
                        tail_crc.update(&tok.tail_buf[WINDOW + tail_hashed..o]);
                        tail_hashed = cur_tail;
                    }
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
                }
                let out = if L2 {
                    &mut tok.tail_buf[..out_safe + LIN_OUT_MARGIN]
                } else {
                    &mut tok.tail_buf[..]
                };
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
                if L983_FIX {
                    // 3-step-preserving branchless refill before distance decode:
                    // guarantees `bc >= 56` without the mispredicting `bc < 39` branch.
                    refill!();
                }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if !L983_FIX && (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if !L983_FIX && (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o - hist_base {
                    return Err("distance too far back");
                }
                if L2 {
                    if !match_copy_u8_l2(out, o, dst, len) {
                        copy_match_u8_base(out, o, len, dst);
                    }
                } else {
                    copy_match_u8_4way_base(out, o, dst, len);
                }
                o += len;
                let cur_tail = o - WINDOW;
                if cur_tail - tail_hashed >= STRIPE {
                    tail_crc.update(&out[WINDOW + tail_hashed..o]);
                    tail_hashed = cur_tail;
                }
                if L983_FIX {
                    if pos > in_end {
                        break false;
                    }
                    refill!();
                    e = lit[(bb & LM) as usize];
                } else {
                    if pos > in_end {
                        break false;
                    }
                    e = lit[(bb & LM) as usize];
                    refill!();
                }
                continue 'fast;
            }
        };
        bc &= 0xff;
        if !ended {
            loop {
                if o >= out_safe {
                    let cur_tail = o - WINDOW;
                    if cur_tail - tail_hashed >= STRIPE {
                        tail_crc.update(&tok.tail_buf[WINDOW + tail_hashed..o]);
                        tail_hashed = cur_tail;
                    }
                    ensure_tail_cap(&mut tok.tail_buf, o + STRIPE + LIN_OUT_MARGIN);
                    out_safe = tok.tail_buf.len() - LIN_OUT_MARGIN;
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
                    tok.tail_buf[o] = (e >> 16) as u8;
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
                if dst == 0 || dst > o - hist_base {
                    return Err("distance too far back");
                }
                copy_match_u8_base(&mut tok.tail_buf, o, len, dst);
                o += len;
                let cur_tail = o - WINDOW;
                if cur_tail - tail_hashed >= STRIPE {
                    tail_crc.update(&tok.tail_buf[WINDOW + tail_hashed..o]);
                    tail_hashed = cur_tail;
                }
            }
        }
        tok.tail_len = o - WINDOW;
        tok.tail_hashed = tail_hashed;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(())
    }

    #[inline(never)]
    fn body_tokens<const EXT: bool, const L2: bool, const L983_FIX: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
    ) -> Result<u32, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let rewind_at = ring.rewind_at;
        let mut o = ring.o;
        let base_total = ring.total_out;
        let mut written = 0usize;
        let buf = &mut ring.buf;
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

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

        let mut switched_extinct = false;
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
                if o >= rewind_at {
                    if EXT && window_is_concrete_early_exit(&buf[o - WINDOW..o]) {
                        switched_extinct = true;
                        break false;
                    }
                    buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            lits.push(l);
                            buf[o] = l as u16;
                            o += 1;
                            written += 1;
                            lit_run += 1;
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
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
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
                if L983_FIX {
                    refill!();
                }
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        return Err("invalid distance code");
                    }
                    if !L983_FIX && (bc & 0xff) < 28 + 11 {
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        return Err("invalid distance code");
                    }
                } else if !L983_FIX && (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                if L2 {
                    if !match_copy_u16_l2(buf, o, dst, len) {
                        copy_match_u16_w5(buf, o, len, dst);
                    }
                } else {
                    copy_match_u16_4way_base(buf, o, dst, len);
                }
                o += len;
                written += len;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits(cmds, lit_run);
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                if L983_FIX {
                    if pos > in_end {
                        break false;
                    }
                    refill!();
                    e = lit[(bb & LM) as usize];
                } else {
                    if pos > in_end {
                        break false;
                    }
                    e = lit[(bb & LM) as usize];
                    refill!();
                }
                continue 'fast;
            }
        };

        bc &= 0xff;
        if EXT && switched_extinct {
            ensure_tail_cap(&mut tok.tail_buf, WINDOW + STRIPE + LIN_OUT_MARGIN);
            copy_window_u16_to_u8(&buf[o - WINDOW..o], &mut tok.tail_buf[..WINDOW]);
            ring.o = o;
            ring.total_out = base_total + written;
            tok.prefix_len = base_total + written;
            tok.pending_lit_run = lit_run;
            tok.finalize_cmds();
            tok.extinct = true;
            tok.extinct_by_stored = false;
            tok.tail_len = 0;
            tok.tail_hashed = 0;
            tok.tail_crc = crc32fast::Hasher::new();
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            self.body_direct_u8::<L2, L983_FIX, false>(b, tok)?;
            return Ok(0);
        }

        if ended {
            ring.o = o;
            ring.total_out = base_total + written;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok(lit_run);
        }

        loop {
            if o >= rewind_at {
                if EXT && window_is_concrete_early_exit(&buf[o - WINDOW..o]) {
                    ensure_tail_cap(&mut tok.tail_buf, WINDOW + STRIPE + LIN_OUT_MARGIN);
                    copy_window_u16_to_u8(&buf[o - WINDOW..o], &mut tok.tail_buf[..WINDOW]);
                    ring.o = o;
                    ring.total_out = base_total + written;
                    tok.prefix_len = base_total + written;
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    tok.extinct = true;
                    tok.extinct_by_stored = false;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    self.body_direct_u8::<L2, L983_FIX, false>(b, tok)?;
                    return Ok(0);
                }
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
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
                let l = (e >> 16) as u8;
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                lits.push(l);
                buf[o] = l as u16;
                o += 1;
                written += 1;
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            copy_match_u16_w5(buf, o, len, dst);
            o += len;
            written += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        ring.o = o;
        ring.total_out = base_total + written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(lit_run)
    }
}

/// Resolve symbolic `u16` window against concrete previous window (zero branches inside loop).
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

/// Replay `tok.lits` / `tok.cmds` for `out[0..tok.prefix_len]` with stripe-fused CRC-32.
/// Supports `const L2: bool` (two-tier match copy) and `const PAD_LITS: bool` (uses the
/// 8-byte zero pad appended by `finalize_cmds` so literal-depleted chunks stay fast!).
#[inline(never)]
pub fn replay_prefix_bce_crc_stripe<const L2: bool, const PAD_LITS: bool>(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let out_len = tok.prefix_len;
    let lits_len = if tok.finalized {
        tok.lits_len
    } else {
        tok.lits.len()
    };
    if out_len == 0 {
        if lits_len != 0 || !tok.cmds.is_empty() {
            return Err("token stream length mismatch");
        }
        return Ok(0);
    }
    if out.len() < out_len {
        return Err("output overrun");
    }
    let out = &mut out[..out_len];
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let cmds = &tok.cmds;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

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

    let pad_ok = PAD_LITS && lits.len() >= lits_len + 8;
    if out_len > LIN_OUT_MARGIN && (pad_ok || lits_len >= 8) {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = if pad_ok { lits_len } else { lits_len - 8 };
        while ci < cmds.len() && o <= out_safe && lp <= lits_safe {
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
                if L2 {
                    if !match_copy_u8_l2(out, o, dist, len) {
                        copy_match_u8_base(out, o, len, dist);
                    }
                } else {
                    copy_match_u8_4way_base(out, o, dist, len);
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
        if PAD_LITS && lp > lits_len {
            return Err("token stream length mismatch");
        }
    }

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
                copy_match_u8_base(out, o, len, dist);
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

// =========================================================================
// SF-TOK (`RingFreeTok`) graft: ring-free Pass-1 constructors + window handoff
// =========================================================================

pub const RF_LIT_SLAB: usize = 4096;
pub const RF_CMD_SLAB: usize = 1024;

/// Reusable L1-resident staging slabs (allocated lazily only when `USE_SLAB` is true).
pub struct RfSlabs {
    pub lits: Vec<u8>,
    pub cmds: Vec<u32>,
    pub ext_tracker: crate::sftok_ext::RfExtTracker,
    pub ext_kind: u8,
    pub ext_mat_bytes: usize,
}

impl Default for RfSlabs {
    fn default() -> Self {
        Self {
            lits: Vec::new(),
            cmds: Vec::new(),
            ext_tracker: crate::sftok_ext::RfExtTracker::default(),
            ext_kind: 0,
            ext_mat_bytes: 0,
        }
    }
}

/// Exact right-aligned outgoing window update matching `resolve_phi_valid` and
/// `copy_match_with_window` (`window[WINDOW - hist_len .. WINDOW]` holds the valid tail).
#[inline]
pub fn advance_window(
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    out: &[u8],
    dst_win: &mut [u8; WINDOW],
) -> usize {
    let n = out.len();
    if n >= WINDOW {
        dst_win.copy_from_slice(&out[n - WINDOW..]);
        return WINDOW;
    }
    let keep = hist_len.min(WINDOW - n);
    let new_hist = keep + n;
    if keep > 0 {
        dst_win[WINDOW - new_hist..WINDOW - n].copy_from_slice(&prev_win[WINDOW - keep..WINDOW]);
    }
    if n > 0 {
        dst_win[WINDOW - n..WINDOW].copy_from_slice(out);
    }
    new_hist
}

impl TokenDecoder {
    /// Start a ring-free `SF-TOK` speculative chunk (zero `RingLinear` / `phi` writes).
    /// Preserves `W6-M4(b0)` O(1) stored-block (`>= 32 KiB`) extinction.
    pub fn run_start_ringfree<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
    ) -> Result<(), Err> {
        tok.clear();
        tok.ringfree = true;
        self.run_ringfree_inner::<USE_SLAB>(inp, raw_end, bitpos, stop_bitpos, tok, slabs)
    }

    /// Continue a ring-free `SF-TOK` chunk across a false-positive boundary.
    pub fn run_continue_ringfree<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_ringfree_inner::<USE_SLAB>(inp, raw_end, bp, stop_bitpos, tok, slabs)
    }

    fn run_ringfree_inner<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
    ) -> Result<(), Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.pending_lit_run = lit_run;
                tok.out_len = tok.prefix_len + tok.tail_len;
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b, raw_end)?;
                if tok.extinct {
                    self.append_stored_direct(tok, src);
                } else if src.len() >= WINDOW {
                    // O(1) stored extinction identical to `run_inner` (`W6-M4(b0)`).
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    lit_run = 0;
                    tok.extinct = true;
                    tok.extinct_by_stored = true;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    self.append_stored_direct(tok, src);
                } else {
                    tok.lits.extend_from_slice(src);
                    tok.prefix_len += src.len();
                    lit_run = lit_run.saturating_add(src.len() as u32);
                    while lit_run > MAX_LIT_ONLY {
                        tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                }
            } else {
                self.tables_opt(&mut b, t)?;
                if tok.extinct {
                    self.body_direct_u8::<true, false, false>(&mut b, tok)?;
                } else {
                    lit_run = self.body_tokens_ringfree::<USE_SLAB>(&mut b, tok, lit_run, slabs)?;
                }
            }
            if last {
                b.align();
                tok.pending_lit_run = lit_run;
                tok.out_len = tok.prefix_len + tok.tail_len;
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    /// Start a ring-free `SF-TOK` chunk with conservative dynamic extinction recovery (`RfExtMode`).
    pub fn run_start_ringfree_ext<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
        ext_mode: crate::sftok_ext::RfExtMode,
    ) -> Result<(), Err> {
        tok.clear();
        tok.ringfree = true;
        slabs.ext_tracker.reset(ext_mode);
        slabs.ext_kind = 0;
        slabs.ext_mat_bytes = 0;
        self.run_ringfree_ext_inner::<USE_SLAB>(inp, raw_end, bitpos, stop_bitpos, tok, slabs, ext_mode)
    }

    /// Continue a ring-free `SF-TOK` chunk with conservative dynamic extinction recovery.
    pub fn run_continue_ringfree_ext<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
        ext_mode: crate::sftok_ext::RfExtMode,
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_ringfree_ext_inner::<USE_SLAB>(inp, raw_end, bp, stop_bitpos, tok, slabs, ext_mode)
    }

    /// Start a bounded-`BridgePhi` probe chunk that switches to `RingFreeTok` past `probe_limit`.
    pub fn run_start_probe_rf<const USE_S1_AFTER: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        tok.clear();
        tok.ringfree = false;
        tok.probe_active = true;
        ring.reset();
        slabs.ext_tracker.reset(if USE_S1_AFTER {
            crate::sftok_ext::RfExtMode::ScalarCleanInline
        } else {
            crate::sftok_ext::RfExtMode::None
        });
        slabs.ext_kind = 0;
        slabs.ext_mat_bytes = 0;
        self.run_probe_rf_inner::<USE_S1_AFTER>(
            inp,
            raw_end,
            bitpos,
            stop_bitpos,
            tok,
            ring,
            phi,
            slabs,
            probe_limit,
        )
    }

    /// Continue a bounded-`BridgePhi` probe chunk across a false-positive boundary.
    pub fn run_continue_probe_rf<const USE_S1_AFTER: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_probe_rf_inner::<USE_S1_AFTER>(
            inp,
            raw_end,
            bp,
            stop_bitpos,
            tok,
            ring,
            phi,
            slabs,
            probe_limit,
        )
    }

    /// Start a bounded-`BridgePhi` probe chunk with optional sparse block-boundary late-extinction check.
    /// `LATE_MODE`: `0 = None`, `1 = SparseBackTraceCheck (L1)`, `2 = SparseS1BlockCheck (L2)`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_start_probe_rf_late<const LATE_MODE: u8>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        tok.clear();
        tok.ringfree = false;
        tok.probe_active = true;
        tok.late_ext_next_check = if LATE_MODE == 3 {
            probe_limit
        } else {
            probe_limit.saturating_add(512 * 1024)
        };
        ring.reset();
        slabs.ext_tracker.reset(crate::sftok_ext::RfExtMode::None);
        slabs.ext_kind = 0;
        slabs.ext_mat_bytes = 0;
        self.run_probe_rf_inner_late::<false, LATE_MODE>(
            inp,
            raw_end,
            bitpos,
            stop_bitpos,
            tok,
            ring,
            phi,
            slabs,
            probe_limit,
        )
    }

    /// Continue a bounded-`BridgePhi` probe chunk with optional sparse late-extinction check.
    #[allow(clippy::too_many_arguments)]
    pub fn run_continue_probe_rf_late<const LATE_MODE: u8>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_probe_rf_inner_late::<false, LATE_MODE>(
            inp,
            raw_end,
            bp,
            stop_bitpos,
            tok,
            ring,
            phi,
            slabs,
            probe_limit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_probe_rf_inner<const USE_S1_AFTER: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        self.run_probe_rf_inner_late::<USE_S1_AFTER, 0>(
            inp, raw_end, bitpos, stop_bitpos, tok, ring, phi, slabs, probe_limit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_probe_rf_inner_late<const USE_S1_AFTER: bool, const LATE_MODE: u8>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
        slabs: &mut RfSlabs,
        probe_limit: usize,
    ) -> Result<(), Err> {
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        let mut late_lit_acc: usize = 0;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                if tok.extinct {
                    tok.out_len = tok.prefix_len + tok.tail_len;
                } else if tok.ringfree {
                    tok.pending_lit_run = lit_run;
                    tok.out_len = tok.prefix_len;
                } else {
                    tok.pending_lit_run = lit_run;
                    tok.prefix_len = ring.len();
                    tok.out_len = tok.prefix_len;
                    ring.finish(phi);
                }
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            let blk_out0 = if LATE_MODE == 3 {
                if tok.ringfree {
                    tok.prefix_len
                } else {
                    ring.len()
                }
            } else {
                0
            };
            let blk_lit0 = if LATE_MODE == 3 { tok.lits.len() } else { 0 };
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b, raw_end)?;
                if tok.extinct {
                    self.append_stored_direct(tok, src);
                } else if src.len() >= WINDOW {
                    if !tok.ringfree {
                        tok.prefix_len = ring.len();
                    }
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    lit_run = 0;
                    tok.extinct = true;
                    tok.extinct_by_stored = true;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    self.append_stored_direct(tok, src);
                } else if tok.ringfree {
                    tok.lits.extend_from_slice(src);
                    tok.prefix_len += src.len();
                    lit_run = lit_run.saturating_add(src.len() as u32);
                    while lit_run > MAX_LIT_ONLY {
                        tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                    if USE_S1_AFTER
                        && !last
                        && tok.prefix_len >= slabs.ext_tracker.clean_since + WINDOW
                    {
                        tok.pending_lit_run = lit_run;
                        tok.finalize_cmds();
                        lit_run = 0;
                        let mat_b = crate::sftok_ext::materialize_window_ring(
                            tok,
                            slabs.ext_tracker.clean_cmd_idx,
                            slabs.ext_tracker.clean_lit_idx,
                            false,
                        )?;
                        slabs.ext_kind = 1;
                        slabs.ext_mat_bytes = mat_b;
                        tok.extinct = true;
                        tok.extinct_by_stored = false;
                        tok.tail_len = 0;
                        tok.tail_hashed = 0;
                        tok.tail_crc = crc32fast::Hasher::new();
                    }
                } else {
                    tok.lits.extend_from_slice(src);
                    ring.push_stored(src);
                    lit_run = lit_run.saturating_add(src.len() as u32);
                    while lit_run > MAX_LIT_ONLY {
                        tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                }
            } else {
                self.tables_opt(&mut b, t)?;
                if tok.extinct {
                    self.body_direct_u8::<true, false, false>(&mut b, tok)?;
                } else if tok.ringfree {
                    if USE_S1_AFTER {
                        let (lr, sw) = self.body_tokens_ringfree_s1(&mut b, tok, lit_run, slabs)?;
                        lit_run = lr;
                        if !sw && !last && tok.prefix_len >= slabs.ext_tracker.clean_since + WINDOW
                        {
                            tok.pending_lit_run = lit_run;
                            tok.finalize_cmds();
                            lit_run = 0;
                            let mat_b = crate::sftok_ext::materialize_window_ring(
                                tok,
                                slabs.ext_tracker.clean_cmd_idx,
                                slabs.ext_tracker.clean_lit_idx,
                                false,
                            )?;
                            slabs.ext_kind = 1;
                            slabs.ext_mat_bytes = mat_b;
                            tok.extinct = true;
                            tok.extinct_by_stored = false;
                            tok.tail_len = 0;
                            tok.tail_hashed = 0;
                            tok.tail_crc = crc32fast::Hasher::new();
                        }
                    } else {
                        lit_run = self.body_tokens_ringfree::<false>(&mut b, tok, lit_run, slabs)?;
                    }
                } else {
                    let (lr, switched_rf) =
                        self.body_tokens_probe(&mut b, tok, ring, lit_run, probe_limit)?;
                    lit_run = lr;
                    if switched_rf {
                        tok.ringfree = true;
                        if USE_S1_AFTER {
                            // Flush pending literals so clean_cmd/clean_lit start exactly at tok.prefix_len.
                            while lit_run > 0 {
                                let chunk = lit_run.min(MAX_LIT_ONLY);
                                tok.cmds.push(LIT_ONLY_TAG | chunk);
                                lit_run -= chunk;
                            }
                            slabs.ext_tracker.clean_since = tok.prefix_len;
                            slabs.ext_tracker.clean_cmd_idx = tok.cmds.len();
                            slabs.ext_tracker.clean_lit_idx = tok.lits.len();
                            let (lr2, sw2) =
                                self.body_tokens_ringfree_s1(&mut b, tok, lit_run, slabs)?;
                            lit_run = lr2;
                            if !sw2
                                && !last
                                && tok.prefix_len >= slabs.ext_tracker.clean_since + WINDOW
                            {
                                tok.pending_lit_run = lit_run;
                                tok.finalize_cmds();
                                lit_run = 0;
                                let mat_b = crate::sftok_ext::materialize_window_ring(
                                    tok,
                                    slabs.ext_tracker.clean_cmd_idx,
                                    slabs.ext_tracker.clean_lit_idx,
                                    false,
                                )?;
                                slabs.ext_kind = 1;
                                slabs.ext_mat_bytes = mat_b;
                                tok.extinct = true;
                                tok.extinct_by_stored = false;
                                tok.tail_len = 0;
                                tok.tail_hashed = 0;
                                tok.tail_crc = crc32fast::Hasher::new();
                            }
                        } else {
                            lit_run =
                                self.body_tokens_ringfree::<false>(&mut b, tok, lit_run, slabs)?;
                        }
                    }
                }
            }
            if LATE_MODE == 3
                && !last
                && tok.ringfree
                && !tok.extinct
            {
                let blk_out = tok.prefix_len.saturating_sub(blk_out0);
                let blk_lits = tok.lits.len().saturating_sub(blk_lit0);
                if blk_out > 0 && blk_lits.saturating_mul(4) >= blk_out {
                    late_lit_acc = late_lit_acc.saturating_add(blk_out);
                } else if blk_out >= 1024 {
                    late_lit_acc = 0;
                }
                if late_lit_acc >= WINDOW
                    && tok.prefix_len >= WINDOW
                    && tok.prefix_len >= tok.late_ext_next_check
                {
                    tok.late_ext_next_check = tok.prefix_len.saturating_add(64 * 1024);
                    late_lit_acc = 0;
                    tok.bt_calls += 1;
                    let (ok, mat_b) =
                        crate::sftok_parplay::s1_check_trailing(tok, lit_run, 128 * 1024)?;
                    if ok {
                        lit_run = 0;
                        slabs.ext_kind = 1;
                        slabs.ext_mat_bytes = mat_b;
                        tok.extinct = true;
                        tok.extinct_by_stored = false;
                        tok.late_extinct += 1;
                        tok.bt_extinct += 1;
                        tok.tail_len = 0;
                        tok.tail_hashed = 0;
                        tok.tail_crc = crc32fast::Hasher::new();
                    }
                }
            } else if (LATE_MODE == 1 || LATE_MODE == 2)
                && !last
                && tok.ringfree
                && !tok.extinct
                && tok.prefix_len >= WINDOW
                && tok.prefix_len >= tok.late_ext_next_check
            {
                tok.late_ext_next_check = tok.prefix_len.saturating_add(512 * 1024);
                if LATE_MODE == 1 {
                    let saved_lr = tok.pending_lit_run;
                    tok.pending_lit_run = lit_run;
                    let res = crate::sftok_parplay::backtrace_phi(
                        tok,
                        &mut ring.buf,
                        phi,
                        64 * 1024,
                        65_536,
                    );
                    tok.bt_calls += 1;
                    tok.bt_cmds_visited += res.cmds_visited as u64;
                    tok.bt_bytes_walked += res.bytes_walked as u64;
                    if res.completed && res.concrete_window {
                        tok.finalize_cmds();
                        lit_run = 0;
                        ensure_tail_cap(&mut tok.tail_buf, 2 * WINDOW + 512);
                        for (dst, &v) in tok.tail_buf[..WINDOW].iter_mut().zip(phi.iter()) {
                            *dst = v as u8;
                        }
                        tok.extinct = true;
                        tok.extinct_by_stored = false;
                        tok.late_extinct += 1;
                        tok.bt_extinct += 1;
                        tok.tail_len = 0;
                        tok.tail_hashed = 0;
                        tok.tail_crc = crc32fast::Hasher::new();
                    } else {
                        tok.pending_lit_run = saved_lr;
                        if !res.completed {
                            tok.bt_aborted += 1;
                        }
                    }
                } else if LATE_MODE == 2 {
                    tok.bt_calls += 1;
                    let (ok, mat_b) =
                        crate::sftok_parplay::s1_check_trailing(tok, lit_run, 64 * 1024)?;
                    if ok {
                        lit_run = 0;
                        slabs.ext_kind = 1;
                        slabs.ext_mat_bytes = mat_b;
                        tok.extinct = true;
                        tok.extinct_by_stored = false;
                        tok.late_extinct += 1;
                        tok.bt_extinct += 1;
                        tok.tail_len = 0;
                        tok.tail_hashed = 0;
                        tok.tail_crc = crc32fast::Hasher::new();
                    }
                }
            }
            if last {
                b.align();
                if tok.extinct {
                    tok.out_len = tok.prefix_len + tok.tail_len;
                } else if tok.ringfree {
                    tok.pending_lit_run = lit_run;
                    tok.out_len = tok.prefix_len;
                } else {
                    tok.pending_lit_run = lit_run;
                    tok.prefix_len = ring.len();
                    tok.out_len = tok.prefix_len;
                    ring.finish(phi);
                }
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ringfree_ext_inner<const USE_SLAB: bool>(
        &mut self,
        inp: &[u8],
        raw_end: usize,
        bitpos: u64,
        stop_bitpos: u64,
        tok: &mut TokenStream,
        slabs: &mut RfSlabs,
        ext_mode: crate::sftok_ext::RfExtMode,
    ) -> Result<(), Err> {
        use crate::sftok_ext::RfExtMode;
        let use_s1_inline = matches!(
            ext_mode,
            RfExtMode::ScalarCleanInline | RfExtMode::HybridS1InlineS3(_)
        );
        let s3_cutoff = match ext_mode {
            RfExtMode::ExactBitsetCutoff(c) | RfExtMode::HybridS1InlineS3(c) => Some(c),
            _ => None,
        };
        let mut b = Bits::at(inp, bitpos)?;
        let mut lit_run: u32 = tok.pending_lit_run;
        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                tok.pending_lit_run = lit_run;
                tok.out_len = tok.prefix_len + tok.tail_len;
                tok.end_bitpos = bp;
                tok.finished = false;
                return Ok(());
            }
            tok.blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                let src = self.read_stored(&mut b, raw_end)?;
                if tok.extinct {
                    self.append_stored_direct(tok, src);
                } else if src.len() >= WINDOW {
                    // O(1) stored extinction identical to `run_inner` (`W6-M4(b0)`).
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    lit_run = 0;
                    tok.extinct = true;
                    tok.extinct_by_stored = true;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    self.append_stored_direct(tok, src);
                } else {
                    tok.lits.extend_from_slice(src);
                    tok.prefix_len += src.len();
                    lit_run = lit_run.saturating_add(src.len() as u32);
                    while lit_run > MAX_LIT_ONLY {
                        tok.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                        lit_run -= MAX_LIT_ONLY;
                    }
                    if !last && !matches!(ext_mode, RfExtMode::None) {
                        let trig = if use_s1_inline {
                            if tok.prefix_len >= slabs.ext_tracker.clean_since + WINDOW {
                                Some(crate::sftok_ext::ExtTrigger {
                                    start_cmd: slabs.ext_tracker.clean_cmd_idx,
                                    start_lit: slabs.ext_tracker.clean_lit_idx,
                                    zero_dummy_win: false,
                                    kind: 1,
                                })
                            } else if let Some(c) = s3_cutoff {
                                slabs.ext_tracker.update_and_check_s3_cutoff(c, tok, lit_run)
                            } else {
                                None
                            }
                        } else if let Some(c) = s3_cutoff {
                            slabs.ext_tracker.update_and_check_s3_cutoff(c, tok, lit_run)
                        } else {
                            slabs.ext_tracker.update_and_check(ext_mode, tok, lit_run)
                        };
                        if let Some(trig) = trig {
                            tok.pending_lit_run = lit_run;
                            tok.finalize_cmds();
                            lit_run = 0;
                            let mat_b = crate::sftok_ext::materialize_window_ring(
                                tok,
                                trig.start_cmd,
                                trig.start_lit,
                                trig.zero_dummy_win,
                            )?;
                            slabs.ext_kind = trig.kind;
                            slabs.ext_mat_bytes = mat_b;
                            tok.extinct = true;
                            tok.extinct_by_stored = false;
                            tok.tail_len = 0;
                            tok.tail_hashed = 0;
                            tok.tail_crc = crc32fast::Hasher::new();
                        }
                    }
                }
            } else {
                self.tables_opt(&mut b, t)?;
                if tok.extinct {
                    self.body_direct_u8::<true, false, false>(&mut b, tok)?;
                } else if use_s1_inline {
                    let (lr, sw) = self.body_tokens_ringfree_s1(&mut b, tok, lit_run, slabs)?;
                    lit_run = lr;
                    if !sw && !last {
                        let trig = if tok.prefix_len >= slabs.ext_tracker.clean_since + WINDOW {
                            Some(crate::sftok_ext::ExtTrigger {
                                start_cmd: slabs.ext_tracker.clean_cmd_idx,
                                start_lit: slabs.ext_tracker.clean_lit_idx,
                                zero_dummy_win: false,
                                kind: 1,
                            })
                        } else if let Some(c) = s3_cutoff {
                            slabs.ext_tracker.update_and_check_s3_cutoff(c, tok, lit_run)
                        } else {
                            None
                        };
                        if let Some(trig) = trig {
                            tok.pending_lit_run = lit_run;
                            tok.finalize_cmds();
                            lit_run = 0;
                            let mat_b = crate::sftok_ext::materialize_window_ring(
                                tok,
                                trig.start_cmd,
                                trig.start_lit,
                                trig.zero_dummy_win,
                            )?;
                            slabs.ext_kind = trig.kind;
                            slabs.ext_mat_bytes = mat_b;
                            tok.extinct = true;
                            tok.extinct_by_stored = false;
                            tok.tail_len = 0;
                            tok.tail_hashed = 0;
                            tok.tail_crc = crc32fast::Hasher::new();
                        }
                    }
                } else {
                    lit_run = self.body_tokens_ringfree::<USE_SLAB>(&mut b, tok, lit_run, slabs)?;
                    if !last && !matches!(ext_mode, RfExtMode::None) {
                        let trig = if let Some(c) = s3_cutoff {
                            slabs.ext_tracker.update_and_check_s3_cutoff(c, tok, lit_run)
                        } else {
                            slabs.ext_tracker.update_and_check(ext_mode, tok, lit_run)
                        };
                        if let Some(trig) = trig {
                            tok.pending_lit_run = lit_run;
                            tok.finalize_cmds();
                            lit_run = 0;
                            let mat_b = crate::sftok_ext::materialize_window_ring(
                                tok,
                                trig.start_cmd,
                                trig.start_lit,
                                trig.zero_dummy_win,
                            )?;
                            slabs.ext_kind = trig.kind;
                            slabs.ext_mat_bytes = mat_b;
                            tok.extinct = true;
                            tok.extinct_by_stored = false;
                            tok.tail_len = 0;
                            tok.tail_hashed = 0;
                            tok.tail_crc = crc32fast::Hasher::new();
                        }
                    }
                }
            }
            if last {
                b.align();
                tok.pending_lit_run = lit_run;
                tok.out_len = tok.prefix_len + tok.tail_len;
                tok.end_bitpos = b.bitpos();
                tok.finished = true;
                return Ok(());
            }
        }
    }

    /// `BridgePhi` probe body that switches cleanly to `RingFreeTok` past `probe_limit`
    /// if `window_is_concrete_early_exit` has not fired.
    #[inline(never)]
    fn body_tokens_probe(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
        probe_limit: usize,
    ) -> Result<(u32, bool), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        let rewind_at = ring.rewind_at;
        let mut o = ring.o;
        let base_total = ring.total_out;
        let mut written = 0usize;
        let buf = &mut ring.buf;
        let lits = &mut tok.lits;
        let cmds = &mut tok.cmds;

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

        let mut switched_extinct = false;
        let mut switched_rf = false;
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
                if o >= rewind_at {
                    if window_is_concrete_early_exit(&buf[o - WINDOW..o]) {
                        switched_extinct = true;
                        break false;
                    }
                    if base_total + written >= probe_limit {
                        switched_rf = true;
                        break false;
                    }
                    buf.copy_within(o - WINDOW..o, 0);
                    o = WINDOW;
                }
                let mut saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    lits.push(l);
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            lits.push(l);
                            buf[o] = l as u16;
                            o += 1;
                            written += 1;
                            lit_run += 1;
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
                        lits.push(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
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
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                if !match_copy_u16_l2(buf, o, dst, len) {
                    copy_match_u16_w5(buf, o, len, dst);
                }
                o += len;
                written += len;
                if lit_run > MAX_LIT_RUN {
                    lit_run = flush_lits(cmds, lit_run);
                }
                cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                if pos > in_end {
                    break false;
                }
                e = lit[(bb & LM) as usize];
                refill!();
                continue 'fast;
            }
        };

        bc &= 0xff;
        if switched_extinct {
            ensure_tail_cap(&mut tok.tail_buf, WINDOW + STRIPE + LIN_OUT_MARGIN);
            copy_window_u16_to_u8(&buf[o - WINDOW..o], &mut tok.tail_buf[..WINDOW]);
            ring.o = o;
            ring.total_out = base_total + written;
            tok.prefix_len = base_total + written;
            tok.pending_lit_run = lit_run;
            tok.finalize_cmds();
            tok.extinct = true;
            tok.extinct_by_stored = false;
            tok.tail_len = 0;
            tok.tail_hashed = 0;
            tok.tail_crc = crc32fast::Hasher::new();
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            self.body_direct_u8::<true, false, false>(b, tok)?;
            return Ok((0, false));
        }
        if switched_rf {
            ring.o = o;
            ring.total_out = base_total + written;
            tok.prefix_len = base_total + written;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, true));
        }
        if ended {
            ring.o = o;
            ring.total_out = base_total + written;
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            return Ok((lit_run, false));
        }
        loop {
            if o >= rewind_at {
                if window_is_concrete_early_exit(&buf[o - WINDOW..o]) {
                    ensure_tail_cap(&mut tok.tail_buf, WINDOW + STRIPE + LIN_OUT_MARGIN);
                    copy_window_u16_to_u8(&buf[o - WINDOW..o], &mut tok.tail_buf[..WINDOW]);
                    ring.o = o;
                    ring.total_out = base_total + written;
                    tok.prefix_len = base_total + written;
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    tok.extinct = true;
                    tok.extinct_by_stored = false;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    self.body_direct_u8::<true, false, false>(b, tok)?;
                    return Ok((0, false));
                }
                if base_total + written >= probe_limit {
                    ring.o = o;
                    ring.total_out = base_total + written;
                    tok.prefix_len = base_total + written;
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    return Ok((lit_run, true));
                }
                buf.copy_within(o - WINDOW..o, 0);
                o = WINDOW;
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
                let l = (e >> 16) as u8;
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                lits.push(l);
                buf[o] = l as u16;
                o += 1;
                written += 1;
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
            if dst == 0 || dst > o {
                return Err("distance too far back");
            }
            copy_match_u16_w5(buf, o, len, dst);
            o += len;
            written += len;
            if lit_run > MAX_LIT_RUN {
                lit_run = flush_lits(cmds, lit_run);
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
            lit_run = 0;
        }
        ring.o = o;
        ring.total_out = base_total + written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lit_run, false))
    }

    /// Ring-free `DirectPush` body with inline 1-scalar `clean_since` watermark and mid-block exit.
    #[inline(never)]
    fn body_tokens_ringfree_s1(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        mut lit_run: u32,
        slabs: &mut RfSlabs,
    ) -> Result<(u32, bool), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        if tok.lits.capacity() == 0 {
            tok.lits.reserve(131_072);
        }
        if tok.cmds.capacity() == 0 {
            tok.cmds.reserve(32_768);
        }
        let base_out = tok.prefix_len;
        let mut clean_abs = slabs.ext_tracker.clean_since;
        let mut clean_cmd = slabs.ext_tracker.clean_cmd_idx;
        let mut clean_lit = slabs.ext_tracker.clean_lit_idx;
        let mut ext_at = clean_abs + WINDOW;
        let mut written = 0usize;
        let mut switched_extinct = false;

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
        macro_rules! record_match {
            ($len:expr, $dst:expr) => {{
                let cur_abs = base_out + written;
                while lit_run > MAX_LIT_RUN {
                    let chunk = lit_run.min(MAX_LIT_ONLY);
                    tok.cmds.push(LIT_ONLY_TAG | chunk);
                    lit_run -= chunk;
                }
                tok.cmds.push((lit_run << 23) | ((($len - 3) as u32) << 15) | (($dst - 1) as u32));
                lit_run = 0;
                if cur_abs < clean_abs + $dst {
                    clean_abs = cur_abs + $len;
                    ext_at = clean_abs + WINDOW;
                    clean_cmd = tok.cmds.len();
                    clean_lit = tok.lits.len();
                }
                written += $len;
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
                if base_out + written >= ext_at {
                    switched_extinct = true;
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
                            tok.lits.push(l0);
                            tok.lits.push(l1);
                            tok.lits.push(l2);
                            written += 3;
                            lit_run += 3;
                            continue 'fast;
                        }
                        tok.lits.push(l0);
                        tok.lits.push(l1);
                        written += 2;
                        lit_run += 2;
                    } else {
                        tok.lits.push(l0);
                        written += 1;
                        lit_run += 1;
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
                        tok.lits.push(l);
                        written += 1;
                        lit_run += 1;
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
                        if pos >= in_end {
                            let mut tmp_b = Bits { inp, pos, bb, bc: bc & 0xff };
                            let c = d & 0x3f;
                            if tmp_b.bc < c {
                                tmp_b.refill()?;
                                if tmp_b.bc < c {
                                    return Err("input overrun");
                                }
                            }
                            tmp_b.bb >>= c;
                            tmp_b.bc -= c;
                            let sub_idx = ((d >> 16) & 0x7fff) as usize
                                + (tmp_b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                            let d2 = *dist.get(sub_idx).ok_or("invalid distance code")?;
                            if d2 & EXC != 0 {
                                return Err("invalid distance code");
                            }
                            let need = d2 & 0x3f;
                            if tmp_b.bc < need {
                                tmp_b.refill()?;
                                if tmp_b.bc < need {
                                    return Err("input overrun");
                                }
                            }
                            let sd = tmp_b.bb;
                            tmp_b.bb >>= need;
                            tmp_b.bc -= need;
                            let dst = (d2 >> 16) as usize + extra(sd, d2);
                            if dst == 0 || dst > WINDOW {
                                return Err("distance too far back");
                            }
                            record_match!(len, dst);
                            pos = tmp_b.pos;
                            bb = tmp_b.bb;
                            bc = tmp_b.bc;
                            if base_out + written >= ext_at {
                                switched_extinct = true;
                            }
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
                } else if (bc & 0xff) < 28 + 11 {
                    if pos >= in_end {
                        let mut tmp_b = Bits { inp, pos, bb, bc: bc & 0xff };
                        let need = d & 0x3f;
                        if tmp_b.bc < need {
                            tmp_b.refill()?;
                            if tmp_b.bc < need {
                                return Err("input overrun");
                            }
                        }
                        let sd = tmp_b.bb;
                        tmp_b.bb >>= need;
                        tmp_b.bc -= need;
                        let dst = (d >> 16) as usize + extra(sd, d);
                        if dst == 0 || dst > WINDOW {
                            return Err("distance too far back");
                        }
                        record_match!(len, dst);
                        pos = tmp_b.pos;
                        bb = tmp_b.bb;
                        bc = tmp_b.bc;
                        if base_out + written >= ext_at {
                            switched_extinct = true;
                        }
                        break false;
                    }
                    refill!();
                }
                let saved = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved, d);
                if dst == 0 || dst > WINDOW {
                    return Err("distance too far back");
                }
                record_match!(len, dst);
                if base_out + written >= ext_at {
                    switched_extinct = true;
                    break false;
                }
                if pos >= in_end {
                    break false;
                }
                e = lit[(bb & LM) as usize];
                refill!();
                continue 'fast;
            }
        };

        bc &= 0xff;
        if switched_extinct {
            tok.prefix_len = base_out + written;
            tok.pending_lit_run = lit_run;
            tok.finalize_cmds();
            let mat_b = crate::sftok_ext::materialize_window_ring(tok, clean_cmd, clean_lit, false)?;
            slabs.ext_kind = 1;
            slabs.ext_mat_bytes = mat_b;
            tok.extinct = true;
            tok.extinct_by_stored = false;
            tok.tail_len = 0;
            tok.tail_hashed = 0;
            tok.tail_crc = crc32fast::Hasher::new();
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            self.body_direct_u8::<true, false, false>(b, tok)?;
            return Ok((0, true));
        }

        if !ended {
            loop {
                if base_out + written >= ext_at {
                    tok.prefix_len = base_out + written;
                    tok.pending_lit_run = lit_run;
                    tok.finalize_cmds();
                    let mat_b =
                        crate::sftok_ext::materialize_window_ring(tok, clean_cmd, clean_lit, false)?;
                    slabs.ext_kind = 1;
                    slabs.ext_mat_bytes = mat_b;
                    tok.extinct = true;
                    tok.extinct_by_stored = false;
                    tok.tail_len = 0;
                    tok.tail_hashed = 0;
                    tok.tail_crc = crc32fast::Hasher::new();
                    b.pos = pos;
                    b.bb = bb;
                    b.bc = bc;
                    self.body_direct_u8::<true, false, false>(b, tok)?;
                    return Ok((0, true));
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
                    let l = (e >> 16) as u8;
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    tok.lits.push(l);
                    written += 1;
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
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                }
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
                let saved_d = bb;
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let dst = (d >> 16) as usize + extra(saved_d, d);
                if dst == 0 || dst > WINDOW {
                    return Err("distance too far back");
                }
                record_match!(len, dst);
            }
        }
        slabs.ext_tracker.clean_since = clean_abs;
        slabs.ext_tracker.clean_cmd_idx = clean_cmd;
        slabs.ext_tracker.clean_lit_idx = clean_lit;
        tok.prefix_len = base_out + written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok((lit_run, false))
    }

    #[inline(never)]
    fn body_tokens_ringfree<const USE_SLAB: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        mut lit_run: u32,
        slabs: &mut RfSlabs,
    ) -> Result<u32, Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

        if tok.lits.capacity() == 0 {
            tok.lits.reserve(131_072);
        }
        if tok.cmds.capacity() == 0 {
            tok.cmds.reserve(32_768);
        }
        if USE_SLAB {
            if slabs.lits.len() < RF_LIT_SLAB {
                slabs.lits.resize(RF_LIT_SLAB, 0);
            }
            if slabs.cmds.len() < RF_CMD_SLAB {
                slabs.cmds.resize(RF_CMD_SLAB, 0);
            }
        }
        let lit_slab: &mut [u8] = &mut slabs.lits;
        let cmd_slab: &mut [u32] = &mut slabs.cmds;
        let mut lp = 0usize;
        let mut cp = 0usize;
        let mut written = 0usize;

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
        macro_rules! push_lit {
            ($v:expr) => {{
                if USE_SLAB {
                    lit_slab[lp] = $v;
                    lp += 1;
                } else {
                    tok.lits.push($v);
                }
            }};
        }
        macro_rules! push_cmd {
            ($v:expr) => {{
                if USE_SLAB {
                    cmd_slab[cp] = $v;
                    cp += 1;
                } else {
                    tok.cmds.push($v);
                }
            }};
        }
        macro_rules! flush_lit_run {
            () => {{
                while lit_run > MAX_LIT_RUN {
                    let chunk = lit_run.min(MAX_LIT_ONLY);
                    if USE_SLAB && cp >= RF_CMD_SLAB - 2 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
                    }
                    push_cmd!(LIT_ONLY_TAG | chunk);
                    lit_run -= chunk;
                }
            }};
        }
        macro_rules! flush_all {
            () => {{
                if USE_SLAB {
                    if lp > 0 {
                        tok.lits.extend_from_slice(&lit_slab[..lp]);
                    }
                    if cp > 0 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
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
                if USE_SLAB {
                    if lp >= RF_LIT_SLAB - 8 {
                        tok.lits.extend_from_slice(&lit_slab[..lp]);
                        lp = 0;
                    }
                    if cp >= RF_CMD_SLAB - 4 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
                    }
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
                            if USE_SLAB {
                                lit_slab[lp] = l0;
                                lit_slab[lp + 1] = l1;
                                lit_slab[lp + 2] = l2;
                                lp += 3;
                            } else {
                                tok.lits.push(l0);
                                tok.lits.push(l1);
                                tok.lits.push(l2);
                            }
                            written += 3;
                            lit_run += 3;
                            if pos >= in_end {
                                break false;
                            }
                            refill!();
                            continue;
                        }
                        if USE_SLAB {
                            lit_slab[lp] = l0;
                            lit_slab[lp + 1] = l1;
                            lp += 2;
                        } else {
                            tok.lits.push(l0);
                            tok.lits.push(l1);
                        }
                        written += 2;
                        lit_run += 2;
                    } else {
                        push_lit!(l0);
                        written += 1;
                        lit_run += 1;
                    }
                }
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 {
                            break true;
                        }
                        flush_all!();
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
                        push_lit!(l);
                        written += 1;
                        lit_run += 1;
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
                        flush_all!();
                        return Err("invalid literal/length code");
                    }
                }
                let len = ((e >> 16) as usize + extra_fast(saved, e)).min(258);
                let mut d = dist[(bb & DM) as usize];
                if d & EXC != 0 {
                    if d & SUB == 0 {
                        flush_all!();
                        return Err("invalid distance code");
                    }
                    if (bc & 0xff) < 28 + 11 {
                        if pos >= in_end {
                            let mut tmp_b = Bits { inp, pos, bb, bc: bc & 0xff };
                            let c = d & 0x3f;
                            if tmp_b.bc < c {
                                tmp_b.refill()?;
                                if tmp_b.bc < c {
                                    flush_all!();
                                    return Err("input overrun");
                                }
                            }
                            tmp_b.bb >>= c;
                            tmp_b.bc -= c;
                            let sub_idx = ((d >> 16) & 0x7fff) as usize
                                + (tmp_b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                            let d2 = *dist.get(sub_idx).ok_or("invalid distance code")?;
                            if d2 & EXC != 0 {
                                flush_all!();
                                return Err("invalid distance code");
                            }
                            let need = d2 & 0x3f;
                            if tmp_b.bc < need {
                                tmp_b.refill()?;
                                if tmp_b.bc < need {
                                    flush_all!();
                                    return Err("input overrun");
                                }
                            }
                            let sd = tmp_b.bb;
                            tmp_b.bb >>= need;
                            tmp_b.bc -= need;
                            let dst = (d2 >> 16) as usize + extra(sd, d2);
                            if dst == 0 || dst > WINDOW {
                                flush_all!();
                                return Err("distance too far back");
                            }
                            flush_lit_run!();
                            push_cmd!((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                            lit_run = 0;
                            written += len;
                            pos = tmp_b.pos;
                            bb = tmp_b.bb;
                            bc = tmp_b.bc;
                            break false;
                        }
                        refill!();
                    }
                    consume!(DB);
                    let sub_idx = ((d >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                    d = *dist.get(sub_idx).ok_or("invalid distance code")?;
                    if d & EXC != 0 {
                        flush_all!();
                        return Err("invalid distance code");
                    }
                } else if (bc & 0xff) < 28 + 11 {
                    if pos >= in_end {
                        let mut tmp_b = Bits { inp, pos, bb, bc: bc & 0xff };
                        let need = d & 0x3f;
                        if tmp_b.bc < need {
                            tmp_b.refill()?;
                            if tmp_b.bc < need {
                                flush_all!();
                                return Err("input overrun");
                            }
                        }
                        let sd = tmp_b.bb;
                        tmp_b.bb >>= need;
                        tmp_b.bc -= need;
                        let dst = (d >> 16) as usize + extra(sd, d);
                        if dst == 0 || dst > WINDOW {
                            flush_all!();
                            return Err("distance too far back");
                        }
                        flush_lit_run!();
                        push_cmd!((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                        lit_run = 0;
                        written += len;
                        pos = tmp_b.pos;
                        bb = tmp_b.bb;
                        bc = tmp_b.bc;
                        break false;
                    }
                    refill!();
                }
                let saved_d = bb;
                consume!(d);
                let dst = (d >> 16) as usize + extra_fast(saved_d, d);
                if dst == 0 || dst > WINDOW {
                    flush_all!();
                    return Err("distance too far back");
                }
                if lit_run > MAX_LIT_RUN {
                    flush_lit_run!();
                }
                push_cmd!((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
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

        bc &= 0xff;
        if !ended {
            loop {
                if USE_SLAB {
                    if lp >= RF_LIT_SLAB - 8 {
                        tok.lits.extend_from_slice(&lit_slab[..lp]);
                        lp = 0;
                    }
                    if cp >= RF_CMD_SLAB - 4 {
                        tok.cmds.extend_from_slice(&cmd_slab[..cp]);
                        cp = 0;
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
                    let sub_idx = ((e >> 16) & 0x7fff) as usize
                        + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                    e = *lit.get(sub_idx).ok_or("invalid literal/length code")?;
                }
                if e & LIT != 0 {
                    let l = (e >> 16) as u8;
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    push_lit!(l);
                    written += 1;
                    lit_run += 1;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        bb >>= e & 0x3f;
                        bc -= e & 0xff;
                        break;
                    }
                    flush_all!();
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
                    flush_all!();
                    return Err("invalid distance code");
                }
                let saved_d = bb;
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                let dst = (d >> 16) as usize + extra(saved_d, d);
                if dst == 0 || dst > WINDOW {
                    flush_all!();
                    return Err("distance too far back");
                }
                if lit_run > MAX_LIT_RUN {
                    flush_lit_run!();
                }
                push_cmd!((lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32));
                lit_run = 0;
                written += len;
            }
        }
        flush_all!();
        tok.prefix_len += written;
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        Ok(lit_run)
    }
}

#[cfg(test)]
mod sftok_tests {
    use super::*;
    use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};

    #[test]
    fn advance_window_short_and_full_history() {
        let mut prev = [0u8; WINDOW];
        let mut dst = [0u8; WINDOW];
        let h1 = advance_window(&prev, 0, &[1u8; 10], &mut dst);
        assert_eq!(h1, 10);
        assert_eq!(&dst[WINDOW - 10..WINDOW], &[1u8; 10]);
        prev = dst;
        let h2 = advance_window(&prev, h1, &[], &mut dst);
        assert_eq!(h2, 10);
        assert_eq!(&dst[WINDOW - 10..WINDOW], &[1u8; 10]);
        let h3 = advance_window(&prev, h1, &[2u8; 20], &mut dst);
        assert_eq!(h3, 30);
        assert_eq!(&dst[WINDOW - 30..WINDOW - 20], &[1u8; 10]);
        assert_eq!(&dst[WINDOW - 20..WINDOW], &[2u8; 20]);
        let big: Vec<u8> = (0..40_000).map(|i| (i % 251) as u8).collect();
        prev = dst;
        let h4 = advance_window(&prev, h3, &big, &mut dst);
        assert_eq!(h4, WINDOW);
        assert_eq!(&dst[..], &big[40_000 - WINDOW..]);
        let mut p2 = [0u8; WINDOW];
        for (i, b) in p2.iter_mut().enumerate() {
            *b = (i % 199) as u8;
        }
        let tail = vec![7u8; 1000];
        let h5 = advance_window(&p2, WINDOW, &tail, &mut dst);
        assert_eq!(h5, WINDOW);
        assert_eq!(&dst[..WINDOW - 1000], &p2[1000..]);
        assert_eq!(&dst[WINDOW - 1000..], &tail[..]);
    }

    #[test]
    fn ringfree_matches_bridge_on_long_lit_runs_and_stored_blocks() {
        let mut raw = Vec::new();
        let mut s = 0x1234_5678_9abc_def0u64;
        for _ in 0..40_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            raw.push((s & 0xff) as u8);
        }
        let deflate_l0 = miniz_oxide::deflate::compress_to_vec(&raw, 0);
        let deflate_l6 = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        for (tag, def) in [("l0_stored", deflate_l0), ("l6_dyn", deflate_l6)] {
            let gz = wrap_gzip(&def, &raw, &GzipOpts::default());
            let padded = upigz_w5_candidate::pad_input(&gz);
            let body = 10usize;
            let raw_end = gz.len() - 8;
            let mut dec_b = TokenDecoder::default();
            let mut dec_d = TokenDecoder::default();
            let mut dec_s = TokenDecoder::default();
            let mut tok_b = TokenStream::default();
            let mut tok_d = TokenStream::default();
            let mut tok_s = TokenStream::default();
            let mut ring = RingLinear::new(RewindSize::R192K);
            let mut phi = vec![0u16; WINDOW].try_into().unwrap();
            let mut slabs = RfSlabs::default();

            dec_b.run_start::<true, true, false>(&padded, raw_end, (body as u64) * 8, u64::MAX, &mut tok_b, &mut ring, &mut phi).unwrap();
            dec_d.run_start_ringfree::<false>(&padded, raw_end, (body as u64) * 8, u64::MAX, &mut tok_d, &mut slabs).unwrap();
            dec_s.run_start_ringfree::<true>(&padded, raw_end, (body as u64) * 8, u64::MAX, &mut tok_s, &mut slabs).unwrap();

            assert_eq!(tok_b.out_len, raw.len(), "{tag} bridge len");
            assert_eq!(tok_d.out_len, raw.len(), "{tag} rf_direct len");
            assert_eq!(tok_s.out_len, raw.len(), "{tag} rf_slab len");
            assert_eq!(tok_b.extinct_by_stored, tok_d.extinct_by_stored, "{tag} stored extinct direct");
            assert_eq!(tok_b.extinct_by_stored, tok_s.extinct_by_stored, "{tag} stored extinct slab");
            assert_eq!(tok_d.end_bitpos, tok_b.end_bitpos, "{tag} end_bitpos");
            assert_eq!(tok_s.end_bitpos, tok_b.end_bitpos, "{tag} end_bitpos");
            assert!(tok_d.ringfree && tok_s.ringfree && !tok_b.ringfree);

            if !tok_d.extinct {
                tok_d.finalize_cmds();
                tok_s.finalize_cmds();
                let win = [0u8; WINDOW];
                let mut out_d = vec![0u8; tok_d.prefix_len];
                let mut out_s = vec![0u8; tok_s.prefix_len];
                let cd = replay_prefix_bce_crc_stripe::<true, true>(&tok_d, &win, 0, &mut out_d).unwrap();
                let cs = replay_prefix_bce_crc_stripe::<true, true>(&tok_s, &win, 0, &mut out_s).unwrap();
                assert_eq!(out_d, raw, "{tag} direct bytes");
                assert_eq!(out_s, raw, "{tag} slab bytes");
                assert_eq!(cd, cs, "{tag} crc");
            } else {
                assert_eq!(tok_d.tail_bytes(), &raw[..], "{tag} direct stored tail");
                assert_eq!(tok_s.tail_bytes(), &raw[..], "{tag} slab stored tail");
            }
        }
    }

    #[test]
    fn ringfree_rejects_short_history_invalid_distance() {
        let mut tok = TokenStream::default();
        tok.ringfree = true;
        tok.lits.push(b'A');
        tok.cmds.push((1u32 << 23) | (0u32 << 15) | (4u32)); // lit_run=1, len=3, dist=5
        tok.prefix_len = 4;
        tok.finalize_cmds();
        let win = [0u8; WINDOW];
        let mut out = vec![0u8; 4];
        let res = replay_prefix_bce_crc_stripe::<true, true>(&tok, &win, 0, &mut out);
        assert!(res.is_err(), "expected distance too far back error");
    }
}
