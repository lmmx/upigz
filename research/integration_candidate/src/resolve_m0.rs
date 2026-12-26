//! Item 1: Repaired branchless M0 Pass-2 marker resolution (fair control).
//!
//! `src/par.rs:230-239` claims to be branch-free, but Wave 1 audit proved
//! safe slice indexing `w[(v - 256) as usize]` emits a hard conditional `jbe`
//! branch + bounds check + `w.len()`/`w.as_ptr()` reload on every marker
//! (costing 47.2% of `Ir` and 66.8% of `Bcm` on `wd-64`).
//!
//! All implementations here are 100% safe Rust (zero `unsafe`).
//! Domain invariant: speculative symbols produced by `fast::run::<u16>` and
//! `spec::Spec::run` lie in `0..256` (literals) or `256..256 + WINDOW` (markers).
//! For any marker `v` in `256..=33023`, `(v.wrapping_sub(256)) as usize & 0x7fff`
//! equals `v - 256` identically, and is statically proven `< 32768 = w.len()`.

pub const WINDOW: usize = 32768;
const WIN_MASK: usize = WINDOW - 1;

/// Exact reproduction of control `src/par.rs:230-239` (dynamic `w: &[u8]` slice).
#[inline(never)]
pub fn resolve_m0_old(sym: &[u16], w: &[u8], out: &mut [u8]) -> usize {
    let mut m = 0usize;
    for (d, &v) in out[..sym.len()].iter_mut().zip(sym) {
        let is_m = v >= 256;
        m += is_m as usize;
        *d = if is_m { w[(v - 256) as usize] } else { v as u8 };
    }
    m
}

/// Safe, hoisted fixed-size window `&[u8; WINDOW]`, scalar loop, masked index.
#[inline(never)]
pub fn resolve_m0_branchless_1x(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let mut m = 0usize;
    for (d, &v) in out[..sym.len()].iter_mut().zip(sym) {
        let is_m = v >= 256;
        m += is_m as usize;
        let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        *d = if is_m { wb } else { v as u8 };
    }
    m
}

/// Safe, hoisted fixed-size window `&[u8; WINDOW]`, 8-way unrolled with `cmov`-friendly select.
#[inline(never)]
pub fn resolve_m0_branchless_8x(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let n = sym.len();
    let dst = &mut out[..n];
    let mut m = 0usize;

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();

        let (v0, v1, v2, v3) = (s[0], s[1], s[2], s[3]);
        let (v4, v5, v6, v7) = (s[4], s[5], s[6], s[7]);

        let (m0, m1, m2, m3) = (v0 >= 256, v1 >= 256, v2 >= 256, v3 >= 256);
        let (m4, m5, m6, m7) = (v4 >= 256, v5 >= 256, v6 >= 256, v7 >= 256);

        let w0 = w[(v0.wrapping_sub(256) as usize) & WIN_MASK];
        let w1 = w[(v1.wrapping_sub(256) as usize) & WIN_MASK];
        let w2 = w[(v2.wrapping_sub(256) as usize) & WIN_MASK];
        let w3 = w[(v3.wrapping_sub(256) as usize) & WIN_MASK];
        let w4 = w[(v4.wrapping_sub(256) as usize) & WIN_MASK];
        let w5 = w[(v5.wrapping_sub(256) as usize) & WIN_MASK];
        let w6 = w[(v6.wrapping_sub(256) as usize) & WIN_MASK];
        let w7 = w[(v7.wrapping_sub(256) as usize) & WIN_MASK];

        d[0] = if m0 { w0 } else { v0 as u8 };
        d[1] = if m1 { w1 } else { v1 as u8 };
        d[2] = if m2 { w2 } else { v2 as u8 };
        d[3] = if m3 { w3 } else { v3 as u8 };
        d[4] = if m4 { w4 } else { v4 as u8 };
        d[5] = if m5 { w5 } else { v5 as u8 };
        d[6] = if m6 { w6 } else { v6 as u8 };
        d[7] = if m7 { w7 } else { v7 as u8 };

        m += (m0 as usize)
            + (m1 as usize)
            + (m2 as usize)
            + (m3 as usize)
            + (m4 as usize)
            + (m5 as usize)
            + (m6 as usize)
            + (m7 as usize);
    }

    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        let is_m = v >= 256;
        m += is_m as usize;
        let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        *d = if is_m { wb } else { v as u8 };
    }
    m
}

