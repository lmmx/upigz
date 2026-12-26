//! Shared `#![forbid(unsafe_code)]` L2 unified output-frame & two-tier match copy helpers.
//!
//! Ported from `w4-safe-kernel-bce` (`safe_v2.rs`, Lever L2 only — no L1 cursor).
//! Eliminates `memcpy` calls and reduces hot-loop panic sites by using `first_chunk_mut::<COPY_WIN>()`
//! plus a lean 2-tier non-overlapping copy (`dst >= 32` and `8 <= dst < 32`) and a cold
//! `#[inline(never)]` pattern-doubling overlap path.

pub const COPY_WIN: usize = 288;
pub const WINDOW: usize = 32768;
pub const OUT_MARGIN: usize = 258 + 64; // 322

/// Cold L2 overlap copy for `dist < len` or `dist < 8`.
/// Zero panics, pattern-doubling with 32-byte/doubling copies (keeps `dist 2..7` fast).
#[inline(never)]
pub fn copy_overlap_l2(hist: &[u8], s: usize, dist: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dist == 1 {
        let Some(&v) = hist.get(s) else { return };
        let pat = [v; 32];
        let mut off = 0usize;
        while off < len {
            if let Some(d) = dest.get_mut(off..).and_then(|x| x.first_chunk_mut::<32>()) {
                *d = pat;
            }
            off += 32;
        }
        return;
    }
    let d_init = dist.min(len);
    if let (Some(src), Some(dst)) = (hist.get(s..s + d_init), dest.get_mut(..d_init)) {
        dst.copy_from_slice(src);
    } else {
        return;
    }
    let mut filled = d_init;
    while filled < len {
        let step = filled.min(len - filled);
        if let Some((left, right)) = dest.split_at_mut_checked(filled) {
            if let (Some(src), Some(dst)) = (left.get(..step), right.get_mut(..step)) {
                dst.copy_from_slice(src);
            } else {
                break;
            }
        } else {
            break;
        }
        filled += step;
    }
}

/// L2 Tier 2 (`8 <= dst < 32`): exact non-overlapping GP/XMM copy when `dst >= len`.
#[inline(always)]
pub fn copy_tier2_ge8_l2(hist: &[u8], s: usize, dst: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dst >= len {
        if len <= 8 {
            if let (Some(sc), Some(dc)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                dest.first_chunk_mut::<8>(),
            ) {
                *dc = *sc;
            }
        } else if len <= 16 {
            if let (Some(s0), Some(s1)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<8>()),
                hist.get(s + len - 8..).and_then(|h| h.first_chunk::<8>()),
            ) {
                dest[..8].copy_from_slice(s0);
                if let Some(d1) = dest.get_mut(len - 8..).and_then(|d| d.first_chunk_mut::<8>()) {
                    *d1 = *s1;
                }
            }
        } else if let (Some(s0), Some(s1)) = (
            hist.get(s..).and_then(|h| h.first_chunk::<16>()),
            hist.get(s + len - 16..).and_then(|h| h.first_chunk::<16>()),
        ) {
            dest[..16].copy_from_slice(s0);
            if let Some(d1) = dest.get_mut(len - 16..).and_then(|d| d.first_chunk_mut::<16>()) {
                *d1 = *s1;
            }
        }
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
}

/// L2 Tier 1 continuation (`dst >= 32 && len > 32`): straight 32-byte `vmovups` loop when
/// `dst >= len`.
#[inline(always)]
pub fn copy_long_ge32_l2(hist: &[u8], s: usize, dst: usize, dest: &mut [u8; COPY_WIN], len: usize) {
    if dst >= len {
        let mut off = 32usize;
        while off + 32 <= len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + off..).and_then(|h| h.first_chunk::<32>()),
                dest.get_mut(off..).and_then(|d| d.first_chunk_mut::<32>()),
            ) {
                *dc = *sc;
            }
            off += 32;
        }
        if off < len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + len - 32..).and_then(|h| h.first_chunk::<32>()),
                dest.get_mut(len - 32..).and_then(|d| d.first_chunk_mut::<32>()),
            ) {
                *dc = *sc;
            }
        }
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
}

/// Unified L2 match copy writing at `out[o..o + len]` from `out[o - dst ..]`.
/// Requires caller to keep `o + COPY_WIN <= out.len()` (enforced by `OUT_MARGIN = 322`).
#[inline(always)]
pub fn match_copy_l2(out: &mut [u8], o: usize, dst: usize, len: usize) -> bool {
    let s = o - dst;
    let Some((hist, tail)) = out.split_at_mut_checked(o) else {
        return false;
    };
    let Some(dest) = tail.first_chunk_mut::<COPY_WIN>() else {
        return false;
    };
    if dst >= 32 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 32 {
            copy_long_ge32_l2(hist, s, dst, dest, len);
        }
    } else if dst >= 8 {
        copy_tier2_ge8_l2(hist, s, dst, dest, len);
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
    true
}

/// L2 match copy writing at `dest` when history lives in a separate 32 KiB window slice
/// (used by `ReplayWindow` / `Split-Direct` history-prefix replay).
#[inline(always)]
pub fn match_copy_l2_with_hist(
    hist: &[u8],
    s: usize,
    dst: usize,
    dest: &mut [u8; COPY_WIN],
    len: usize,
) {
    if dst >= 32 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 32 {
            copy_long_ge32_l2(hist, s, dst, dest, len);
        }
    } else if dst >= 8 {
        copy_tier2_ge8_l2(hist, s, dst, dest, len);
    } else {
        copy_overlap_l2(hist, s, dst, dest, len);
    }
}
