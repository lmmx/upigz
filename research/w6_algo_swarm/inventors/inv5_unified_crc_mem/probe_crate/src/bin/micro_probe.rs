#![forbid(unsafe_code)]
//! Extended isolated micro-probes for Inventor 5 novel primitives:
//! - 16 KiB L1-hot stripe fused palette resolve + CRC-32
//! - Tiered SIMD auto-vectorized kernels for m in {1, 4, 8, 16, 24, 32, 48, 255}
//! - Pass-1 GF(2) CRC-32 basis accumulation probe (constructor-first comparison vs fused stripe CRC)
//! - Window census, u16->u8 conversion, Phi_u8 vs Phi_u16, 32 KiB slab overlap copy

use std::env;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const STRIPE_16K: usize = 16_384;
const STRIPE_64K: usize = 65_536;
const SYM_BASE: u16 = 0x8000;

fn gen_palette_buf(len: usize, m: usize, taint_pct: usize) -> Vec<u8> {
    let mut s = 0x1234_5678_9ABC_DEF0u64 ^ (m as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = vec![0u8; len];
    let base = (256 - m) as u8;
    let mut i = 0usize;
    while i < len {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let is_taint = ((s as usize) % 100) < taint_pct;
        let rlen = (1 + ((s >> 8) as usize % 4)).min(len - i);
        for k in 0..rlen {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            out[i + k] = if is_taint && m > 0 {
                base.wrapping_add(((s as usize) % m) as u8)
            } else {
                0x20 + ((s as usize) % 95) as u8
            };
        }
        i += rlen;
    }
    out
}

fn make_lut256(m: usize) -> [u8; 256] {
    let mut lut = [0u8; 256];
    for i in 0..256 { lut[i] = i as u8; }
    let base = 256 - m;
    for r in 0..m { lut[base + r] = b'a' + (r % 26) as u8; }
    lut
}

#[inline(never)]
pub fn resolve_lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
    let (chunks, rem) = buf.as_chunks_mut::<8>();
    for c in chunks {
        c[0] = lut[c[0] as usize];
        c[1] = lut[c[1] as usize];
        c[2] = lut[c[2] as usize];
        c[3] = lut[c[3] as usize];
        c[4] = lut[c[4] as usize];
        c[5] = lut[c[5] as usize];
        c[6] = lut[c[6] as usize];
        c[7] = lut[c[7] as usize];
    }
    for b in rem { *b = lut[*b as usize]; }
}

#[inline(never)]
pub fn resolve_simd_m1_inplace(buf: &mut [u8], c0: u8, v0: u8) {
    for b in buf.iter_mut() {
        let x = *b;
        *b = if x == c0 { v0 } else { x };
    }
}

#[inline(never)]
pub fn resolve_simd_m4_inplace(buf: &mut [u8], codes: &[u8; 4], vals: &[u8; 4]) {
    let (c0, c1, c2, c3) = (codes[0], codes[1], codes[2], codes[3]);
    let (v0, v1, v2, v3) = (vals[0], vals[1], vals[2], vals[3]);
    for b in buf.iter_mut() {
        let x = *b;
        let mut r = x;
        if x == c0 { r = v0; }
        if x == c1 { r = v1; }
        if x == c2 { r = v2; }
        if x == c3 { r = v3; }
        *b = r;
    }
}

/// Arbitrary-code 8-way SIMD compare-select (works for ANY 8 code bytes, no contiguity required!)
/// IMPORTANT: To avoid chaining a replaced concrete value matching a LATER code, we match
/// against the ORIGINAL `x` while updating `r`! Since codes P are disjoint from concrete bytes C,
/// any replacement `r = vals[i]` is in C (never in P), and each `x` matches at most one `codes[i]`.
#[inline(never)]
pub fn resolve_simd_m8_inplace(buf: &mut [u8], codes: &[u8; 8], vals: &[u8; 8]) {
    let (c0, c1, c2, c3, c4, c5, c6, c7) = (
        codes[0], codes[1], codes[2], codes[3], codes[4], codes[5], codes[6], codes[7],
    );
    let (v0, v1, v2, v3, v4, v5, v6, v7) = (
        vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7],
    );
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == c0 { r = v0; }
            if x == c1 { r = v1; }
            if x == c2 { r = v2; }
            if x == c3 { r = v3; }
            if x == c4 { r = v4; }
            if x == c5 { r = v5; }
            if x == c6 { r = v6; }
            if x == c7 { r = v7; }
            *b = r;
        }
    }
    let rem = buf.len() & !31;
    for b in &mut buf[rem..] {
        let x = *b;
        let mut r = x;
        for i in 0..8 {
            if x == codes[i] { r = vals[i]; }
        }
        *b = r;
    }
}