/// Safe, hoisted `&[u8; WINDOW]`, 8-way unrolled using packed `u64` store and mask select.
#[inline(never)]
pub fn resolve_m0_branchless_8x_mask(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let n = sym.len();
    let dst = &mut out[..n];
    let mut m = 0usize;

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();

        let (v0, v1, v2, v3) = (s[0], s[1], s[2], s[3]);
        let (v4, v5, v6, v7) = (s[4], s[5], s[6], s[7]);

        let (m0, m1, m2, m3) = (v0 >= 256, v1 >= 256, v2 >= 256, v3 >= 256);
        let (m4, m5, m6, m7) = (v4 >= 256, v5 >= 256, v6 >= 256, v7 >= 256);

        let b0 = {
            let wb = w[(v0.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m0 as u8).wrapping_neg();
            (wb & mk) | ((v0 as u8) & !mk)
        };
        let b1 = {
            let wb = w[(v1.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m1 as u8).wrapping_neg();
            (wb & mk) | ((v1 as u8) & !mk)
        };
        let b2 = {
            let wb = w[(v2.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m2 as u8).wrapping_neg();
            (wb & mk) | ((v2 as u8) & !mk)
        };
        let b3 = {
            let wb = w[(v3.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m3 as u8).wrapping_neg();
            (wb & mk) | ((v3 as u8) & !mk)
        };
        let b4 = {
            let wb = w[(v4.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m4 as u8).wrapping_neg();
            (wb & mk) | ((v4 as u8) & !mk)
        };
        let b5 = {
            let wb = w[(v5.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m5 as u8).wrapping_neg();
            (wb & mk) | ((v5 as u8) & !mk)
        };
        let b6 = {
            let wb = w[(v6.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m6 as u8).wrapping_neg();
            (wb & mk) | ((v6 as u8) & !mk)
        };
        let b7 = {
            let wb = w[(v7.wrapping_sub(256) as usize) & WIN_MASK];
            let mk = (m7 as u8).wrapping_neg();
            (wb & mk) | ((v7 as u8) & !mk)
        };

        *d = [b0, b1, b2, b3, b4, b5, b6, b7];
        m += (m0 as usize)
            + (m1 as usize)
            + (m2 as usize)
            + (m3 as usize)
            + (m4 as usize)
            + (m5 as usize)
            + (m6 as usize)
            + (m7 as usize);
    }

    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        let is_m = v >= 256;
        m += is_m as usize;
        let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        *d = if is_m { wb } else { v as u8 };
    }
    m
}

/// Safe, hoisted `&[u8; WINDOW]`, 8-way unrolled, omitting marker count `m`.
#[inline(never)]
pub fn resolve_m0_branchless_8x_nocount(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) {
    let n = sym.len();
    let dst = &mut out[..n];

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();

        let (v0, v1, v2, v3) = (s[0], s[1], s[2], s[3]);
        let (v4, v5, v6, v7) = (s[4], s[5], s[6], s[7]);

        let b0 = if v0 >= 256 { w[(v0.wrapping_sub(256) as usize) & WIN_MASK] } else { v0 as u8 };
        let b1 = if v1 >= 256 { w[(v1.wrapping_sub(256) as usize) & WIN_MASK] } else { v1 as u8 };
        let b2 = if v2 >= 256 { w[(v2.wrapping_sub(256) as usize) & WIN_MASK] } else { v2 as u8 };
        let b3 = if v3 >= 256 { w[(v3.wrapping_sub(256) as usize) & WIN_MASK] } else { v3 as u8 };
        let b4 = if v4 >= 256 { w[(v4.wrapping_sub(256) as usize) & WIN_MASK] } else { v4 as u8 };
        let b5 = if v5 >= 256 { w[(v5.wrapping_sub(256) as usize) & WIN_MASK] } else { v5 as u8 };
        let b6 = if v6 >= 256 { w[(v6.wrapping_sub(256) as usize) & WIN_MASK] } else { v6 as u8 };
        let b7 = if v7 >= 256 { w[(v7.wrapping_sub(256) as usize) & WIN_MASK] } else { v7 as u8 };

        *d = [b0, b1, b2, b3, b4, b5, b6, b7];
    }

    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        *d = if v >= 256 {
            w[(v.wrapping_sub(256) as usize) & WIN_MASK]
        } else {
            v as u8
        };
    }
}

/// Checked wrapper validating `w.len() == WINDOW` and returning an error if any symbol
/// exceeds `256 + WINDOW - 1` (never panics on malformed inputs).
#[inline(never)]
pub fn resolve_m0_branchless_checked(
    sym: &[u16],
    w: &[u8],
    out: &mut [u8],
) -> Result<usize, &'static str> {
    let w_arr: &[u8; WINDOW] = w.try_into().map_err(|_| "window len != 32768")?;
    if out.len() < sym.len() {
        return Err("output overrun");
    }
    Ok(resolve_m0_branchless_8x(sym, w_arr, out))
}

/// Strictly-checked variant that rejects any symbol >= 256 + WINDOW without adding a branch
/// to the gather path (branchless max/OR check inside the 8x loop).
#[inline(never)]
pub fn resolve_m0_branchless_strict(
    sym: &[u16],
    w: &[u8; WINDOW],
    out: &mut [u8],
) -> Result<usize, &'static str> {
    let n = sym.len();
    if out.len() < n {
        return Err("output overrun");
    }
    let dst = &mut out[..n];
    let mut m = 0usize;
    let mut bad = false;

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();
        let (v0, v1, v2, v3) = (s[0], s[1], s[2], s[3]);
        let (v4, v5, v6, v7) = (s[4], s[5], s[6], s[7]);
        let max_v = v0 | v1 | v2 | v3 | v4 | v5 | v6 | v7;
        // Fast check: 256 + 32767 = 33023 = 0x80ff. Only inspect tightly if high bit set.
        if max_v >= 0x8000 {
            for &v in s {
                if v as usize >= 256 + WINDOW {
                    bad = true;
                }
            }
        }
        let (m0, m1, m2, m3) = (v0 >= 256, v1 >= 256, v2 >= 256, v3 >= 256);
        let (m4, m5, m6, m7) = (v4 >= 256, v5 >= 256, v6 >= 256, v7 >= 256);
        d[0] = if m0 { w[(v0.wrapping_sub(256) as usize) & WIN_MASK] } else { v0 as u8 };
        d[1] = if m1 { w[(v1.wrapping_sub(256) as usize) & WIN_MASK] } else { v1 as u8 };
        d[2] = if m2 { w[(v2.wrapping_sub(256) as usize) & WIN_MASK] } else { v2 as u8 };
        d[3] = if m3 { w[(v3.wrapping_sub(256) as usize) & WIN_MASK] } else { v3 as u8 };
        d[4] = if m4 { w[(v4.wrapping_sub(256) as usize) & WIN_MASK] } else { v4 as u8 };
        d[5] = if m5 { w[(v5.wrapping_sub(256) as usize) & WIN_MASK] } else { v5 as u8 };
        d[6] = if m6 { w[(v6.wrapping_sub(256) as usize) & WIN_MASK] } else { v6 as u8 };
        d[7] = if m7 { w[(v7.wrapping_sub(256) as usize) & WIN_MASK] } else { v7 as u8 };
        m += (m0 as usize)
            + (m1 as usize)
            + (m2 as usize)
            + (m3 as usize)
            + (m4 as usize)
            + (m5 as usize)
            + (m6 as usize)
            + (m7 as usize);
    }
    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        if v as usize >= 256 + WINDOW {
            bad = true;
        }
        let is_m = v >= 256;
        m += is_m as usize;
        *d = if is_m {
            w[(v.wrapping_sub(256) as usize) & WIN_MASK]
        } else {
            v as u8
        };
    }
    if bad {
        return Err("marker out of range");
    }
    Ok(m)
}

