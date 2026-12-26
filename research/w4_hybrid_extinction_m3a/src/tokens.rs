//! Wave 4 M3a-lin tokens with:
//! - Mechanism 6A (`EXT = true`): Zero-per-symbol rewind-time extinction switch (`rws192`:
//!   early-exit vectorized bitwise-OR scan at `RingLinear` rewind + O(1) trigger on stored
//!   block >= 32 KiB) switching mid-block to 1-pass direct `u8` decode + stripe-fused CRC-32.
//! - Mechanism 6B (`SLICE = true`): L1-resident slice-backed token constructor eliminating
//!   per-literal `lits.push` and per-match `cmds.push` capacity/grow checks inside `'fast`.
//! - Baseline (`EXT = false, SLICE = false`): exact match to `ca4c8a7`'s `m3a_lin_composed`.
//!
//! Zero `unsafe` (`#![forbid(unsafe_code)]`).

use crate::fast_tables::{
    build_opt, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    SUB,
};

pub const WINDOW: usize = 32768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322 margin
pub const STRIPE: usize = 65536;

/// L1-resident staging sizes for Mechanism 6B (`SLICE = true`).
pub const LIT_BATCH: usize = 512;
pub const CMD_BATCH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewindSize {
    R160K,
    R192K,
}

impl Default for RewindSize {
    fn default() -> Self {
        RewindSize::R192K
    }
}

impl RewindSize {
    pub const fn rewind_at(self) -> usize {
        match self {
            RewindSize::R160K => WINDOW + 48 * 1024 - LIN_OUT_MARGIN,
            RewindSize::R192K => WINDOW + 64 * 1024 - LIN_OUT_MARGIN,
        }
    }

    pub const fn buf_bytes(self) -> usize {
        (self.rewind_at() + LIN_OUT_MARGIN) * std::mem::size_of::<u16>()
    }
}

pub const LIT_ONLY_TAG: u32 = 511 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

/// Early-exit vectorized bitwise-OR scan over the 32 KiB `u16` window.
/// Returns `true` iff every entry `v` in `win` satisfies `(v & 0xFF00) == 0` (i.e. `v < 256`).
///
/// On non-dying streams where markers populate the window, bails out after the first 64 `u16`
/// block containing any marker (~15-30 instructions). On dying streams right after extinction,
/// folds all 32,768 `u16` entries with 4 independent accumulators.
#[inline]
pub fn window_is_concrete_early_exit(win: &[u16]) -> bool {
    let mut chunks = win.chunks_exact(64);
    for c in &mut chunks {
        let mut a0 = 0u64;
        let mut a1 = 0u64;
        let mut a2 = 0u64;
        let mut a3 = 0u64;
        let mut i = 0usize;
        while i < 64 {
            a0 |= (c[i] as u64)
                | ((c[i + 1] as u64) << 16)
                | ((c[i + 2] as u64) << 32)
                | ((c[i + 3] as u64) << 48);
            a1 |= (c[i + 4] as u64)
                | ((c[i + 5] as u64) << 16)
                | ((c[i + 6] as u64) << 32)
                | ((c[i + 7] as u64) << 48);
            a2 |= (c[i + 8] as u64)
                | ((c[i + 9] as u64) << 16)
                | ((c[i + 10] as u64) << 32)
                | ((c[i + 11] as u64) << 48);
            a3 |= (c[i + 12] as u64)
                | ((c[i + 13] as u64) << 16)
                | ((c[i + 14] as u64) << 32)
                | ((c[i + 15] as u64) << 48);
            i += 16;
        }
        if ((a0 | a1 | a2 | a3) & 0xFF00_FF00_FF00_FF00) != 0 {
            return false;
        }
    }
    let mut rem = 0u16;
    for &v in chunks.remainder() {
        rem |= v;
    }
    (rem & 0xFF00) == 0
}

#[derive(Default)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    pub cmds: Vec<u32>,
    /// Length of the speculative token prefix (`out[0..prefix_len]`).
    /// Equals `out_len` whenever `!extinct`.
    pub prefix_len: usize,
    /// Total output bytes for the chunk (`prefix_len + tail_len`).
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    pub pending_lit_run: u32,

    // --- Mechanism 6A (Direct-After-Death) state ---
    pub extinct: bool,
    pub extinct_by_stored: bool,
    /// Concrete tail buffer. When `extinct == true`:
    /// - `tail_buf[..WINDOW]` is the 32 KiB concrete window at position `prefix_len`
    ///   (unused when `prefix_len == 0` because a stored block `>= WINDOW` overwrote it).
    /// - `tail_buf[WINDOW..WINDOW + tail_len]` holds all concrete tail bytes.
    /// High-water length is preserved across `clear()` for zero-memset steady-state reuse.
    pub tail_buf: Vec<u8>,
    pub tail_len: usize,
    pub tail_hashed: usize,
    pub tail_crc: crc32fast::Hasher,
}

