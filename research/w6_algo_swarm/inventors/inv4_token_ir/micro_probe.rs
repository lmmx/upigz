#![forbid(unsafe_code)]
//! Isolated Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64`) & native micro-probe
//! for Wave 6 Inventor 4 (`inv4_token_ir`) novel primitives (`-C target-cpu=x86-64-v3`).

use std::env;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LIT_ONLY_TAG: u32 = 0xFF80_0000;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

// =========================================================================
// Group 1: DAC Pass 2 Palette Resolution Kernels (100% safe Rust, AVX2 v3)
// =========================================================================

#[inline(never)]
pub fn dac_resolve_lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    let mut chunks = buf.chunks_exact_mut(8);
    for c in &mut chunks {
        c[0] = lut[c[0] as usize];
        c[1] = lut[c[1] as usize];
        c[2] = lut[c[2] as usize];
        c[3] = lut[c[3] as usize];
        c[4] = lut[c[4] as usize];
        c[5] = lut[c[5] as usize];
        c[6] = lut[c[6] as usize];
        c[7] = lut[c[7] as usize];
    }
    for b in chunks.into_remainder() {
        *b = lut[*b as usize];
    }
}

#[inline(never)]
pub fn dac_resolve_lut256_copy(src: &[u8], dst: &mut [u8], lut: &[u8; 256]) {
    let n = src.len().min(dst.len());
    let s8 = src[..n].chunks_exact(8);
    let mut d8 = dst[..n].chunks_exact_mut(8);
    let s_rem = s8.remainder();
    for (sc, dc) in s8.zip(&mut d8) {
        dc[0] = lut[sc[0] as usize];
        dc[1] = lut[sc[1] as usize];
        dc[2] = lut[sc[2] as usize];
        dc[3] = lut[sc[3] as usize];
        dc[4] = lut[sc[4] as usize];
        dc[5] = lut[sc[5] as usize];
        dc[6] = lut[sc[6] as usize];
        dc[7] = lut[sc[7] as usize];
    }
    for (&s, d) in s_rem.iter().zip(d8.into_remainder()) {
        *d = lut[s as usize];
    }
}

/// Explicitly unrolled 4-entry SIMD compare-select (any 4 codes `c[0..4]` -> `v[0..4]`).
#[inline(never)]
pub fn dac_resolve_simd_cmp4_inplace(buf: &mut [u8], codes: &[u8; 4], vals: &[u8; 4]) {
    let (c0, c1, c2, c3) = (codes[0], codes[1], codes[2], codes[3]);
    let (v0, v1, v2, v3) = (vals[0], vals[1], vals[2], vals[3]);
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == c0 { r = v0; }
            if x == c1 { r = v1; }
            if x == c2 { r = v2; }
            if x == c3 { r = v3; }
            *b = r;
        }
    }
}

/// Explicitly unrolled 8-entry SIMD compare-select (any 8 codes `c[0..8]` -> `v[0..8]`).
#[inline(never)]
pub fn dac_resolve_simd_cmp8_inplace(buf: &mut [u8], codes: &[u8; 8], vals: &[u8; 8]) {
    let c = *codes;
    let v = *vals;
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == c[0] { r = v[0]; }
            if x == c[1] { r = v[1]; }
            if x == c[2] { r = v[2]; }
            if x == c[3] { r = v[3]; }
            if x == c[4] { r = v[4]; }
            if x == c[5] { r = v[5]; }
            if x == c[6] { r = v[6]; }
            if x == c[7] { r = v[7]; }
            *b = r;
        }
    }
}

/// Explicitly unrolled 16-entry SIMD compare-select (codes `0x80..0x8F` -> `v[0..16]`).
#[inline(never)]
pub fn dac_resolve_simd_cmp16_inplace(buf: &mut [u8], vals: &[u8; 16]) {
    let v = *vals;
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == 0x80 { r = v[0]; }
            if x == 0x81 { r = v[1]; }
            if x == 0x82 { r = v[2]; }
            if x == 0x83 { r = v[3]; }
            if x == 0x84 { r = v[4]; }
            if x == 0x85 { r = v[5]; }
            if x == 0x86 { r = v[6]; }
            if x == 0x87 { r = v[7]; }
            if x == 0x88 { r = v[8]; }
            if x == 0x89 { r = v[9]; }
            if x == 0x8A { r = v[10]; }
            if x == 0x8B { r = v[11]; }
            if x == 0x8C { r = v[12]; }
            if x == 0x8D { r = v[13]; }
            if x == 0x8E { r = v[14]; }
            if x == 0x8F { r = v[15]; }
            *b = r;
        }
    }
}

