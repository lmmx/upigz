//! Single-source tagless-final operation vocabulary (`ReplayOps`), generic 3-zone
//! replay kernel (`replay_tokens_generic`), and four interpreters:
//!
//! 1. `FastInterp` — executable uninstrumented fast path (zero cost fields, zero-cost
//!    monomorphized `#[inline(always)]` hooks, W6 L2 two-tier match copy + 8-byte padded
//!    literal copy + stripe-fused CRC-32).
//! 2. `RefByteInterp` — simple reference byte-by-byte interpreter mirroring Lean's
//!    `replayTokens` / `instReplayAlgRef`.
//! 3. `CountingInterp<Inner>` — tagless-final product combinator wrapping ANY `ReplayOps`
//!    interpreter (`RefByteInterp` or `FastInterp`) to emit exact `ReplayCost` ticks in the
//!    same step as execution (eliminating a separate hand-written distillate decoder).
//! 4. `CostOnlyInterp` — `ReplayOps` interpreter executing `replay_tokens_generic` with zero
//!    literal/output byte accesses (validating bounds and ticking `ReplayCost`), alongside
//!    `replay_cost_only_abstract` which avoids allocating any output slice at all.

use crate::baseline_w6::{copy_match_u8_base, copy_match_with_window};
use crate::l2_copy::match_copy_u8_l2;
use crate::tokens::{Err, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, STRIPE, WINDOW};

/// Exact 8-field resource distillate mirroring `Upigz.SingleSourceCost.ReplayCost`
/// field-for-field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayCost {
    pub lit_bytes: u64,
    pub match_copies: u64,
    pub match_bytes: u64,
    pub long_match_copies: u64,
    pub overlap_match_copies: u64,
    pub token_cmds: u64,
    pub sentinel_cmds: u64,
    pub output_bytes: u64,
}

impl ReplayCost {
    #[inline(always)]
    pub fn tick_lit_only(&mut self, k: usize) {
        let k = k as u64;
        self.lit_bytes += k;
        self.token_cmds += 1;
        self.sentinel_cmds += 1;
        self.output_bytes += k;
    }

    #[inline(always)]
    pub fn tick_match_cmd(&mut self, lit_run: usize, len: usize, dist: usize) {
        let lr = lit_run as u64;
        let ln = len as u64;
        self.lit_bytes += lr;
        self.match_copies += 1;
        self.match_bytes += ln;
        if len >= 32 {
            self.long_match_copies += 1;
        }
        if dist < len {
            self.overlap_match_copies += 1;
        }
        self.token_cmds += 1;
        self.output_bytes += lr + ln;
    }

    /// Prefix tick when a match command's literals succeeded but distance validation failed
    /// (mirrors `instReplayAlgCost` in `SingleSourceCost.lean`).
    #[inline(always)]
    pub fn tick_lit_run(&mut self, lit_run: usize) {
        let lr = lit_run as u64;
        self.lit_bytes += lr;
        self.output_bytes += lr;
    }
}

/// Static resource distillate computed directly from packed `cmds` (exact Rust mirror of
/// Lean `tokenReplayDistillate (words.map unpackCmd)`).
pub fn static_token_distillate(cmds: &[u32]) -> ReplayCost {
    let mut c = ReplayCost::default();
    for &cmd in cmds {
        if cmd >= LIT_ONLY_TAG {
            c.tick_lit_only((cmd & MAX_LIT_ONLY) as usize);
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            c.tick_match_cmd(lit_run, len, dist);
        }
    }
    c
}

