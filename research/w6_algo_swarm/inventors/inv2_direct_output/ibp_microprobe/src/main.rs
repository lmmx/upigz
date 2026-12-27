#![forbid(unsafe_code)]
//! Isolated Cachegrind & native micro-probes for every novel primitive in
//! IBP-Direct (Mechanism 1) and DIOP-IBP (Mechanism 2).
//! 100% portable `#![forbid(unsafe_code)]` safe Rust (zero `unsafe`, zero `#[target_feature]`).

use std::env;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;

/// Novel Primitive 1a: 32 KiB u16 window census (used concrete bytes + distinct markers, early exit if > max_pal)
#[inline(never)]
pub fn probe_window_dom_census(
    win: &[u16; WINDOW],
    seen_gen: &mut [u16; WINDOW],
    gen_id: u16,
    max_pal: usize,
    dom_out: &mut [u16; 256],
) -> (usize, [u64; 4]) {
    let mut used = [0u64; 4];
    let mut u = 0usize;
    for &s in win.iter() {
        if s & SYM_BASE == 0 {
            let b = s as u8;
            used[(b >> 6) as usize] |= 1u64 << (b & 63);
        } else {
            let w = (s & 0x7FFF) as usize;
            if seen_gen[w] != gen_id {
                seen_gen[w] = gen_id;
                if u >= max_pal {
                    return (usize::MAX, used);
                }
                dom_out[u] = w as u16;
                u += 1;
            }
        }
    }
    (u, used)
}

/// Novel Primitive 1b: Encode 32 KiB u16 window -> u8 staging window using marker_to_alias table
#[inline(never)]
pub fn probe_encode_win_u16_to_u8(
    win: &[u16; WINDOW],
    marker_to_alias: &[u8; WINDOW],
    dst: &mut [u8; WINDOW],
) {
    for i in 0..WINDOW {
        let s = win[i];
        dst[i] = if s & SYM_BASE == 0 {
            s as u8
        } else {
            marker_to_alias[(s & 0x7FFF) as usize]
        };
    }
}

/// Novel Primitive 2a: General-256 LUT in-place resolve (8-way unrolled safe Rust)
#[inline(never)]
pub fn probe_resolve_lut256_inplace(buf: &mut [u8], lut: &[u8; 256]) {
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
    for b in rem {
        *b = lut[*b as usize];
    }
}

/// Novel Primitive 2b: Portable safe Rust Tier-8 mux (aliases 0x80..0x87, concrete < 0x80)
#[inline(never)]
pub fn probe_resolve_tier8_mux(buf: &mut [u8], t: &[u8; 8]) {
    let (t0, t1, t2, t3) = (t[0], t[1], t[2], t[3]);
    let (t4, t5, t6, t7) = (t[4], t[5], t[6], t[7]);
    let (chunks, rem) = buf.as_chunks_mut::<32>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let b0 = (b & 1) != 0;
            let b1 = (b & 2) != 0;
            let b2 = (b & 4) != 0;
            let v0 = if b0 { t1 } else { t0 };
            let v1 = if b0 { t3 } else { t2 };
            let v2 = if b0 { t5 } else { t4 };
            let v3 = if b0 { t7 } else { t6 };
            let w0 = if b1 { v1 } else { v0 };
            let w1 = if b1 { v3 } else { v2 };
            let mapped = if b2 { w1 } else { w0 };
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 7) as usize]; }
    }
}

