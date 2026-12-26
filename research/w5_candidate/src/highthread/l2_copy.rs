//! Lean L2 two-tier match copy helpers for both `u8` (direct/replay) and `u16` (Pass-1 ring).
//! Zero `unsafe`, zero panics inside the copy tiers.

pub const COPY_WIN_U8: usize = 288;
pub const COPY_WIN_U16: usize = 288;

/// L2 lean overlap copy for `u8` when `dist < len` or `dist < 8`.
#[inline(never)]
pub fn copy_overlap_u8_l2(
    hist: &[u8],
    s: usize,
    dist: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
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

/// L2 Tier 2 (`8 <= dst < 32`) exact non-overlapping GP/XMM copy when `dst >= len`.
#[inline(always)]
fn copy_tier2_ge8_u8_l2(
    hist: &[u8],
    s: usize,
    dst: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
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
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
}

/// L2 Tier 1 continuation (`dst >= 32 && len > 32`) straight 32-byte AVX2 loop when `dst >= len`.
#[inline(always)]
fn copy_long_ge32_u8_l2(
    hist: &[u8],
    s: usize,
    dst: usize,
    dest: &mut [u8; COPY_WIN_U8],
    len: usize,
) {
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
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
}

/// L2 unified two-tier match copy for `u8` output buffers.
/// Assumes caller has ensured `o + COPY_WIN_U8 <= out.len()` and `dst > 0 && dst <= o`.
#[inline(always)]
pub fn match_copy_u8_l2(out: &mut [u8], o: usize, dst: usize, len: usize) -> bool {
    let s = o - dst;
    let Some((hist, tail)) = out.split_at_mut_checked(o) else {
        return false;
    };
    let Some(dest) = tail.first_chunk_mut::<COPY_WIN_U8>() else {
        return false;
    };
    if dst >= 32 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<32>()) {
            let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 32 {
            copy_long_ge32_u8_l2(hist, s, dst, dest, len);
        }
    } else if dst >= 8 {
        copy_tier2_ge8_u8_l2(hist, s, dst, dest, len);
    } else {
        copy_overlap_u8_l2(hist, s, dst, dest, len);
    }
    true
}

/// L2 lean overlap copy for `u16` ring when `dist < len` or `dist < 4`.
#[inline(never)]
pub fn copy_overlap_u16_l2(
    hist: &[u16],
    s: usize,
    dist: usize,
    dest: &mut [u16; COPY_WIN_U16],
    len: usize,
) {
    if dist == 1 {
        let Some(&v) = hist.get(s) else { return };
        let pat = [v; 16];
        let mut off = 0usize;
        while off < len {
            if let Some(d) = dest.get_mut(off..).and_then(|x| x.first_chunk_mut::<16>()) {
                *d = pat;
            }
            off += 16;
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

/// L2 Tier 2 (`4 <= dst < 16`) exact non-overlapping copy for `u16` when `dst >= len`.
#[inline(always)]
fn copy_tier2_ge4_u16_l2(
    hist: &[u16],
    s: usize,
    dst: usize,
    dest: &mut [u16; COPY_WIN_U16],
    len: usize,
) {
    if dst >= len {
        if len <= 4 {
            if let (Some(sc), Some(dc)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<4>()),
                dest.first_chunk_mut::<4>(),
            ) {
                *dc = *sc;
            }
        } else if len <= 8 {
            if let (Some(s0), Some(s1)) = (
                hist.get(s..).and_then(|h| h.first_chunk::<4>()),
                hist.get(s + len - 4..).and_then(|h| h.first_chunk::<4>()),
            ) {
                dest[..4].copy_from_slice(s0);
                if let Some(d1) = dest.get_mut(len - 4..).and_then(|d| d.first_chunk_mut::<4>()) {
                    *d1 = *s1;
                }
            }
        } else if let (Some(s0), Some(s1)) = (
            hist.get(s..).and_then(|h| h.first_chunk::<8>()),
            hist.get(s + len - 8..).and_then(|h| h.first_chunk::<8>()),
        ) {
            dest[..8].copy_from_slice(s0);
            if let Some(d1) = dest.get_mut(len - 8..).and_then(|d| d.first_chunk_mut::<8>()) {
                *d1 = *s1;
            }
        }
    } else {
        copy_overlap_u16_l2(hist, s, dst, dest, len);
    }
}

/// L2 Tier 1 continuation (`dst >= 16 && len > 16`) 32-byte (16 x `u16`) AVX2 loop when `dst >= len`.
#[inline(always)]
fn copy_long_ge16_u16_l2(
    hist: &[u16],
    s: usize,
    dst: usize,
    dest: &mut [u16; COPY_WIN_U16],
    len: usize,
) {
    if dst >= len {
        let mut off = 16usize;
        while off + 16 <= len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + off..).and_then(|h| h.first_chunk::<16>()),
                dest.get_mut(off..).and_then(|d| d.first_chunk_mut::<16>()),
            ) {
                *dc = *sc;
            }
            off += 16;
        }
        if off < len {
            if let (Some(sc), Some(dc)) = (
                hist.get(s + len - 16..).and_then(|h| h.first_chunk::<16>()),
                dest.get_mut(len - 16..).and_then(|d| d.first_chunk_mut::<16>()),
            ) {
                *dc = *sc;
            }
        }
    } else {
        copy_overlap_u16_l2(hist, s, dst, dest, len);
    }
}

/// L2 unified two-tier match copy for `u16` Pass-1 ring buffers.
#[inline(always)]
pub fn match_copy_u16_l2(buf: &mut [u16], o: usize, dst: usize, len: usize) -> bool {
    let s = o - dst;
    let Some((hist, tail)) = buf.split_at_mut_checked(o) else {
        return false;
    };
    let Some(dest) = tail.first_chunk_mut::<COPY_WIN_U16>() else {
        return false;
    };
    if dst >= 16 {
        if let Some(s0) = hist.get(s..).and_then(|h| h.first_chunk::<16>()) {
            let d0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
            *d0 = *s0;
        }
        if len > 16 {
            copy_long_ge16_u16_l2(hist, s, dst, dest, len);
        }
    } else if dst >= 4 {
        copy_tier2_ge4_u16_l2(hist, s, dst, dest, len);
    } else {
        copy_overlap_u16_l2(hist, s, dst, dest, len);
    }
    true
}