impl TokenStream {
    pub fn clear(&mut self) {
        self.lits.clear();
        self.cmds.clear();
        self.prefix_len = 0;
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.pending_lit_run = 0;
        self.extinct = false;
        self.extinct_by_stored = false;
        self.tail_len = 0;
        self.tail_hashed = 0;
        self.tail_crc = crc32fast::Hasher::new();
    }

    pub fn tok_bytes(&self) -> usize {
        self.lits.len() + self.cmds.len() * 4
    }

    #[inline]
    pub fn tail_bytes(&self) -> &[u8] {
        &self.tail_buf[WINDOW..WINDOW + self.tail_len]
    }

    #[inline]
    pub fn finalize_cmds(&mut self) {
        if self.pending_lit_run > 0 {
            let rem = flush_lits(&mut self.cmds, self.pending_lit_run);
            if rem > 0 {
                self.cmds.push(LIT_ONLY_TAG | rem);
            }
            self.pending_lit_run = 0;
        }
    }

    /// Finalize the incremental CRC-32 covering `tail_buf[WINDOW..WINDOW + tail_len]`.
    /// Call only once the chunk is committed (after any FP-recovery continuations).
    #[inline]
    pub fn finalize_tail_crc(&mut self) -> u32 {
        if self.tail_hashed < self.tail_len {
            let start = WINDOW + self.tail_hashed;
            let end = WINDOW + self.tail_len;
            self.tail_crc.update(&self.tail_buf[start..end]);
            self.tail_hashed = self.tail_len;
        }
        std::mem::take(&mut self.tail_crc).finalize()
    }
}

#[inline(always)]
fn flush_lits(cmds: &mut Vec<u32>, mut lit_run: u32) -> u32 {
    while lit_run > MAX_LIT_RUN {
        let n = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | n);
        lit_run -= n;
    }
    lit_run
}

#[inline]
fn ensure_tail_cap(buf: &mut Vec<u8>, need: usize) {
    if buf.len() < need {
        let grown = if buf.is_empty() {
            need.max(256 * 1024 + WINDOW + LIN_OUT_MARGIN)
        } else {
            (buf.len() + buf.len() / 2).max(need + 65536)
        };
        let aligned = (grown + 4095) & !4095;
        buf.resize(aligned, 0);
    }
}

pub struct RingLinear {
    buf: Vec<u16>,
    rewind_at: usize,
    o: usize,
    total_out: usize,
}

impl RingLinear {
    pub fn new(rewind: RewindSize) -> Self {
        let rewind_at = rewind.rewind_at();
        Self {
            buf: vec![0u16; rewind_at + LIN_OUT_MARGIN],
            rewind_at,
            o: WINDOW,
            total_out: 0,
        }
    }