/// Novel Primitive 2c: Portable safe Rust Tier-16 mux (aliases 0x80..0x8F, concrete < 0x80)
#[inline(never)]
pub fn probe_resolve_tier16_mux(buf: &mut [u8], t: &[u8; 16]) {
    let (t0, t1, t2, t3) = (t[0], t[1], t[2], t[3]);
    let (t4, t5, t6, t7) = (t[4], t[5], t[6], t[7]);
    let (t8, t9, t10, t11) = (t[8], t[9], t[10], t[11]);
    let (t12, t13, t14, t15) = (t[12], t[13], t[14], t[15]);
    let (chunks, rem) = buf.as_chunks_mut::<32>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let b0 = (b & 1) != 0;
            let b1 = (b & 2) != 0;
            let b2 = (b & 4) != 0;
            let b3 = (b & 8) != 0;
            let v0 = if b0 { t1 } else { t0 };
            let v1 = if b0 { t3 } else { t2 };
            let v2 = if b0 { t5 } else { t4 };
            let v3 = if b0 { t7 } else { t6 };
            let v4 = if b0 { t9 } else { t8 };
            let v5 = if b0 { t11 } else { t10 };
            let v6 = if b0 { t13 } else { t12 };
            let v7 = if b0 { t15 } else { t14 };
            let w0 = if b1 { v1 } else { v0 };
            let w1 = if b1 { v3 } else { v2 };
            let w2 = if b1 { v5 } else { v4 };
            let w3 = if b1 { v7 } else { v6 };
            let x0 = if b2 { w1 } else { w0 };
            let x1 = if b2 { w3 } else { w2 };
            let mapped = if b3 { x1 } else { x0 };
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 15) as usize]; }
    }
}