/// Explicitly unrolled 32-entry SIMD compare-select (codes `0x80..0x9F` -> `v[0..32]`).
#[inline(never)]
pub fn dac_resolve_simd_cmp32_inplace(buf: &mut [u8], vals: &[u8; 32]) {
    let v = *vals;
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == 0x80 { r = v[0]; }  if x == 0x81 { r = v[1]; }
            if x == 0x82 { r = v[2]; }  if x == 0x83 { r = v[3]; }
            if x == 0x84 { r = v[4]; }  if x == 0x85 { r = v[5]; }
            if x == 0x86 { r = v[6]; }  if x == 0x87 { r = v[7]; }
            if x == 0x88 { r = v[8]; }  if x == 0x89 { r = v[9]; }
            if x == 0x8A { r = v[10]; } if x == 0x8B { r = v[11]; }
            if x == 0x8C { r = v[12]; } if x == 0x8D { r = v[13]; }
            if x == 0x8E { r = v[14]; } if x == 0x8F { r = v[15]; }
            if x == 0x90 { r = v[16]; } if x == 0x91 { r = v[17]; }
            if x == 0x92 { r = v[18]; } if x == 0x93 { r = v[19]; }
            if x == 0x94 { r = v[20]; } if x == 0x95 { r = v[21]; }
            if x == 0x96 { r = v[22]; } if x == 0x97 { r = v[23]; }
            if x == 0x98 { r = v[24]; } if x == 0x99 { r = v[25]; }
            if x == 0x9A { r = v[26]; } if x == 0x9B { r = v[27]; }
            if x == 0x9C { r = v[28]; } if x == 0x9D { r = v[29]; }
            if x == 0x9E { r = v[30]; } if x == 0x9F { r = v[31]; }
            *b = r;
        }
    }
}

/// 16-entry copy version (for `fresh` mode: src -> dst).
#[inline(never)]
pub fn dac_resolve_simd_cmp16_copy(src: &[u8], dst: &mut [u8], vals: &[u8; 16]) {
    let v = *vals;
    let n = src.len().min(dst.len());
    for (sc, dc) in src[..n].chunks_exact(32).zip(dst[..n].chunks_exact_mut(32)) {
        for i in 0..32 {
            let x = sc[i];
            let mut r = x;
            if x == 0x80 { r = v[0]; }  if x == 0x81 { r = v[1]; }
            if x == 0x82 { r = v[2]; }  if x == 0x83 { r = v[3]; }
            if x == 0x84 { r = v[4]; }  if x == 0x85 { r = v[5]; }
            if x == 0x86 { r = v[6]; }  if x == 0x87 { r = v[7]; }
            if x == 0x88 { r = v[8]; }  if x == 0x89 { r = v[9]; }
            if x == 0x8A { r = v[10]; } if x == 0x8B { r = v[11]; }
            if x == 0x8C { r = v[12]; } if x == 0x8D { r = v[13]; }
            if x == 0x8E { r = v[14]; } if x == 0x8F { r = v[15]; }
            dc[i] = r;
        }
    }
}

// =========================================================================
// Group 2: DAC Transition & Re-Compaction Kernels
// =========================================================================

#[inline(never)]
pub fn dac_transition_u16_to_u8(
    win: &[u16; WINDOW],
    out_u8: &mut [u8; WINDOW],
    palette_src: &mut [u16; 256],
) -> usize {
    let mut used_concrete = [false; 256];
    let mut seen = [0u8; WINDOW];
    let mut markers = [0u16; 129];
    let mut n_markers = 0usize;
    for &v in win.iter() {
        if v & SYM_BASE == 0 {
            used_concrete[v as usize] = true;
        } else {
            let w = (v & 0x7FFF) as usize;
            if seen[w] == 0 {
                if n_markers < 129 {
                    markers[n_markers] = w as u16;
                }
                n_markers += 1;
                seen[w] = 1;
            }
        }
    }
    if n_markers == 0 {
        for i in 0..WINDOW {
            out_u8[i] = win[i] as u8;
        }
        return 0;
    }
    if n_markers > 128 {
        return n_markers;
    }
    let mut free_codes = [0u8; 256];
    let mut n_free = 0usize;
    for b in 128..256 {
        if !used_concrete[b] {
            free_codes[n_free] = b as u8;
            n_free += 1;
        }
    }
    for b in 0..128 {
        if !used_concrete[b] {
            free_codes[n_free] = b as u8;
            n_free += 1;
        }
    }
    if n_markers + 8 > n_free {
        return 999;
    }
    *palette_src = [0xFFFF; 256];
    for idx in 0..n_markers {
        let code = free_codes[idx];
        let w = markers[idx];
        palette_src[code as usize] = w;
        seen[w as usize] = code;
    }
    for i in 0..WINDOW {
        let v = win[i];
        out_u8[i] = if v & SYM_BASE == 0 {
            v as u8
        } else {
            seen[(v & 0x7FFF) as usize]
        };
    }
    n_markers
}