/// Shared tagless-final operation vocabulary for split-lane token replay.
///
/// The control flow (3-zone staging, command unpacking, bounds/margin checks, stripe
/// scheduling, and final exact-length verification) is written ONCE in
/// `replay_tokens_generic`. Swapping `O: ReplayOps` changes only how primitive steps
/// execute and whether cost ticks are emitted.
pub trait ReplayOps {
    fn on_lit_only(&mut self, n: usize);
    fn on_match_cmd(&mut self, lit_run: usize, len: usize, dist: usize);
    fn on_match_dist_fail(&mut self, lit_run: usize);

    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize);
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize);

    fn copy_match_window(
        &mut self,
        window: &[u8; WINDOW],
        hist_len: usize,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err>;

    fn copy_match_hot(&mut self, out: &mut [u8], o: usize, len: usize, dist: usize);

    fn copy_match_tail(
        &mut self,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err>;

    fn crc_update(&mut self, data: &[u8]);
    fn crc_finalize(&mut self) -> u32;
}

/// **Single-Source Generic Token Replay Kernel.**
///
/// Written ONCE against `ReplayOps`. Monomorphizing with `FastInterp` compiles away all
/// cost hooks into zero instructions; wrapping with `CountingInterp` yields an exact
/// resource-counting interpreter executing the exact same control flow.
#[inline(always)]
pub fn replay_tokens_generic<O: ReplayOps, const PAD_LITS: bool>(
    ops: &mut O,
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

    // Zone 1: window-straddling prefix (`o < WINDOW`)
    while ci < cmds.len() && o < WINDOW {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            ops.copy_lits_exact(lits, lp, out, o, n);
            ops.on_lit_only(n);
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
                ops.copy_lits_exact(lits, lp, out, o, lit_run);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                ops.on_match_dist_fail(lit_run);
                return Err("token stream length mismatch");
            }
            if let Err(e) = ops.copy_match_window(window, hist_len, out, o, len, dist) {
                ops.on_match_dist_fail(lit_run);
                return Err(e);
            }
            ops.on_match_cmd(lit_run, len, dist);
            o += len;
        }
        if o - hashed >= STRIPE {
            ops.crc_update(&out[hashed..o]);
            hashed = o;
        }
    }

    // Zone 2: margin-guarded hot loop (`o >= WINDOW`, `o <= out_safe`, `lp <= lits_safe`)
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
                    if !PAD_LITS && lp + lit_run > lits_len {
                        return Err("token stream length mismatch");
                    }
                    ops.copy_lits_fast8(lits, lp, out, o, lit_run);
                } else {
                    if o + lit_run > out_safe || lp + lit_run > lits_len {
                        ci -= 1;
                        break;
                    }
                    ops.copy_lits_exact(lits, lp, out, o, lit_run);
                }
                lp += lit_run;
                o += lit_run;
                ops.copy_match_hot(out, o, len, dist);
                ops.on_match_cmd(lit_run, len, dist);
                o += len;
                if o - hashed >= STRIPE {
                    ops.crc_update(&out[hashed..o]);
                    hashed = o;
                }
            } else {
                let n = (cmd & MAX_LIT_ONLY) as usize;
                if lp + n > lits_len || o + n > out_len {
                    return Err("token stream length mismatch");
                }
                ops.copy_lits_exact(lits, lp, out, o, n);
                ops.on_lit_only(n);
                lp += n;
                o += n;
                if o - hashed >= STRIPE {
                    ops.crc_update(&out[hashed..o]);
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

    // Zone 3: exact tail
    while ci < cmds.len() {
        let cmd = cmds[ci];
        ci += 1;
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return Err("token stream length mismatch");
            }
            ops.copy_lits_exact(lits, lp, out, o, n);
            ops.on_lit_only(n);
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
                ops.copy_lits_exact(lits, lp, out, o, lit_run);
                lp += lit_run;
                o += lit_run;
            }
            if o + len > out_len {
                ops.on_match_dist_fail(lit_run);
                return Err("token stream length mismatch");
            }
            if o < WINDOW {
                if let Err(e) = ops.copy_match_window(window, hist_len, out, o, len, dist) {
                    ops.on_match_dist_fail(lit_run);
                    return Err(e);
                }
            } else if let Err(e) = ops.copy_match_tail(out, o, len, dist) {
                ops.on_match_dist_fail(lit_run);
                return Err(e);
            }
            ops.on_match_cmd(lit_run, len, dist);
            o += len;
        }
        if o - hashed >= STRIPE {
            ops.crc_update(&out[hashed..o]);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < out_len {
        ops.crc_update(&out[hashed..out_len]);
    }
    Ok(ops.crc_finalize())
}