    pub fn reset(&mut self) {
        for (i, v) in self.buf[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        self.o = WINDOW;
        self.total_out = 0;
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

    pub fn is_empty(&self) -> bool {
        self.total_out == 0
    }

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
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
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
    let lo = ((e >> 8) & 0xf) as u32;
    let hi = e & 0x3f;
    ((saved >> lo) & ((1u64 << hi.wrapping_sub(lo)) - 1)) as usize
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
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
}

impl Default for TokenDecoder {
    fn default() -> Self {
        Self {
            lit: vec![INVALID; LIT_ENOUGH].try_into().unwrap(),
            dist: vec![INVALID; DIST_ENOUGH].try_into().unwrap(),
        }
    }
}

impl TokenDecoder {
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
                l[0..=143].fill(8);
                l[144..=255].fill(9);
                l[256..=279].fill(7);
                l[280..=287].fill(8);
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

    pub fn run_start<const EXT: bool, const SLICE: bool>(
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
        self.run_inner::<EXT, SLICE>(inp, bitpos, stop_bitpos, tok, ring, phi)
    }

    pub fn run_continue<const EXT: bool, const SLICE: bool>(
        &mut self,
        inp: &[u8],
        stop_bitpos: u64,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        phi: &mut [u16; WINDOW],
    ) -> Result<(), Err> {
        let bp = tok.end_bitpos;
        self.run_inner::<EXT, SLICE>(inp, bp, stop_bitpos, tok, ring, phi)
    }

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

    fn run_inner<const EXT: bool, const SLICE: bool>(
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
                let src = self.read_stored(&mut b)?;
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
                    self.body_direct_u8(&mut b, tok)?;
                } else {
                    lit_run = self.body_tokens::<EXT, SLICE>(&mut b, tok, ring, lit_run)?;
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

    /// 1-pass direct `u8` decoder with safe 32-byte AVX2 copies and stripe-fused CRC-32.
    /// Precondition: `tok.extinct == true`, `tok.tail_buf[..WINDOW + tok.tail_len]` holds valid
    /// concrete bytes (either from window transition at `prefix_len >= WINDOW`, or from a stored
    /// block `>= WINDOW`).
    #[inline(never)]
    fn body_direct_u8(&self, b: &mut Bits<'_>, tok: &mut TokenStream) -> Result<(), Err> {
        const COPY_WIN: usize = 288;
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;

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
                let out = &mut tok.tail_buf;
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
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                e = lit[(bb & LM) as usize];
                refill!();
                let s = o - dst;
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
                                let sa: &[u8; 8] =
                                    hist[s + filled..s + filled + 8].try_into().unwrap();
                                let da: &mut [u8; 8] =
                                    (&mut dest[filled..filled + 8]).try_into().unwrap();
                                *da = *sa;
                            } else if filled >= dist_usize(dst) {
                                let (l, r) = dest.split_at_mut(filled);
                                let sa: &[u8; 8] =
                                    l[filled - dst..filled - dst + 8].try_into().unwrap();
                                let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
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
                    copy_match_u8(out, o, len, dst);
                }
                o += len;
                let cur_tail = o - WINDOW;
                if cur_tail - tail_hashed >= STRIPE {
                    tail_crc.update(&out[WINDOW + tail_hashed..o]);
                    tail_hashed = cur_tail;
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
                if dst == 0 || dst > o {
                    return Err("distance too far back");
                }
                copy_match_u8(&mut tok.tail_buf, o, len, dst);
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
    fn body_tokens<const EXT: bool, const SLICE: bool>(
        &self,
        b: &mut Bits<'_>,
        tok: &mut TokenStream,
        ring: &mut RingLinear,
        mut lit_run: u32,
    ) -> Result<u32, Err> {
        const COPY_WIN: usize = 288;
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

        // 6B L1-resident staging slices (compiled out completely when SLICE == false).
        let mut lits_buf = [0u8; LIT_BATCH];
        let mut cmds_buf = [0u32; CMD_BATCH];
        let mut lp = 0usize;
        let mut cp = 0usize;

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
            ($l:expr) => {{
                if SLICE {
                    lits_buf[lp] = $l;
                    lp += 1;
                } else {
                    lits.push($l);
                }
            }};
        }
        macro_rules! flush_staged {
            () => {{
                if SLICE {
                    if lp > 0 {
                        lits.extend_from_slice(&lits_buf[..lp]);
                    }
                    if cp > 0 {
                        cmds.extend_from_slice(&cmds_buf[..cp]);
                    }
                }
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
                if SLICE {
                    if lp >= LIT_BATCH - 4 {
                        lits.extend_from_slice(&lits_buf[..lp]);
                        lp = 0;
                    }
                    if cp >= CMD_BATCH - 2 {
                        cmds.extend_from_slice(&cmds_buf[..cp]);
                        cp = 0;
                    }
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
                    push_lit!(l);
                    buf[o] = l as u16;
                    o += 1;
                    written += 1;
                    lit_run += 1;
                    if e & LIT != 0 {
                        let l = (e >> 16) as u8;
                        e = lit[(bb & LM) as usize];
                        saved = bb;
                        consume!(e);
                        push_lit!(l);
                        buf[o] = l as u16;
                        o += 1;
                        written += 1;
                        lit_run += 1;
                        if e & LIT != 0 {
                            let l = (e >> 16) as u8;
                            e = lit[(bb & LM) as usize];
                            refill!();
                            push_lit!(l);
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
                        push_lit!(l);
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
                e = lit[(bb & LM) as usize];
                refill!();
                let s = o - dst;
                let (hist, tail) = buf.split_at_mut(o);
                if let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u16; COPY_WIN]>::try_from(sl).ok())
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
                o += len;
                written += len;
                if lit_run > MAX_LIT_RUN {
                    if SLICE && cp > 0 {
                        cmds.extend_from_slice(&cmds_buf[..cp]);
                        cp = 0;
                    }
                    lit_run = flush_lits(cmds, lit_run);
                }
                let cmd = (lit_run << 23) | (((len - 3) as u32) << 15) | ((dst - 1) as u32);
                if SLICE {
                    cmds_buf[cp] = cmd;
                    cp += 1;
                } else {
                    cmds.push(cmd);
                }
                lit_run = 0;
                continue 'fast;
            }
        };

        flush_staged!();
        bc &= 0xff;
        if EXT && switched_extinct {
            // Transition mid-block to 1-pass direct `u8` decode + stripe-fused CRC-32!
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
            self.body_direct_u8(b, tok)?;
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
                    self.body_direct_u8(b, tok)?;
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
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                let l = (e >> 16) as u8;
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
            for t in o..o + len {
                buf[t] = buf[t - dst];
            }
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

#[inline(always)]
fn dist_usize(x: usize) -> usize {
    x
}

pub fn resolve_phi_valid(
    phi: &[u16; WINDOW],
    prev: &[u8; WINDOW],
    hist_len: usize,
    chunk_out_len: usize,
    next: &mut [u8; WINDOW],
) -> usize {
    let new_hist = (hist_len + chunk_out_len).min(WINDOW);
    let start = WINDOW - new_hist;
    for i in start..WINDOW {
        let v = phi[i];
        next[i] = if v < 256 {
            v as u8
        } else {
            prev[(v - 256) as usize]
        };
    }
    new_hist
}

#[inline(always)]
fn copy_match_u8(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let s = o - dist;
    if dist >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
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
        copy_match_u8(out, o, len, dist);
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
/// Identical to `integration_candidate::m3a::tokens::replay_u8_fast_bce_direct_crc_stripe`.
#[inline(never)]
pub fn replay_prefix_bce_crc_stripe(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let out_len = tok.prefix_len;
    if out_len == 0 {
        if !tok.lits.is_empty() || !tok.cmds.is_empty() {
            return Err("token stream length mismatch");
        }
        return Ok(0);
    }
    if out.len() < out_len {
        return Err("output overrun");
    }
    let out = &mut out[..out_len];
    const COPY_WIN: usize = 288;
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let lits = &tok.lits;
    let lits_len = lits.len();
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

    if out_len > LIN_OUT_MARGIN && lits_len >= 8 {
        let out_safe = out_len - LIN_OUT_MARGIN;
        let lits_safe = lits_len - 8;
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
                let s = o - dist;
                let (hist, tail) = out.split_at_mut(o);
                let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                else {
                    copy_match_u8(out, o, len, dist);
                    o += len;
                    continue;
                };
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
                                    let sa: &[u8; 32] =
                                        hist[s + filled..s + filled + 32].try_into().unwrap();
                                    let da: &mut [u8; 32] =
                                        (&mut dest[filled..filled + 32]).try_into().unwrap();
                                    *da = *sa;
                                } else if filled >= dist {
                                    let (l, r) = dest.split_at_mut(filled);
                                    let sa: &[u8; 32] =
                                        l[filled - dist..filled - dist + 32].try_into().unwrap();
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
                            let sa: &[u8; 8] =
                                hist[s + filled..s + filled + 8].try_into().unwrap();
                            let da: &mut [u8; 8] =
                                (&mut dest[filled..filled + 8]).try_into().unwrap();
                            *da = *sa;
                        } else if filled >= dist {
                            let (l, r) = dest.split_at_mut(filled);
                            let sa: &[u8; 8] =
                                l[filled - dist..filled - dist + 8].try_into().unwrap();
                            let da: &mut [u8; 8] = (&mut r[..8]).try_into().unwrap();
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
                o += len;
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
                lp += n;
                o += n;
            }
            if o - hashed >= STRIPE {
                h.update(&out[hashed..o]);
                hashed = o;
            }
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
            if dist <= o {
                copy_match_u8(out, o, len, dist);
            } else {
                copy_match_with_window(window, hist_len, out, o, len, dist)?;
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
    if hashed < o {
        h.update(&out[hashed..o]);
    }
    Ok(h.finalize())
}