#[inline(never)]
pub fn dac_recompact_scan_u8(win: &[u8; WINDOW], palette_src: &[u16; 256]) -> usize {
    let mut present = [false; 256];
    for &b in win.iter() {
        present[b as usize] = true;
    }
    let mut live = 0usize;
    for c in 0..256 {
        if palette_src[c] != 0xFFFF && present[c] {
            live += 1;
        }
    }
    live
}

// =========================================================================
// Group 3: CCIR Pass 1 (u16 & post-extinct u8 ring) + Pass 2 Replay Probes
// =========================================================================

/// Realistic L2-copy match helper (32B fast path, mirroring W5 L2).
#[inline(always)]
fn copy_match_u8_fast(out: &mut [u8], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    if dst >= 32 && o + 32 <= out.len() {
        let w: [u8; 32] = out[s..s + 32].try_into().unwrap();
        out[o..o + 32].copy_from_slice(&w);
        if len > 32 {
            let mut f = 32usize;
            while f < len {
                if f + 32 <= dst && o + f + 32 <= out.len() {
                    let w: [u8; 32] = out[s + f..s + f + 32].try_into().unwrap();
                    out[o + f..o + f + 32].copy_from_slice(&w);
                    f += 32;
                } else {
                    for i in f..len {
                        out[o + i] = out[s + i];
                    }
                    break;
                }
            }
        }
    } else if dst >= len {
        out.copy_within(s..s + len, o);
    } else {
        for i in 0..len {
            out[o + i] = out[s + i];
        }
    }
}

/// Pass 1 M3a baseline vs CCIR on `u16` RingLinear (mixed concrete + tainted matches).
#[inline(never)]
pub fn ccir_pass1_u16<const K: usize>(
    ring: &mut [u16],
    ops: &[(u8, u16, u16)], // (0, b, 0) = lit, (1, len, dist) = match
    lits: &mut Vec<u8>,
    cmds: &mut Vec<u32>,
) -> usize {
    let mut o = WINDOW;
    let rewind_at = ring.len() - 512;
    let mut lit_run = 0u32;
    let mut total = 0usize;
    for &(kind, a, b) in ops {
        if o >= rewind_at {
            ring.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
        }
        if kind == 0 {
            let byte = a as u8;
            ring[o] = byte as u16;
            o += 1;
            lits.push(byte);
            lit_run += 1;
            total += 1;
        } else {
            let len = a as usize;
            let dist = b as usize;
            let s = o - dist;
            if K > 0 && len <= K && dist >= len {
                // Single pass over `len` u16s: copy into ring + compute OR + narrow into [u8; 8]
                let mut or_v = 0u16;
                let mut tmp = [0u8; 8];
                for i in 0..len {
                    let v = ring[s + i];
                    or_v |= v;
                    ring[o + i] = v;
                    tmp[i] = v as u8;
                }
                o += len;
                total += len;
                if (or_v & SYM_BASE) == 0 {
                    lits.extend_from_slice(&tmp[..len]);
                    lit_run += len as u32;
                    continue;
                }
            } else {
                if dist >= 16 && len <= 16 && o + 16 <= ring.len() {
                    let w: [u16; 16] = ring[s..s + 16].try_into().unwrap();
                    ring[o..o + 16].copy_from_slice(&w);
                } else if dist >= len {
                    ring.copy_within(s..s + len, o);
                } else {
                    for i in 0..len {
                        ring[o + i] = ring[s + i];
                    }
                }
                o += len;
                total += len;
            }
            while lit_run > 510 {
                let c = lit_run.min(MAX_LIT_ONLY);
                cmds.push(LIT_ONLY_TAG | c);
                lit_run -= c;
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
            lit_run = 0;
        }
    }
    while lit_run > 0 {
        let c = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | c);
        lit_run -= c;
    }
    total
}