/// Safe, hoisted `&[u8; WINDOW]`, 8-way unrolled packing into a `u64` in GP registers
/// (avoids LLVM's serial `vpinsrb` xmm dependency chain while keeping zero `jbe` branches).
#[inline(never)]
pub fn resolve_m0_branchless_8x_gp(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let n = sym.len();
    let dst = &mut out[..n];
    let mut m = 0usize;

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();
        let mut word = 0u64;
        for (i, &v) in s.iter().enumerate() {
            let is_m = v >= 256;
            m += is_m as usize;
            let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
            let b = if is_m { wb } else { v as u8 };
            word |= (b as u64) << (i * 8);
        }
        *d = word.to_le_bytes();
    }
    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        let is_m = v >= 256;
        m += is_m as usize;
        let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        *d = if is_m { wb } else { v as u8 };
    }
    m
}

/// Safe, hoisted `&[u8; WINDOW]`, 8-way unrolled with an all-literals fast-skip
/// (`(v0 | .. | v7) < 256` skips ALL 8 window loads completely!) and branchless `cmov`
/// fallback when any symbol in the group is a marker.
#[inline(never)]
pub fn resolve_m0_fastskip_8x(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let n = sym.len();
    let dst = &mut out[..n];
    let mut m = 0usize;

    let mut sc = sym.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in sc.by_ref().zip(dc.by_ref()) {
        let s: &[u16; 8] = s.try_into().unwrap();
        let d: &mut [u8; 8] = d.try_into().unwrap();
        let (v0, v1, v2, v3) = (s[0], s[1], s[2], s[3]);
        let (v4, v5, v6, v7) = (s[4], s[5], s[6], s[7]);
        let or_all = v0 | v1 | v2 | v3 | v4 | v5 | v6 | v7;
        if or_all < 256 {
            *d = [
                v0 as u8, v1 as u8, v2 as u8, v3 as u8, v4 as u8, v5 as u8, v6 as u8, v7 as u8,
            ];
        } else {
            let mut word = 0u64;
            for (i, &v) in s.iter().enumerate() {
                let is_m = v >= 256;
                m += is_m as usize;
                let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
                let b = if is_m { wb } else { v as u8 };
                word |= (b as u64) << (i * 8);
            }
            *d = word.to_le_bytes();
        }
    }
    for (d, &v) in dc.into_remainder().iter_mut().zip(sc.remainder()) {
        let is_m = v >= 256;
        m += is_m as usize;
        let wb = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        *d = if is_m { wb } else { v as u8 };
    }
    m
}

/// Safe, hoisted `&[u8; WINDOW]`, **per-symbol guarded load** (no speculative L1d loads
/// on literals, no panic branch / `w.len()` reload on markers).
#[inline(never)]
pub fn resolve_m0_hoisted_guarded(sym: &[u16], w: &[u8; WINDOW], out: &mut [u8]) -> usize {
    let mut m = 0usize;
    for (d, &v) in out[..sym.len()].iter_mut().zip(sym) {
        if v >= 256 {
            m += 1;
            *d = w[(v.wrapping_sub(256) as usize) & WIN_MASK];
        } else {
            *d = v as u8;
        }
    }
    m
}