/// Multi-pass L1-hot 16 KiB stripe resolver using 8-way SIMD passes (`k` passes = `8*k` entries).
/// Correct because codes P are disjoint from concrete replacement values `vals[i]`!
#[inline(never)]
pub fn resolve_multipass_8way_16k_crc(buf: &mut [u8], codes: &[u8], vals: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    let n_groups = (codes.len() + 7) / 8;
    // Pad last group with duplicate of last code/val so every pass is full 8-way
    let mut c_groups = [[0u8; 8]; 8];
    let mut v_groups = [[0u8; 8]; 8];
    for g in 0..n_groups {
        for j in 0..8 {
            let idx = (g * 8 + j).min(codes.len() - 1);
            c_groups[g][j] = codes[idx];
            v_groups[g][j] = vals[idx];
        }
    }
    for stripe in buf.chunks_mut(STRIPE_16K) {
        for g in 0..n_groups {
            resolve_simd_m8_inplace(stripe, &c_groups[g], &v_groups[g]);
        }
        h.update(stripe);
    }
    h.finalize()
}

#[inline(never)]
pub fn resolve_fused_lut256_16k_crc(buf: &mut [u8], lut: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(STRIPE_16K) {
        resolve_lut256_inplace(stripe, lut);
        h.update(stripe);
    }
    h.finalize()
}

#[inline(never)]
pub fn resolve_fused_lut256_64k_crc(buf: &mut [u8], lut: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(STRIPE_64K) {
        resolve_lut256_inplace(stripe, lut);
        h.update(stripe);
    }
    h.finalize()
}

#[inline(never)]
pub fn resolve_fused_m4_16k_crc(buf: &mut [u8], codes: &[u8; 4], vals: &[u8; 4]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(STRIPE_16K) {
        resolve_simd_m4_inplace(stripe, codes, vals);
        h.update(stripe);
    }
    h.finalize()
}

#[inline(never)]
pub fn resolve_fused_m1_16k_crc(buf: &mut [u8], c0: u8, v0: u8) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(STRIPE_16K) {
        resolve_simd_m1_inplace(stripe, c0, v0);
        h.update(stripe);
    }
    h.finalize()
}

/// Constructor-first measurement of Pass-1 GF(2) CRC-32 basis accumulation over a 64 KiB stripe:
/// For each marker byte S[i] = p_r, XOR precomputed x^{8*(len-1-i)+32} mod P(x) into basis[r].
#[inline(never)]
pub fn gf2_basis_accum_stripe(buf: &[u8], thresh: u8, shift_tbl: &[u32; STRIPE_64K], basis: &mut [u32; 128]) {
    let n = buf.len().min(STRIPE_64K);
    for i in 0..n {
        let b = buf[i];
        if b >= thresh {
            basis[(b - thresh) as usize] ^= shift_tbl[n - 1 - i];
        }
    }
}

#[inline(never)]
pub fn slab_overlap_copy_32k(src: &[u8; WINDOW], dst: &mut [u8; WINDOW]) {
    dst.copy_from_slice(src);
}

