//! Standalone `#![forbid(unsafe_code)]` repaired M3a Pass-2 replay fixing Defect 1
//! (the `lp > lits_safe` literal-tail cliff in `m3a/tokens.rs:1596–1602`).
//!
//! Root cause in baseline:
//!   `if out_len > LIN_OUT_MARGIN && lits_len >= 8 {`
//!   `    let lits_safe = lits_len - 8;`
//!   `    while ci < cmds.len() && o <= out_safe && lp <= lits_safe { ... }`
//! Literal-depleted chunks either skipped Phase 2 completely (`lits_len < 8`) or exited
//! after the first match (`lp > lits_safe`), executing all remaining matches through the
//! scalar tail loop (`15.9x–38.0x` slower, `1.00 Bcm/match`).
//!
//! Repair:
//!   Track exact logical `lits_len` separately from `lits.len()` and append 8 zero-pad bytes
//!   to `lits` before replay. Phase 2 guards `o <= out_safe && lp <= lits_len` (no `- 8` cliff,
//!   no `lits_len >= 8` requirement), while Phase 1, Phase 3, and EOF validation all enforce
//!   exact `lp == lits_len`.

use upigz_integration_candidate::m3a::tokens::{
    TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, WINDOW,
};

pub type Err = &'static str;

pub const LITS_PAD: usize = 8;
const STRIPE: usize = 65536;
const COPY_WIN: usize = 288;

/// Token stream carrying an explicit logical `lits_len` alongside `lits` (which may hold
/// `LITS_PAD` trailing zero bytes for bounds-check-free 8-byte literal loads inside Phase 2).
#[derive(Default)]
pub struct RepairedTokenStream {
    pub lits: Vec<u8>,
    pub lits_len: usize,
    pub cmds: Vec<u32>,
    pub out_len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    pub pending_lit_run: u32,
}

impl RepairedTokenStream {
    pub fn from_token_stream(mut tok: TokenStream) -> Self {
        let lits_len = tok.lits.len();
        tok.lits.resize(lits_len + LITS_PAD, 0);
        Self {
            lits: tok.lits,
            lits_len,
            cmds: tok.cmds,
            out_len: tok.out_len,
            end_bitpos: tok.end_bitpos,
            finished: tok.finished,
            blocks: tok.blocks,
            pending_lit_run: tok.pending_lit_run,
        }
    }

    /// Append `LITS_PAD` zero bytes while preserving exact logical `lits_len`.
    #[inline]
    pub fn pad_lits_for_replay(&mut self) {
        self.lits_len = self.lits.len();
        self.lits.resize(self.lits_len + LITS_PAD, 0);
    }

    /// Logical token footprint (excluding replay zero-pad).
    #[inline]
    pub fn tok_bytes(&self) -> usize {
        self.lits_len + self.cmds.len() * 4
    }

    #[inline]
    pub fn clear(&mut self) {
        self.lits.clear();
        self.lits_len = 0;
        self.cmds.clear();
        self.out_len = 0;
        self.end_bitpos = 0;
        self.finished = false;
        self.blocks = 0;
        self.pending_lit_run = 0;
    }
}

/// Temporarily pad an existing `TokenStream` in place, run repaired replay, and restore exact length.
/// Zero heap reallocation when `tok.lits` has spare capacity of >= 8 bytes.
#[inline(never)]
pub fn replay_u8_token_stream_repaired(
    tok: &mut TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let logical_len = tok.lits.len();
    tok.lits.resize(logical_len + LITS_PAD, 0);
    let r = replay_u8_parts::<false>(
        &tok.lits,
        logical_len,
        &tok.cmds,
        tok.out_len,
        window,
        hist_len,
        out,
    );
    tok.lits.truncate(logical_len);
    r
}

/// Variant skipping dead 8-byte wild load/store when `lit_run == 0` (for CP3 ablation).
#[inline(never)]
pub fn replay_u8_token_stream_repaired_skip0(
    tok: &mut TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let logical_len = tok.lits.len();
    tok.lits.resize(logical_len + LITS_PAD, 0);
    let r = replay_u8_parts::<true>(
        &tok.lits,
        logical_len,
        &tok.cmds,
        tok.out_len,
        window,
        hist_len,
        out,
    );
    tok.lits.truncate(logical_len);
    r
}

/// Zero-copy repaired replay on an already-padded `RepairedTokenStream`.
#[inline(never)]
pub fn replay_u8_repaired_direct_crc_stripe(
    tok: &RepairedTokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if tok.lits.len() < tok.lits_len.saturating_add(LITS_PAD) {
        return Err("repaired token stream missing LITS_PAD");
    }
    replay_u8_parts::<false>(
        &tok.lits,
        tok.lits_len,
        &tok.cmds,
        tok.out_len,
        window,
        hist_len,
        out,
    )
}

