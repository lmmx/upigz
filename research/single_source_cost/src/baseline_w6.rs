//! Verbatim W6 safe Rust token-replay control arm (`#![forbid(unsafe_code)]`),
//! extracted unchanged from `origin/research/w6-sftok-graft:research/w6_candidate/src/tokens.rs`
//! (`replay_prefix_bce_crc_stripe::<true, true>`, `copy_match_with_window`, `copy_match_u8_base`).
//!
//! Kept untouched as the ground-truth fast-path control for codegen (`objdump`),
//! Cachegrind (`Ir`, `D1m`, `LLm`), and local full-lifetime wall-clock comparisons.

use crate::l2_copy::match_copy_u8_l2;
use crate::tokens::{Err, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, STRIPE, WINDOW};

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

pub(crate) fn copy_match_with_window(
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

/// Verbatim W6 safe Rust fast path (`L2 = true, PAD_LITS = true`).
#[inline(never)]
pub fn replay_baseline_w6_l2_pad(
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

    let pad_ok = lits.len() >= lits_len + 8;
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
                if !match_copy_u8_l2(out, o, dist, len) {
                    copy_match_u8_base(out, o, len, dist);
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