/// Pass 1 post-extinction `u8` RingLinear + unconditional CCIR K-inlining (for `fresh` mode!).
#[inline(never)]
pub fn ccir_pass1_u8_extinct<const K: usize>(
    ring: &mut [u8],
    ops: &[(u8, u16, u16)],
    lits: &mut Vec<u8>,
    cmds: &mut Vec<u32>,
) -> usize {
    let mut o = WINDOW;
    let rewind_at = ring.len() - 512;
    let mut lit_run = 0u32;
    let mut total = 0usize;
    for &(kind, a, b) in ops {
        if o >= rewind_at {
            ring.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
        }
        if kind == 0 {
            let byte = a as u8;
            ring[o] = byte;
            o += 1;
            lits.push(byte);
            lit_run += 1;
            total += 1;
        } else {
            let len = a as usize;
            let dist = b as usize;
            copy_match_u8_fast(ring, o, dist, len);
            if K > 0 && len <= K {
                lits.extend_from_slice(&ring[o..o + len]);
                lit_run += len as u32;
                o += len;
                total += len;
                continue;
            }
            o += len;
            total += len;
            while lit_run > 510 {
                let c = lit_run.min(MAX_LIT_ONLY);
                cmds.push(LIT_ONLY_TAG | c);
                lit_run -= c;
            }
            cmds.push((lit_run << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32));
            lit_run = 0;
        }
    }
    while lit_run > 0 {
        let c = lit_run.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | c);
        lit_run -= c;
    }
    total
}

/// Pass 2 Token Replay (exact mirror of W5 `replay_prefix_bce_crc_stripe` core loop).
#[inline(never)]
pub fn ccir_pass2_replay(lits: &[u8], lits_len: usize, cmds: &[u32], out: &mut [u8]) -> usize {
    let mut o = WINDOW; // start after 32K pre-filled window
    let mut lp = 0usize;
    let out_safe = out.len() - 322;
    for &cmd in cmds {
        if cmd < LIT_ONLY_TAG {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run <= 8 {
                let lw: &[u8; 8] = lits[lp..lp + 8].try_into().unwrap();
                let dw: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                *dw = *lw;
            } else if o + lit_run <= out_safe && lp + lit_run <= lits_len {
                out[o..o + lit_run].copy_from_slice(&lits[lp..lp + lit_run]);
            }
            lp += lit_run;
            o += lit_run;
            copy_match_u8_fast(out, o, dist, len);
            o += len;
        } else {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out[o..o + n].copy_from_slice(&lits[lp..lp + n]);
            lp += n;
            o += n;
        }
    }
    o - WINDOW
}

fn make_test_buf(n: usize, taint_pct: usize, k_pal: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    for b in &mut buf {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let r = (rng % 100) as usize;
        if r < taint_pct {
            *b = 0x80u8.wrapping_add(((rng >> 16) as usize % k_pal) as u8);
        } else {
            *b = 32 + ((rng >> 24) as u8 % 95);
        }
    }
    buf
}