// =========================================================================
// Interpreter 1: Executable Uninstrumented Fast Path (`FastInterp`)
// =========================================================================

pub struct FastInterp {
    hasher: crc32fast::Hasher,
}

impl FastInterp {
    #[inline(always)]
    pub fn new() -> Self {
        Self {
            hasher: crc32fast::Hasher::new(),
        }
    }
}

impl Default for FastInterp {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplayOps for FastInterp {
    #[inline(always)]
    fn on_lit_only(&mut self, _n: usize) {}

    #[inline(always)]
    fn on_match_cmd(&mut self, _lit_run: usize, _len: usize, _dist: usize) {}

    #[inline(always)]
    fn on_match_dist_fail(&mut self, _lit_run: usize) {}

    #[inline(always)]
    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize) {
        out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
    }

    #[inline(always)]
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, _n: usize) {
        let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
        let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
        *dw = *lw;
    }

    #[inline(always)]
    fn copy_match_window(
        &mut self,
        window: &[u8; WINDOW],
        hist_len: usize,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        copy_match_with_window(window, hist_len, out, o, len, dist)
    }

    #[inline(always)]
    fn copy_match_hot(&mut self, out: &mut [u8], o: usize, len: usize, dist: usize) {
        if !match_copy_u8_l2(out, o, dist, len) {
            copy_match_u8_base(out, o, len, dist);
        }
    }

    #[inline(always)]
    fn copy_match_tail(
        &mut self,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        if dist == 0 || dist > o {
            return Err("distance too far back");
        }
        copy_match_u8_base(out, o, len, dist);
        Ok(())
    }

    #[inline(always)]
    fn crc_update(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }

    #[inline(always)]
    fn crc_finalize(&mut self) -> u32 {
        self.hasher.clone().finalize()
    }
}

/// Standalone non-inlined entry point for the single-source uninstrumented fast path
/// (directly comparable to `baseline_w6::replay_baseline_w6_l2_pad` in `objdump` / Cachegrind).
#[inline(never)]
pub fn replay_fast_single_source(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let mut interp = FastInterp::new();
    replay_tokens_generic::<FastInterp, true>(&mut interp, tok, window, hist_len, out)
}

// =========================================================================
// Interpreter 2: Reference Byte-by-Byte Interpreter (`RefByteInterp`)
// =========================================================================

pub struct RefByteInterp {
    hasher: crc32fast::Hasher,
}

impl RefByteInterp {
    pub fn new() -> Self {
        Self {
            hasher: crc32fast::Hasher::new(),
        }
    }
}

impl Default for RefByteInterp {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplayOps for RefByteInterp {
    #[inline(always)]
    fn on_lit_only(&mut self, _n: usize) {}

    #[inline(always)]
    fn on_match_cmd(&mut self, _lit_run: usize, _len: usize, _dist: usize) {}

    #[inline(always)]
    fn on_match_dist_fail(&mut self, _lit_run: usize) {}

    #[allow(clippy::manual_memcpy)]
    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize) {
        for i in 0..n {
            out[o + i] = lits[lp + i];
        }
    }

    #[allow(clippy::manual_memcpy)]
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize) {
        for i in 0..n {
            out[o + i] = lits[lp + i];
        }
    }

    fn copy_match_window(
        &mut self,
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
        for i in 0..len {
            let pos = o + i;
            let b = if dist > pos {
                window[WINDOW - (dist - pos)]
            } else {
                out[pos - dist]
            };
            out[pos] = b;
        }
        Ok(())
    }

    fn copy_match_hot(&mut self, out: &mut [u8], o: usize, len: usize, dist: usize) {
        for i in 0..len {
            out[o + i] = out[o + i - dist];
        }
    }

    fn copy_match_tail(
        &mut self,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        if dist == 0 || dist > o {
            return Err("distance too far back");
        }
        for i in 0..len {
            out[o + i] = out[o + i - dist];
        }
        Ok(())
    }

    fn crc_update(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }

    fn crc_finalize(&mut self) -> u32 {
        self.hasher.clone().finalize()
    }
}