/// Zero-copy repaired replay skipping dead 8-byte wild load/store when `lit_run == 0`.
#[inline(never)]
pub fn replay_u8_repaired_direct_crc_stripe_skip0(
    tok: &RepairedTokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if tok.lits.len() < tok.lits_len.saturating_add(LITS_PAD) {
        return Err("repaired token stream missing LITS_PAD");
    }
    replay_u8_parts::<true>(
        &tok.lits,
        tok.lits_len,
        &tok.cmds,
        tok.out_len,
        window,
        hist_len,
        out,
    )
}

#[inline(never)]
fn copy_match_u8(out: &mut [u8], o: usize, len: usize, dist: usize) {
    let mut s = o - dist;
    let mut t = o;
    let end = o + len;
    if dist >= 8 {
        while t + 8 <= end {
            let w: [u8; 8] = out[s..s + 8].try_into().unwrap();
            out[t..t + 8].copy_from_slice(&w);
            s += 8;
            t += 8;
        }
        while t < end {
            out[t] = out[s];
            s += 1;
            t += 1;
        }
    } else if dist == 1 {
        let v = out[s];
        out[o..end].fill(v);
    } else {
        while t < end {
            out[t] = out[s];
            s += 1;
            t += 1;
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
    if dist == 0 || dist > o.saturating_add(hist_len) {
        return Err("distance too far back");
    }
    if dist <= o {
        copy_match_u8(out, o, len, dist);
        return Ok(());
    }
    let back = dist - o;
    let w_start = WINDOW - back;
    let from_win = back.min(len);
    out[o..o + from_win].copy_from_slice(&window[w_start..w_start + from_win]);
    if from_win < len {
        copy_match_u8(out, o + from_win, len - from_win, dist);
    }
    Ok(())
}

#[inline(always)]
fn replay_u8_parts<const SKIP_ZERO_LIT: bool>(
    lits: &[u8],
    lits_len: usize,
    cmds: &[u32],
    out_len: usize,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    if out.len() < out_len {
        return Err("output overrun");
    }
    // Caller invariant: `lits.len() >= lits_len + LITS_PAD` so `lits[lp..lp+8]` is always in bounds
    // whenever `lp <= lits_len`.
    if lits.len() < lits_len.saturating_add(LITS_PAD) {
        return Err("repaired token stream missing LITS_PAD");
    }
    let lits = &lits[..lits_len + LITS_PAD];
    let out = &mut out[..out_len];
    let mut o = 0usize;
    let mut hashed = 0usize;
    let mut lp = 0usize;
    let mut ci = 0usize;
    let mut h = crc32fast::Hasher::new();

    // Phase 1: early chunk prefix where `o < WINDOW` (matches may straddle `window`).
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

    // Phase 2: BCE AVX2 fast loop — NO `lits_len >= 8` requirement and NO `lp <= lits_len - 8`
    // cliff! Safe for `lit_run == 0` chunks and literal-depleted tails all the way to `lp == lits_len`.
    if out_len > LIN_OUT_MARGIN {
        let out_safe = out_len - LIN_OUT_MARGIN;
        while ci < cmds.len() && o <= out_safe && lp <= lits_len {
            let cmd = cmds[ci];
            ci += 1;
            if cmd < LIT_ONLY_TAG {
                let lit_run = (cmd >> 23) as usize;
                let len = ((((cmd >> 15) & 0xFF) + 3) as usize).min(258);
                let dist = ((cmd & 0x7FFF) + 1) as usize;
                if SKIP_ZERO_LIT {
                    if lit_run > 0 {
                        if lit_run <= 8 {
                            if lp + lit_run > lits_len {
                                return Err("token stream length mismatch");
                            }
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
                    }
                } else {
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
                }
                let s = o - dist;
                let (hist, tail) = out.split_at_mut(o);
                let Some(dest) = tail
                    .get_mut(..COPY_WIN)
                    .and_then(|sl| <&mut [u8; COPY_WIN]>::try_from(sl).ok())
                else {
                    if o + len > out_len {
                        return Err("token stream length mismatch");
                    }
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
                            let mut filled = 32usize;
                            while filled < rounded {
                                let sa: &[u8; 32] =
                                    hist[s + filled..s + filled + 32].try_into().unwrap();
                                let da: &mut [u8; 32] =
                                    (&mut dest[filled..filled + 32]).try_into().unwrap();
                                *da = *sa;
                                filled += 32;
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
                        let mut filled = 32usize;
                        while filled < rounded {
                            let da: &mut [u8; 32] =
                                (&mut dest[filled..filled + 32]).try_into().unwrap();
                            *da = pat;
                            filled += 32;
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

    // Phase 3: exact tail loop (zero overshoot, handles buffers <= LIN_OUT_MARGIN).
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