/// Novel Primitive 2d: Portable safe Rust Tier-16 fused shift (src -> dst, hoisted scalars!)
#[inline(never)]
pub fn probe_diop_shift_tier16_mux(src: &[u8], dst: &mut [u8], t: &[u8; 16]) {
    let (t0, t1, t2, t3) = (t[0], t[1], t[2], t[3]);
    let (t4, t5, t6, t7) = (t[4], t[5], t[6], t[7]);
    let (t8, t9, t10, t11) = (t[8], t[9], t[10], t[11]);
    let (t12, t13, t14, t15) = (t[12], t[13], t[14], t[15]);
    let (sc, sr) = src.as_chunks::<32>();
    let (dc, dr) = dst.as_chunks_mut::<32>();
    for (s_blk, d_blk) in sc.iter().zip(dc.iter_mut()) {
        for i in 0..32 {
            let b = s_blk[i];
            let b0 = (b & 1) != 0;
            let b1 = (b & 2) != 0;
            let b2 = (b & 4) != 0;
            let b3 = (b & 8) != 0;
            let v0 = if b0 { t1 } else { t0 };
            let v1 = if b0 { t3 } else { t2 };
            let v2 = if b0 { t5 } else { t4 };
            let v3 = if b0 { t7 } else { t6 };
            let v4 = if b0 { t9 } else { t8 };
            let v5 = if b0 { t11 } else { t10 };
            let v6 = if b0 { t13 } else { t12 };
            let v7 = if b0 { t15 } else { t14 };
            let w0 = if b1 { v1 } else { v0 };
            let w1 = if b1 { v3 } else { v2 };
            let w2 = if b1 { v5 } else { v4 };
            let w3 = if b1 { v7 } else { v6 };
            let x0 = if b2 { w1 } else { w0 };
            let x1 = if b2 { w3 } else { w2 };
            let mapped = if b3 { x1 } else { x0 };
            d_blk[i] = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for (&s, d) in sr.iter().zip(dr.iter_mut()) {
        *d = if s & 0x80 != 0 { t[(s & 15) as usize] } else { s };
    }
}

/// Novel Primitive 2e: DIOP Fused Resolve + Shift (src -> dst, General-256 8-way unrolled)
#[inline(never)]
pub fn probe_diop_shift_lut256(src: &[u8], dst: &mut [u8], lut: &[u8; 256]) {
    let (sc, sr) = src.as_chunks::<8>();
    let (dc, dr) = dst.as_chunks_mut::<8>();
    for (s, d) in sc.iter().zip(dc.iter_mut()) {
        d[0] = lut[s[0] as usize];
        d[1] = lut[s[1] as usize];
        d[2] = lut[s[2] as usize];
        d[3] = lut[s[3] as usize];
        d[4] = lut[s[4] as usize];
        d[5] = lut[s[5] as usize];
        d[6] = lut[s[6] as usize];
        d[7] = lut[s[7] as usize];
    }
    for (&s, d) in sr.iter().zip(dr.iter_mut()) {
        *d = lut[s as usize];
    }
}

/// Novel Primitive 2f: Portable safe Rust Tier-8 fused shift (src -> dst)
#[inline(never)]
pub fn probe_diop_shift_tier8_mux(src: &[u8], dst: &mut [u8], t: &[u8; 8]) {
    let (t0, t1, t2, t3) = (t[0], t[1], t[2], t[3]);
    let (t4, t5, t6, t7) = (t[4], t[5], t[6], t[7]);
    let (sc, sr) = src.as_chunks::<32>();
    let (dc, dr) = dst.as_chunks_mut::<32>();
    for (s_blk, d_blk) in sc.iter().zip(dc.iter_mut()) {
        for i in 0..32 {
            let b = s_blk[i];
            let b0 = (b & 1) != 0;
            let b1 = (b & 2) != 0;
            let b2 = (b & 4) != 0;
            let v0 = if b0 { t1 } else { t0 };
            let v1 = if b0 { t3 } else { t2 };
            let v2 = if b0 { t5 } else { t4 };
            let v3 = if b0 { t7 } else { t6 };
            let w0 = if b1 { v1 } else { v0 };
            let w1 = if b1 { v3 } else { v2 };
            let mapped = if b2 { w1 } else { w0 };
            d_blk[i] = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for (&s, d) in sr.iter().zip(dr.iter_mut()) {
        *d = if s & 0x80 != 0 { t[(s & 7) as usize] } else { s };
    }
}

/// Novel Primitive 3a: 32 KiB u8 window alive-alias scan (for Phase B compaction)
#[inline(never)]
pub fn probe_ibp_alive_scan_32k(win: &[u8; WINDOW]) -> [u64; 4] {
    let mut used = [0u64; 4];
    for &b in win.iter() {
        used[(b >> 6) as usize] |= 1u64 << (b & 63);
    }
    used
}

/// Novel Primitive 3b: Fast 32 KiB High-Bit extinction check (OR-reduce high bit!)
#[inline(never)]
pub fn probe_ibp_hibit_extinct_check_32k(win: &[u8; WINDOW]) -> bool {
    let mut acc = [0u8; 32];
    let (chunks, _) = win.as_chunks::<32>();
    for c in chunks {
        for i in 0..32 {
            acc[i] |= c[i];
        }
    }
    let mut or_all = 0u8;
    for &x in &acc {
        or_all |= x;
    }
    (or_all & 0x80) == 0
}

fn make_test_buf(n: usize, mask_range: u8) -> Vec<u8> {
    let mut v = vec![0u8; n];
    let mut s = 0x1234_5678u32;
    for b in &mut v {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let r = (s >> 24) as u8;
        if r < 77 {
            *b = 0x80 | (r % mask_range);
        } else {
            *b = 0x20 + (r % 95);
        }
    }
    v
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("bench");
    let n = 4 * 1024 * 1024; // 4 MiB

    let mut tbl8 = [0u8; 8];
    let mut tbl16 = [0u8; 16];
    let mut lut256 = [0u8; 256];
    for i in 0..256 { lut256[i] = i as u8; }
    for i in 0..8 { tbl8[i] = b'0' + (i as u8); }
    for i in 0..16 { tbl16[i] = b'A' + (i as u8); }
    for i in 0..128 { lut256[0x80 + i] = b'!' + (i as u8 % 90); }

    match mode {
        "cg_tier8_mux" => {
            let mut buf = make_test_buf(n, 8);
            for _ in 0..4 { probe_resolve_tier8_mux(black_box(&mut buf), black_box(&tbl8)); }
            black_box(buf[0]);
        }
        "cg_tier16_mux" => {
            let mut buf = make_test_buf(n, 16);
            for _ in 0..4 { probe_resolve_tier16_mux(black_box(&mut buf), black_box(&tbl16)); }
            black_box(buf[0]);
        }
        "cg_lut256" => {
            let mut buf = make_test_buf(n, 128);
            for _ in 0..4 { probe_resolve_lut256_inplace(black_box(&mut buf), black_box(&lut256)); }
            black_box(buf[0]);
        }
        "cg_diop_shift8" => {
            let src = make_test_buf(n, 8);
            let mut dst = vec![0u8; n];
            for _ in 0..4 { probe_diop_shift_tier8_mux(black_box(&src), black_box(&mut dst), black_box(&tbl8)); }
            black_box(dst[0]);
        }
        "cg_diop_shift16" => {
            let src = make_test_buf(n, 16);
            let mut dst = vec![0u8; n];
            for _ in 0..4 { probe_diop_shift_tier16_mux(black_box(&src), black_box(&mut dst), black_box(&tbl16)); }
            black_box(dst[0]);
        }
        "cg_diop_shift256" => {
            let src = make_test_buf(n, 128);
            let mut dst = vec![0u8; n];
            for _ in 0..4 { probe_diop_shift_lut256(black_box(&src), black_box(&mut dst), black_box(&lut256)); }
            black_box(dst[0]);
        }
        "cg_census" => {
            let mut win = [0u16; WINDOW];
            for i in 0..WINDOW {
                win[i] = if i % 3 == 0 { SYM_BASE | ((i % 48) as u16) } else { (b'a' + (i % 26) as u8) as u16 };
            }
            let mut seen = [0u16; WINDOW];
            let mut dom = [0u16; 256];
            let m2a = [0u8; WINDOW];
            let mut dst = [0u8; WINDOW];
            for g in 1u16..=200 {
                let (u, used) = probe_window_dom_census(black_box(&win), &mut seen, g, 128, &mut dom);
                black_box((u, used));
                probe_encode_win_u16_to_u8(black_box(&win), black_box(&m2a), black_box(&mut dst));
                let alive = probe_ibp_alive_scan_32k(black_box(&dst));
                let ext = probe_ibp_hibit_extinct_check_32k(black_box(&dst));
                black_box((alive, ext));
            }
        }
        "cg_calloc" => {
            let mut v = vec![0u8; 8 * 1024 * 1024];
            for i in (0..v.len()).step_by(64) { v[i] = 1; }
            black_box(v[0]);
        }
        "cg_resize_memset" => {
            let mut v: Vec<u8> = Vec::new();
            v.resize(8 * 1024 * 1024, 0);
            for i in (0..v.len()).step_by(64) { v[i] = 1; }
            black_box(v[0]);
        }
        _ => {
            let iters = 64usize;
            let bytes = (n * iters) as f64;
            macro_rules! bench {
                ($name:expr, $call:expr) => {{
                    $call;
                    let t0 = Instant::now();
                    for _ in 0..iters { $call; }
                    let dt = t0.elapsed().as_secs_f64();
                    println!("{:24}: {:6.2} GB/s ({:5.3} ns/B)", $name, bytes / dt / 1e9, dt * 1e9 / bytes);
                }};
            }
            let mut b8 = make_test_buf(n, 8);
            bench!("tier8_mux (in-place)", probe_resolve_tier8_mux(black_box(&mut b8), black_box(&tbl8)));
            let mut b16 = make_test_buf(n, 16);
            bench!("tier16_mux (in-place)", probe_resolve_tier16_mux(black_box(&mut b16), black_box(&tbl16)));
            let mut b256 = make_test_buf(n, 128);
            bench!("lut256_8way (in-place)", probe_resolve_lut256_inplace(black_box(&mut b256), black_box(&lut256)));
            let src8 = make_test_buf(n, 8);
            let src16 = make_test_buf(n, 16);
            let src128 = make_test_buf(n, 128);
            let mut dst = vec![0u8; n];
            bench!("diop_shift_tier8_mux", probe_diop_shift_tier8_mux(black_box(&src8), black_box(&mut dst), black_box(&tbl8)));
            bench!("diop_shift_tier16_mux", probe_diop_shift_tier16_mux(black_box(&src16), black_box(&mut dst), black_box(&tbl16)));
            bench!("diop_shift_lut256", probe_diop_shift_lut256(black_box(&src128), black_box(&mut dst), black_box(&lut256)));
        }
    }
}