#[inline(never)]
pub fn replay_ref_bytes(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let mut interp = RefByteInterp::new();
    replay_tokens_generic::<RefByteInterp, false>(&mut interp, tok, window, hist_len, out)
}

// =========================================================================
// Interpreter 3: Tagless-Final Resource-Counting Product Combinator
// =========================================================================

/// Wraps any `Inner: ReplayOps` (`FastInterp` or `RefByteInterp`) to collect exact
/// `ReplayCost` ticks in the same step as execution.
pub struct CountingInterp<Inner> {
    pub inner: Inner,
    pub cost: ReplayCost,
}

impl<Inner> CountingInterp<Inner> {
    #[inline(always)]
    pub fn new(inner: Inner) -> Self {
        Self {
            inner,
            cost: ReplayCost::default(),
        }
    }
}

impl<Inner: ReplayOps> ReplayOps for CountingInterp<Inner> {
    #[inline(always)]
    fn on_lit_only(&mut self, n: usize) {
        self.cost.tick_lit_only(n);
        self.inner.on_lit_only(n);
    }

    #[inline(always)]
    fn on_match_cmd(&mut self, lit_run: usize, len: usize, dist: usize) {
        self.cost.tick_match_cmd(lit_run, len, dist);
        self.inner.on_match_cmd(lit_run, len, dist);
    }

    #[inline(always)]
    fn on_match_dist_fail(&mut self, lit_run: usize) {
        self.cost.tick_lit_run(lit_run);
        self.inner.on_match_dist_fail(lit_run);
    }

    #[inline(always)]
    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize) {
        self.inner.copy_lits_exact(lits, lp, out, o, n);
    }

    #[inline(always)]
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut [u8], o: usize, n: usize) {
        self.inner.copy_lits_fast8(lits, lp, out, o, n);
    }

    #[inline(always)]
    fn copy_match_window(
        &mut self,
        window: &[u8; WINDOW],
        hist_len: usize,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        self.inner
            .copy_match_window(window, hist_len, out, o, len, dist)
    }

    #[inline(always)]
    fn copy_match_hot(&mut self, out: &mut [u8], o: usize, len: usize, dist: usize) {
        self.inner.copy_match_hot(out, o, len, dist);
    }

    #[inline(always)]
    fn copy_match_tail(
        &mut self,
        out: &mut [u8],
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        self.inner.copy_match_tail(out, o, len, dist)
    }

    #[inline(always)]
    fn crc_update(&mut self, data: &[u8]) {
        self.inner.crc_update(data);
    }

    #[inline(always)]
    fn crc_finalize(&mut self) -> u32 {
        self.inner.crc_finalize()
    }
}

