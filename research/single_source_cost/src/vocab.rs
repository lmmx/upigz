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
    /// Output buffer representation (`[u8]` for byte-producing interpreters, `()` for the
    /// zero-buffer abstract cost interpreter `CostOnlyInterp`, mirroring Lean's `ReplayAlg M St`).
    type Out: ?Sized;

    fn out_len_ok(&self, out: &Self::Out, out_len: usize) -> bool;
    fn truncate_out<'a>(&self, out: &'a mut Self::Out, out_len: usize) -> &'a mut Self::Out;

    fn on_lit_only(&mut self, n: usize);
    fn on_match_cmd(&mut self, lit_run: usize, len: usize, dist: usize);
    fn on_match_dist_fail(&mut self, lit_run: usize);

    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut Self::Out, o: usize, n: usize);
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut Self::Out, o: usize, n: usize);

    fn copy_match_window(
        &mut self,
        window: &[u8; WINDOW],
        hist_len: usize,
        out: &mut Self::Out,
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err>;

    fn copy_match_hot(&mut self, out: &mut Self::Out, o: usize, len: usize, dist: usize);

    fn copy_match_tail(
        &mut self,
        out: &mut Self::Out,
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err>;

    fn crc_update_range(&mut self, out: &Self::Out, start: usize, end: usize);
    fn crc_finalize(&mut self) -> u32;
}

/// **Single-Source Generic Token Replay Kernel.**
///
/// Written ONCE against `ReplayOps`. Monomorphizing with `FastInterp` compiles away all
/// cost hooks into zero instructions; wrapping with `CountingInterp` yields an exact
/// resource-counting interpreter executing the exact same control flow; monomorphizing
/// with `CostOnlyInterp` (`Out = ()`) compiles away all byte movement and CRC work with
/// zero output-buffer allocation.
#[inline(always)]
pub fn replay_tokens_generic<O: ReplayOps, const PAD_LITS: bool>(
    ops: &mut O,
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut O::Out,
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
    if !ops.out_len_ok(out, out_len) {
        return Err("output overrun");
    }
    let out = ops.truncate_out(out, out_len);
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
            ops.crc_update_range(out, hashed, o);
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
                    // When `PAD_LITS == false`, `pad_ok == false` so `lits_safe == lits_len - 8`,
                    // and `lp <= lits_safe` together with `lit_run <= 8` already guarantees
                    // `lp + lit_run <= lits_len`. When `PAD_LITS == true`, 8 zero pad bytes allow
                    // the unconditional 8-byte copy and the post-Zone-2 `lp > lits_len` check
                    // rejects any overrun.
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
                    ops.crc_update_range(out, hashed, o);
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
                    ops.crc_update_range(out, hashed, o);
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
            ops.crc_update_range(out, hashed, o);
            hashed = o;
        }
    }

    if lp != lits_len || o != out_len {
        return Err("token stream length mismatch");
    }
    if hashed < out_len {
        ops.crc_update_range(out, hashed, out_len);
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
    type Out = [u8];

    #[inline(always)]
    fn out_len_ok(&self, out: &[u8], out_len: usize) -> bool {
        out.len() >= out_len
    }

    #[inline(always)]
    fn truncate_out<'a>(&self, out: &'a mut [u8], out_len: usize) -> &'a mut [u8] {
        &mut out[..out_len]
    }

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
    fn crc_update_range(&mut self, out: &[u8], start: usize, end: usize) {
        self.hasher.update(&out[start..end]);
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
    type Out = [u8];

    #[inline(always)]
    fn out_len_ok(&self, out: &[u8], out_len: usize) -> bool {
        out.len() >= out_len
    }

    #[inline(always)]
    fn truncate_out<'a>(&self, out: &'a mut [u8], out_len: usize) -> &'a mut [u8] {
        &mut out[..out_len]
    }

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

    fn crc_update_range(&mut self, out: &[u8], start: usize, end: usize) {
        self.hasher.update(&out[start..end]);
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

/// Wraps any `Inner: ReplayOps` (`FastInterp`, `RefByteInterp`, etc.) to collect exact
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
    type Out = Inner::Out;

    #[inline(always)]
    fn out_len_ok(&self, out: &Self::Out, out_len: usize) -> bool {
        self.inner.out_len_ok(out, out_len)
    }

    #[inline(always)]
    fn truncate_out<'a>(&self, out: &'a mut Self::Out, out_len: usize) -> &'a mut Self::Out {
        self.inner.truncate_out(out, out_len)
    }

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
    fn copy_lits_exact(&mut self, lits: &[u8], lp: usize, out: &mut Self::Out, o: usize, n: usize) {
        self.inner.copy_lits_exact(lits, lp, out, o, n);
    }

    #[inline(always)]
    fn copy_lits_fast8(&mut self, lits: &[u8], lp: usize, out: &mut Self::Out, o: usize, n: usize) {
        self.inner.copy_lits_fast8(lits, lp, out, o, n);
    }

    #[inline(always)]
    fn copy_match_window(
        &mut self,
        window: &[u8; WINDOW],
        hist_len: usize,
        out: &mut Self::Out,
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        self.inner
            .copy_match_window(window, hist_len, out, o, len, dist)
    }

    #[inline(always)]
    fn copy_match_hot(&mut self, out: &mut Self::Out, o: usize, len: usize, dist: usize) {
        self.inner.copy_match_hot(out, o, len, dist);
    }

    #[inline(always)]
    fn copy_match_tail(
        &mut self,
        out: &mut Self::Out,
        o: usize,
        len: usize,
        dist: usize,
    ) -> Result<(), Err> {
        self.inner.copy_match_tail(out, o, len, dist)
    }

    #[inline(always)]
    fn crc_update_range(&mut self, out: &Self::Out, start: usize, end: usize) {
        self.inner.crc_update_range(out, start, end);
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
// Interpreter 4: Zero-Buffer Cost-Only `ReplayOps` Interpreter (`Out = ()`)
// =========================================================================

static ZERO_WINDOW: [u8; WINDOW] = [0u8; WINDOW];

/// `ReplayOps` interpreter with `type Out = ()` that runs through the exact same
/// single-source `replay_tokens_generic` control flow with zero output-buffer allocation,
/// zero literal/output byte copies, and zero CRC work, emitting exact `ReplayCost` ticks
/// (including prefix cost on failure) — mirroring Lean's `instReplayAlgAbstract`.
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
    type Out = ();

    #[inline(always)]
    fn out_len_ok(&self, _out: &(), _out_len: usize) -> bool {
        true
    }

    #[inline(always)]
    fn truncate_out<'a>(&self, out: &'a mut (), _out_len: usize) -> &'a mut () {
        out
    }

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
    fn copy_lits_exact(&mut self, _lits: &[u8], _lp: usize, _out: &mut (), _o: usize, _n: usize) {}

    #[inline(always)]
    fn copy_lits_fast8(&mut self, _lits: &[u8], _lp: usize, _out: &mut (), _o: usize, _n: usize) {}

    #[inline(always)]
    fn copy_match_window(
        &mut self,
        _window: &[u8; WINDOW],
        hist_len: usize,
        _out: &mut (),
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
    fn copy_match_hot(&mut self, _out: &mut (), _o: usize, _len: usize, _dist: usize) {}

    #[inline(always)]
    fn copy_match_tail(
        &mut self,
        _out: &mut (),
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
    fn crc_update_range(&mut self, _out: &(), _start: usize, _end: usize) {}

    #[inline(always)]
    fn crc_finalize(&mut self) -> u32 {
        0
    }
}

/// Zero-output-allocation abstract distillate monomorphizing the exact same single-source
/// `replay_tokens_generic::<CostOnlyInterp, false>` kernel with `Out = ()`.
#[inline(never)]
pub fn replay_cost_only_abstract(
    tok: &TokenStream,
    hist_len: usize,
) -> (Result<usize, Err>, ReplayCost) {
    let mut interp = CostOnlyInterp::new();
    let mut unit_out = ();
    let res = replay_tokens_generic::<CostOnlyInterp, false>(
        &mut interp,
        tok,
        &ZERO_WINDOW,
        hist_len,
        &mut unit_out,
    )
    .map(|_| tok.prefix_len);
    (res, interp.cost)
}