fn make_binary_ops(n_matches: usize) -> Vec<(u8, u16, u16)> {
    // Mirrors cg_binary-8: ~1.67 lits per match, avg match len ~7.8
    let mut ops = Vec::with_capacity(n_matches * 3);
    let mut rng = 0xCAFE_BABE_DEAD_BEEFu64;
    for _ in 0..n_matches {
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
        let n_lits = match rng % 10 {
            0..=3 => 0,
            4..=6 => 1,
            7..=8 => 2,
            _ => 5,
        };
        for _ in 0..n_lits {
            rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
            ops.push((0, (32 + (rng % 90)) as u16, 0));
        }
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
        let r = rng % 100;
        let len = if r < 17 { 3 } else if r < 37 { 4 } else if r < 53 { 5 }
            else if r < 64 { 6 } else if r < 77 { 8 } else if r < 94 { 12 } else { 24 };
        let dist = 1 + ((rng >> 16) % 16384) as u16;
        ops.push((1, len, dist));
    }
    ops
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("native");
    let n = 4 * 1024 * 1024usize;

    let mut lut = [0u8; 256];
    for i in 0..256 {
        lut[i] = if i < 128 { i as u8 } else { b'A' + (i as u8 & 31) };
    }
    let codes4 = [0x80u8, 0x81, 0x82, 0x83];
    let codes8 = [0x80u8, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87];
    let vals4: [u8; 4] = lut[128..132].try_into().unwrap();
    let vals8: [u8; 8] = lut[128..136].try_into().unwrap();
    let vals16: [u8; 16] = lut[128..144].try_into().unwrap();
    let vals32: [u8; 32] = lut[128..160].try_into().unwrap();

    if mode != "native" {
        match mode {
            "noop_buf" => {
                let b = make_test_buf(n, 27, 40);
                black_box(&b);
            }
            "lut256_inplace" => {
                let mut b = make_test_buf(n, 27, 40);
                dac_resolve_lut256_inplace(black_box(&mut b), black_box(&lut));
                black_box(&b);
            }
            "lut256_copy" => {
                let s = make_test_buf(n, 27, 40);
                let mut d = vec![0u8; n];
                dac_resolve_lut256_copy(black_box(&s), black_box(&mut d), black_box(&lut));
                black_box(&d);
            }
            "simd_cmp4" => {
                let mut b = make_test_buf(n, 27, 4);
                dac_resolve_simd_cmp4_inplace(black_box(&mut b), black_box(&codes4), black_box(&vals4));
                black_box(&b);
            }
            "simd_cmp8" => {
                let mut b = make_test_buf(n, 27, 8);
                dac_resolve_simd_cmp8_inplace(black_box(&mut b), black_box(&codes8), black_box(&vals8));
                black_box(&b);
            }
            "simd_cmp16" => {
                let mut b = make_test_buf(n, 27, 16);
                dac_resolve_simd_cmp16_inplace(black_box(&mut b), black_box(&vals16));
                black_box(&b);
            }
            "simd_cmp16_copy" => {
                let s = make_test_buf(n, 27, 16);
                let mut d = vec![0u8; n];
                dac_resolve_simd_cmp16_copy(black_box(&s), black_box(&mut d), black_box(&vals16));
                black_box(&d);
            }
            "simd_cmp32" => {
                let mut b = make_test_buf(n, 27, 32);
                dac_resolve_simd_cmp32_inplace(black_box(&mut b), black_box(&vals32));
                black_box(&b);
            }
            "trans_u16" => {
                let mut win = [0u16; WINDOW];
                for i in 0..WINDOW {
                    win[i] = if i % 3 == 0 { SYM_BASE | ((i % 46) as u16 * 17) } else { (32 + (i % 90)) as u16 };
                }
                let mut out = [0u8; WINDOW];
                let mut pal = [0xFFFFu16; 256];
                for _ in 0..64 {
                    black_box(dac_transition_u16_to_u8(black_box(&win), black_box(&mut out), black_box(&mut pal)));
                }
            }
            "recomp_u8" => {
                let b = make_test_buf(WINDOW, 27, 40);
                let win: [u8; WINDOW] = b.try_into().unwrap();
                let mut pal = [0xFFFFu16; 256];
                for c in 128..168 { pal[c] = c as u16; }
                for _ in 0..64 {
                    black_box(dac_recompact_scan_u8(black_box(&win), black_box(&pal)));
                }
            }
            "ccir_p1_base" | "ccir_p1_k4" | "ccir_p1_k6" | "ccir_p1_k8"
            | "ccir_u8_base" | "ccir_u8_k6" | "ccir_u8_k8" => {
                let ops = make_binary_ops(250_000); // ~2.3 MB output
                let mut lits = Vec::with_capacity(2_500_000);
                let mut cmds = Vec::with_capacity(300_000);
                let total = if mode.starts_with("ccir_u8") {
                    let mut ring = vec![65u8; WINDOW + 65_536 + 512];
                    match mode {
                        "ccir_u8_base" => ccir_pass1_u8_extinct::<0>(&mut ring, &ops, &mut lits, &mut cmds),
                        "ccir_u8_k6" => ccir_pass1_u8_extinct::<6>(&mut ring, &ops, &mut lits, &mut cmds),
                        _ => ccir_pass1_u8_extinct::<8>(&mut ring, &ops, &mut lits, &mut cmds),
                    }
                } else {
                    let mut ring = vec![0u16; WINDOW + 65_536 + 512];
                    for i in 0..WINDOW {
                        // ~15% tainted (like cg_binary-8 256K)
                        ring[i] = if i % 7 == 0 { SYM_BASE | (i as u16) } else { (32 + (i % 90)) as u16 };
                    }
                    match mode {
                        "ccir_p1_base" => ccir_pass1_u16::<0>(&mut ring, &ops, &mut lits, &mut cmds),
                        "ccir_p1_k4" => ccir_pass1_u16::<4>(&mut ring, &ops, &mut lits, &mut cmds),
                        "ccir_p1_k6" => ccir_pass1_u16::<6>(&mut ring, &ops, &mut lits, &mut cmds),
                        _ => ccir_pass1_u16::<8>(&mut ring, &ops, &mut lits, &mut cmds),
                    }
                };
                let lits_len = lits.len();
                lits.extend_from_slice(&[0u8; 8]);
                let mut out = vec![65u8; WINDOW + total + 512];
                let got = ccir_pass2_replay(black_box(&lits), lits_len, black_box(&cmds), black_box(&mut out));
                assert_eq!(got, total);
                black_box(&out);
            }
            _ => panic!("unknown mode {}", mode),
        }
        return;
    }

    let iters = 30;
    fn bench_inplace(name: &str, orig: &[u8], iters: usize, mut f: impl FnMut(&mut [u8])) {
        let mut work = orig.to_vec();
        f(black_box(&mut work));
        let mut total_s = 0.0f64;
        for _ in 0..iters {
            work.copy_from_slice(orig);
            let t0 = Instant::now();
            f(black_box(&mut work));
            total_s += t0.elapsed().as_secs_f64();
            black_box(&work);
        }
        let bytes = (orig.len() * iters) as f64;
        println!("{:24}: {:6.2} GB/s | {:.3} ns/B", name, bytes / total_s / 1e9, total_s * 1e9 / bytes);
    }

    let orig27_4 = make_test_buf(n, 27, 4);
    let orig27_8 = make_test_buf(n, 27, 8);
    let orig27_16 = make_test_buf(n, 27, 16);
    let orig27_32 = make_test_buf(n, 27, 32);
    let orig27_64 = make_test_buf(n, 27, 64);

    bench_inplace("simd_cmp4_inplace", &orig27_4, iters, |w| dac_resolve_simd_cmp4_inplace(w, &codes4, &vals4));
    bench_inplace("simd_cmp8_inplace", &orig27_8, iters, |w| dac_resolve_simd_cmp8_inplace(w, &codes8, &vals8));
    bench_inplace("simd_cmp16_inplace", &orig27_16, iters, |w| dac_resolve_simd_cmp16_inplace(w, &vals16));
    bench_inplace("simd_cmp32_inplace", &orig27_32, iters, |w| dac_resolve_simd_cmp32_inplace(w, &vals32));
    bench_inplace("lut256_inplace", &orig27_64, iters, |w| dac_resolve_lut256_inplace(w, &lut));
    {
        let mut dst = vec![0u8; n];
        dac_resolve_simd_cmp16_copy(&orig27_16, &mut dst, &vals16);
        let t0 = Instant::now();
        for _ in 0..iters {
            dac_resolve_simd_cmp16_copy(black_box(&orig27_16), black_box(&mut dst), &vals16);
            black_box(&dst);
        }
        let dt = t0.elapsed().as_secs_f64();
        let bytes = (n * iters) as f64;
        println!("{:24}: {:6.2} GB/s | {:.3} ns/B", "simd_cmp16_copy", bytes / dt / 1e9, dt * 1e9 / bytes);
    }
    {
        let mut dst = vec![0u8; n];
        dac_resolve_lut256_copy(&orig27_64, &mut dst, &lut);
        let t0 = Instant::now();
        for _ in 0..iters {
            dac_resolve_lut256_copy(black_box(&orig27_64), black_box(&mut dst), &lut);
            black_box(&dst);
        }
        let dt = t0.elapsed().as_secs_f64();
        let bytes = (n * iters) as f64;
        println!("{:24}: {:6.2} GB/s | {:.3} ns/B", "lut256_copy", bytes / dt / 1e9, dt * 1e9 / bytes);
    }
}