#[inline(never)]
pub fn replay_counted_fast(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> (Result<u32, Err>, ReplayCost) {
    let mut interp = CountingInterp::new(FastInterp::new());
    let res = replay_tokens_generic::<CountingInterp<FastInterp>, true>(
        &mut interp,
        tok,
        window,
        hist_len,
        out,
    );
    (res, interp.cost)
}

#[inline(never)]
pub fn replay_counted_ref(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> (Result<u32, Err>, ReplayCost) {
    let mut interp = CountingInterp::new(RefByteInterp::new());
    let res = replay_tokens_generic::<CountingInterp<RefByteInterp>, false>(
        &mut interp,
        tok,
        window,
        hist_len,
        out,
    );
    (res, interp.cost)
}

// =========================================================================
// Interpreter 4: Cost-Only `ReplayOps` Interpreter & Zero-Buffer Abstract Path
// =========================================================================

/// `ReplayOps` interpreter that runs through the exact same `replay_tokens_generic`
/// control flow while performing zero literal/output byte copies and zero CRC work,
/// emitting exact `ReplayCost` ticks.
#[derive(Default)]
pub struct CostOnlyInterp {
    pub cost: ReplayCost,
}

impl CostOnlyInterp {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ReplayOps for CostOnlyInterp {
    #[inline(always)]
    fn on_lit_only(&mut self, n: usize) {
        self.cost.tick_lit_only(n);
    }

    #[inline(always)]
    fn on_match_cmd(&mut self, lit_run: usize, len: usize, dist: usize) {
        self.cost.tick_match_cmd(lit_run, len, dist);
    }

    #[inline(always)]
    fn on_match_dist_fail(&mut self, lit_run: usize) {
        self.cost.tick_lit_run(lit_run);
    }

    #[inline(always)]
    fn copy_lits_exact(&mut self, _lits: &[u8], _lp: usize, _out: &mut [u8], _o: usize, _n: usize) {}

    #[inline(always)]
    fn copy_lits_fast8(&mut self, _lits: &[u8], _lp: usize, _out: &mut [u8], _o: usize, _n: usize) {}

    #[inline(always)]
    fn copy_match_window(
        &mut self,
        _window: &[u8; WINDOW],
        hist_len: usize,
        _out: &mut [u8],
        o: usize,
        _len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        if dist == 0 || dist > o + hist_len {
            return Err("distance too far back");
        }
        Ok(())
    }

    #[inline(always)]
    fn copy_match_hot(&mut self, _out: &mut [u8], _o: usize, _len: usize, _dist: usize) {}

    #[inline(always)]
    fn copy_match_tail(
        &mut self,
        _out: &mut [u8],
        o: usize,
        _len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        if dist == 0 || dist > o {
            return Err("distance too far back");
        }
        Ok(())
    }

    #[inline(always)]
    fn crc_update(&mut self, _data: &[u8]) {}

    #[inline(always)]
    fn crc_finalize(&mut self) -> u32 {
        0
    }
}

/// Zero-output-allocation abstract distillate mirroring Lean's `instReplayAlgAbstract`:
/// executes without allocating or touching an output buffer, recording exact `ReplayCost`
/// ticks (including prefix cost on failure).
#[inline(never)]
pub fn replay_cost_only_abstract(
    tok: &TokenStream,
    hist_len: usize,
) -> (Result<usize, Err>, ReplayCost) {
    let out_len = tok.prefix_len;
    let lits_len = if tok.finalized {
        tok.lits_len
    } else {
        tok.lits.len()
    };
    let mut cost = ReplayCost::default();
    if out_len == 0 {
        if lits_len != 0 || !tok.cmds.is_empty() {
            return (Err("token stream length mismatch"), cost);
        }
        return (Ok(0), cost);
    }
    let mut lp = 0usize;
    let mut o = 0usize;
    for &cmd in &tok.cmds {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            if lp + n > lits_len || o + n > out_len {
                return (Err("token stream length mismatch"), cost);
            }
            cost.tick_lit_only(n);
            lp += n;
            o += n;
        } else {
            let lit_run = (cmd >> 23) as usize;
            let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lp + lit_run > lits_len || o + lit_run > out_len {
                return (Err("token stream length mismatch"), cost);
            }
            lp += lit_run;
            o += lit_run;
            if o + len > out_len {
                cost.tick_lit_run(lit_run);
                return (Err("token stream length mismatch"), cost);
            }
            if dist == 0 || dist > o + hist_len {
                cost.tick_lit_run(lit_run);
                return (Err("distance too far back"), cost);
            }
            cost.tick_match_cmd(lit_run, len, dist);
            o += len;
        }
    }
    if lp != lits_len || o != out_len {
        return (Err("token stream length mismatch"), cost);
    }
    (Ok(o), cost)
}
