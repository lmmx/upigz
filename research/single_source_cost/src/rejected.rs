//! Explicitly retained REJECTED Rust abstraction designs, compiled into the same release
//! binary as `baseline_w6` and `vocab::replay_fast_single_source` so codegen (`objdump`),
//! Cachegrind (`Ir`, `D1m`, `LLm`), and local wall-clock penalties are measured directly
//! rather than guessed.
//!
//! - **Rejected R1 (`replay_rejected_dyn`):** Dynamic dispatch (`&mut dyn ReplayOps`) over
//!   the exact same `ReplayOps` trait — defeats inlining and inserts indirect vtable calls
//!   inside the hot loop.
//! - **Rejected R2 (`replay_rejected_unzoned`):** Single-loop unzoned generic `<O: ReplayOps>`
//!   without 3-zone BCE margin hoisting, 8-byte padded literal copy, or L2 hot dispatch —
//!   even with full static monomorphization, per-command bounds and window checks sacrifice
//!   the fast path.
//! - **Rejected R3 (`replay_rejected_runtime_toggle`):** Runtime `Option<&mut ReplayCost>`
//!   flag checked inside the 3-zone hot loop — tests whether runtime instrumentation gating
//!   pollutes the fast path compared to zero-sized monomorphized `FastInterp`.

use crate::baseline_w6::{copy_match_u8_base, copy_match_with_window};
use crate::l2_copy::match_copy_u8_l2;
use crate::tokens::{Err, TokenStream, LIN_OUT_MARGIN, LIT_ONLY_TAG, MAX_LIT_ONLY, STRIPE, WINDOW};
use crate::vocab::{FastInterp, ReplayCost, ReplayOps};

/// Rejected R1: Exact same 3-zone control flow as `replay_tokens_generic`, but taking
/// `&mut dyn ReplayOps` instead of a monomorphized generic `O: ReplayOps`.
#[inline(never)]
pub fn replay_rejected_dyn_inner(
    ops: &mut dyn ReplayOps<Out = [u8]>,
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
                return Err("token stream length mismatch");
            }
            ops.copy_match_window(window, hist_len, out, o, len, dist)?;
            ops.on_match_cmd(lit_run, len, dist);
            o += len;
        }
        if o - hashed >= STRIPE {
            ops.crc_update_range(out, hashed, o);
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
                return Err("token stream length mismatch");
            }
            if o < WINDOW {
                ops.copy_match_window(window, hist_len, out, o, len, dist)?;
            } else {
                ops.copy_match_tail(out, o, len, dist)?;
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

#[inline(never)]
pub fn replay_rejected_dyn(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let mut interp = FastInterp::new();
    let dyn_ops: &mut dyn ReplayOps<Out = [u8]> = &mut interp;
    replay_rejected_dyn_inner(std::hint::black_box(dyn_ops), tok, window, hist_len, out)
}

/// Rejected R2: Monomorphized single-loop unzoned tagless-final kernel (no 3-zone BCE
/// margin hoisting, no 8-byte padded literal copy, no L2 hot tier).
#[inline(always)]
pub fn replay_unzoned_generic<O: ReplayOps<Out = [u8]>>(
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

    for &cmd in &tok.cmds {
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
                return Err("token stream length mismatch");
            }
            ops.copy_match_window(window, hist_len, out, o, len, dist)?;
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

#[inline(never)]
pub fn replay_rejected_unzoned(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
) -> Result<u32, Err> {
    let mut interp = FastInterp::new();
    replay_unzoned_generic(&mut interp, tok, window, hist_len, out)
}

/// Rejected R3: Runtime `Option<&mut ReplayCost>` flag inside the 3-zone fast loop
/// (non-monomorphized instrumentation gating).
#[inline(never)]
pub fn replay_rejected_runtime_toggle(
    tok: &TokenStream,
    window: &[u8; WINDOW],
    hist_len: usize,
    out: &mut [u8],
    mut cost: Option<&mut ReplayCost>,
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
            if let Some(c) = cost.as_deref_mut() {
                c.tick_lit_only(n);
            }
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
            if let Some(c) = cost.as_deref_mut() {
                c.tick_match_cmd(lit_run, len, dist);
            }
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
                if let Some(c) = cost.as_deref_mut() {
                    c.tick_match_cmd(lit_run, len, dist);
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
                if let Some(c) = cost.as_deref_mut() {
                    c.tick_lit_only(n);
                }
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
            if let Some(c) = cost.as_deref_mut() {
                c.tick_lit_only(n);
            }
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
            if let Some(c) = cost.as_deref_mut() {
                c.tick_match_cmd(lit_run, len, dist);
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