#[inline(never)]
pub fn window_u16_to_palette_u8(win: &[u16; WINDOW], id_to_code: &[u8; WINDOW], dst: &mut [u8; WINDOW]) {
    for i in 0..WINDOW {
        let v = win[i];
        dst[i] = if v & SYM_BASE == 0 {
            v as u8
        } else {
            id_to_code[(v & 0x7FFF) as usize]
        };
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("bench");
    let size: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2 * 1024 * 1024);
    let taint_pct: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(30);

    let mut codes64 = [0u8; 64];
    let mut vals64 = [0u8; 64];
    for i in 0..64 {
        codes64[i] = (256 - 64 + i) as u8;
        vals64[i] = b'a' + (i % 26) as u8;
    }
    let lut = make_lut256(64);
    let c4 = [0xFC, 0xFD, 0xFE, 0xFF];
    let v4 = [b'a', b'b', b'c', b'd'];

    if mode == "cg" {
        let kernel = args.get(4).map(|s| s.as_str()).expect("kernel");
        let mut buf = gen_palette_buf(size, 64, taint_pct);
        match kernel {
            "noop" => { black_box(&mut buf); }
            "fused_m1_16k" => { black_box(resolve_fused_m1_16k_crc(black_box(&mut buf), 0xFF, b'a')); }
            "fused_m4_16k" => { black_box(resolve_fused_m4_16k_crc(black_box(&mut buf), black_box(&c4), black_box(&v4))); }
            "fused_m8_16k" => { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[56..64]), black_box(&vals64[56..64]))); }
            "fused_m16_16k" => { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[48..64]), black_box(&vals64[48..64]))); }
            "fused_m24_16k" => { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[40..64]), black_box(&vals64[40..64]))); }
            "fused_m32_16k" => { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[32..64]), black_box(&vals64[32..64]))); }
            "fused_m40_16k" => { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[24..64]), black_box(&vals64[24..64]))); }
            "fused_lut256_16k" => { black_box(resolve_fused_lut256_16k_crc(black_box(&mut buf), black_box(&lut))); }
            "fused_lut256_64k" => { black_box(resolve_fused_lut256_64k_crc(black_box(&mut buf), black_box(&lut))); }
            "gf2_basis_30pct" => {
                let shift_tbl: Box<[u32; STRIPE_64K]> = vec![0xEDB8_8320u32; STRIPE_64K].try_into().unwrap();
                let mut basis = [0u32; 128];
                for st in buf.chunks(STRIPE_64K) {
                    gf2_basis_accum_stripe(black_box(st), 192, black_box(&shift_tbl), black_box(&mut basis));
                }
                black_box(basis);
            }
            "u16_to_u8_conv" => {
                let mut win = Box::new([0u16; WINDOW]);
                for i in 0..WINDOW { win[i] = if i % 3 == 0 { SYM_BASE | (i % 64) as u16 } else { b'a' as u16 }; }
                let id2c = Box::new([0xC0u8; WINDOW]);
                let mut dst = Box::new([0u8; WINDOW]);
                for _ in 0..100 {
                    window_u16_to_palette_u8(black_box(&win), black_box(&id2c), black_box(&mut dst));
                }
                black_box(&dst);
            }
            "slab_copy_32k" => {
                let src = Box::new([0x55u8; WINDOW]);
                let mut dst = Box::new([0u8; WINDOW]);
                for _ in 0..100 {
                    slab_overlap_copy_32k(black_box(&src), black_box(&mut dst));
                }
                black_box(&dst);
            }
            other => panic!("unknown {other}"),
        }
        return;
    }

    // Native bench
    let orig = gen_palette_buf(size, 64, taint_pct);
    let mut buf = orig.clone();
    let rounds = 40usize;
    macro_rules! time_it {
        ($name:expr, $body:block) => {{
            for _ in 0..3 { buf.copy_from_slice(&orig); $body }
            let mut best_ns = u128::MAX;
            for _ in 0..rounds {
                buf.copy_from_slice(&orig);
                let t0 = Instant::now();
                $body
                let dt = t0.elapsed().as_nanos();
                if dt < best_ns { best_ns = dt; }
            }
            println!("{:<22} {:>7.3} GB/s  ({:.3} ns/B)", $name, (size as f64)/(best_ns as f64), (best_ns as f64)/(size as f64));
        }};
    }
    println!("=== Native 16K-Stripe Fused Resolve+CRC (size={} B, taint={}%) ===", size, taint_pct);
    time_it!("fused_m1_16k", { black_box(resolve_fused_m1_16k_crc(black_box(&mut buf), 0xFF, b'a')); });
    time_it!("fused_m4_16k", { black_box(resolve_fused_m4_16k_crc(black_box(&mut buf), black_box(&c4), black_box(&v4))); });
    time_it!("fused_m8_16k", { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[56..64]), black_box(&vals64[56..64]))); });
    time_it!("fused_m16_16k", { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[48..64]), black_box(&vals64[48..64]))); });
    time_it!("fused_m24_16k", { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[40..64]), black_box(&vals64[40..64]))); });
    time_it!("fused_m32_16k", { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[32..64]), black_box(&vals64[32..64]))); });
    time_it!("fused_m40_16k", { black_box(resolve_multipass_8way_16k_crc(black_box(&mut buf), black_box(&codes64[24..64]), black_box(&vals64[24..64]))); });
    time_it!("fused_lut256_16k", { black_box(resolve_fused_lut256_16k_crc(black_box(&mut buf), black_box(&lut))); });
    time_it!("fused_lut256_64k", { black_box(resolve_fused_lut256_64k_crc(black_box(&mut buf), black_box(&lut))); });
}
