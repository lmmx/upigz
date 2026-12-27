#![forbid(unsafe_code)]
//! Test portable `#![forbid(unsafe_code)]` branchless u64/u32 register-shift LUT kernels
//! for Tier-16, Tier-32, Tier-64, and Tier-128 on x86-64-v3 (AVX2 vpsrlvd/vpsrlvq).

use std::env;
use std::hint::black_box;
use std::time::Instant;

#[inline(never)]
pub fn probe_reglut32_u64(buf: &mut [u8], t: &[u8; 32]) {
    let q0 = u64::from_le_bytes(t[0..8].try_into().unwrap());
    let q1 = u64::from_le_bytes(t[8..16].try_into().unwrap());
    let q2 = u64::from_le_bytes(t[16..24].try_into().unwrap());
    let q3 = u64::from_le_bytes(t[24..32].try_into().unwrap());
    let (chunks, rem) = buf.as_chunks_mut::<16>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let sh = ((b & 7) as u32) << 3;
            let a0 = if b & 8 != 0 { q1 } else { q0 };
            let a1 = if b & 8 != 0 { q3 } else { q2 };
            let q = if b & 16 != 0 { a1 } else { a0 };
            let mapped = (q >> sh) as u8;
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 31) as usize]; }
    }
}

#[inline(never)]
pub fn probe_reglut32_u32(buf: &mut [u8], t: &[u8; 32]) {
    let w0 = u32::from_le_bytes(t[0..4].try_into().unwrap());
    let w1 = u32::from_le_bytes(t[4..8].try_into().unwrap());
    let w2 = u32::from_le_bytes(t[8..12].try_into().unwrap());
    let w3 = u32::from_le_bytes(t[12..16].try_into().unwrap());
    let w4 = u32::from_le_bytes(t[16..20].try_into().unwrap());
    let w5 = u32::from_le_bytes(t[20..24].try_into().unwrap());
    let w6 = u32::from_le_bytes(t[24..28].try_into().unwrap());
    let w7 = u32::from_le_bytes(t[28..32].try_into().unwrap());
    let (chunks, rem) = buf.as_chunks_mut::<8>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let sh = ((b & 3) as u32) << 3;
            let b2 = (b & 4) != 0;
            let b3 = (b & 8) != 0;
            let b4 = (b & 16) != 0;
            let a0 = if b2 { w1 } else { w0 };
            let a1 = if b2 { w3 } else { w2 };
            let a2 = if b2 { w5 } else { w4 };
            let a3 = if b2 { w7 } else { w6 };
            let c0 = if b3 { a1 } else { a0 };
            let c1 = if b3 { a3 } else { a2 };
            let w = if b4 { c1 } else { c0 };
            let mapped = (w >> sh) as u8;
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 31) as usize]; }
    }
}

#[inline(never)]
pub fn probe_reglut16_u32(buf: &mut [u8], t: &[u8; 16]) {
    let w0 = u32::from_le_bytes(t[0..4].try_into().unwrap());
    let w1 = u32::from_le_bytes(t[4..8].try_into().unwrap());
    let w2 = u32::from_le_bytes(t[8..12].try_into().unwrap());
    let w3 = u32::from_le_bytes(t[12..16].try_into().unwrap());
    let (chunks, rem) = buf.as_chunks_mut::<8>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let sh = ((b & 3) as u32) << 3;
            let b2 = (b & 4) != 0;
            let b3 = (b & 8) != 0;
            let a0 = if b2 { w1 } else { w0 };
            let a1 = if b2 { w3 } else { w2 };
            let w = if b3 { a1 } else { a0 };
            let mapped = (w >> sh) as u8;
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 15) as usize]; }
    }
}

#[inline(never)]
pub fn probe_reglut64_u64(buf: &mut [u8], t: &[u8; 64]) {
    let q0 = u64::from_le_bytes(t[0..8].try_into().unwrap());
    let q1 = u64::from_le_bytes(t[8..16].try_into().unwrap());
    let q2 = u64::from_le_bytes(t[16..24].try_into().unwrap());
    let q3 = u64::from_le_bytes(t[24..32].try_into().unwrap());
    let q4 = u64::from_le_bytes(t[32..40].try_into().unwrap());
    let q5 = u64::from_le_bytes(t[40..48].try_into().unwrap());
    let q6 = u64::from_le_bytes(t[48..56].try_into().unwrap());
    let q7 = u64::from_le_bytes(t[56..64].try_into().unwrap());
    let (chunks, rem) = buf.as_chunks_mut::<8>();
    for c in chunks {
        for x in c.iter_mut() {
            let b = *x;
            let sh = ((b & 7) as u32) << 3;
            let b3 = (b & 8) != 0;
            let b4 = (b & 16) != 0;
            let b5 = (b & 32) != 0;
            let a0 = if b3 { q1 } else { q0 };
            let a1 = if b3 { q3 } else { q2 };
            let a2 = if b3 { q5 } else { q4 };
            let a3 = if b3 { q7 } else { q6 };
            let c0 = if b4 { a1 } else { a0 };
            let c1 = if b4 { a3 } else { a2 };
            let q = if b5 { c1 } else { c0 };
            let mapped = (q >> sh) as u8;
            *x = if (b as i8) < 0 { mapped } else { b };
        }
    }
    for x in rem {
        let b = *x;
        if b & 0x80 != 0 { *x = t[(b & 63) as usize]; }
    }
}

/// Fast 32 KiB alive-alias scan using flat `[u8; 256]` (1 store per byte instead of bitset shift+mask+OR)
#[inline(never)]
pub fn probe_alive_scan_flat(win: &[u8; 32768]) -> [u8; 256] {
    let mut seen = [0u8; 256];
    let (chunks, _) = win.as_chunks::<8>();
    for c in chunks {
        seen[c[0] as usize] = 1;
        seen[c[1] as usize] = 1;
        seen[c[2] as usize] = 1;
        seen[c[3] as usize] = 1;
        seen[c[4] as usize] = 1;
        seen[c[5] as usize] = 1;
        seen[c[6] as usize] = 1;
        seen[c[7] as usize] = 1;
    }
    seen
}

/// Fast census with early exit when free_W == 0 (all 256 concrete bytes seen!) or uniq > 128
#[inline(never)]
pub fn probe_census_binary_early_exit(
    win: &[u16; 32768],
    seen_gen: &mut [u16; 32768],
    gen_id: u16,
    dom_out: &mut [u16; 128],
) -> (usize, usize) {
    let mut c_seen = [0u8; 256];
    let mut c_count = 0usize;
    let mut u = 0usize;
    for &s in win.iter() {
        if s & 0x8000 == 0 {
            let b = s as usize;
            if c_seen[b] == 0 {
                c_seen[b] = 1;
                c_count += 1;
                if c_count + u > 256 {
                    return (usize::MAX, c_count);
                }
            }
        } else {
            let w = (s & 0x7FFF) as usize;
            if seen_gen[w] != gen_id {
                seen_gen[w] = gen_id;
                if u >= 128 || c_count + u >= 256 {
                    return (usize::MAX, c_count);
                }
                dom_out[u] = w as u16;
                u += 1;
            }
        }
    }
    (u, c_count)
}

fn make_test_buf(n: usize, mask_range: u8) -> Vec<u8> {
    let mut v = vec![0u8; n];
    let mut s = 0x1234_5678u32;
    for b in &mut v {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let r = (s >> 24) as u8;
        if r < 77 { *b = 0x80 | (r % mask_range); } else { *b = 0x20 + (r % 95); }
    }
    v
}

fn main() {
    let mode = env::args().nth(1).unwrap_or_else(|| "bench".to_string());
    let n = 4 * 1024 * 1024;
    let mut t16 = [0u8; 16];
    let mut t32 = [0u8; 32];
    let mut t64 = [0u8; 64];
    for i in 0..16 { t16[i] = b'A' + i as u8; }
    for i in 0..32 { t32[i] = b'a' + (i as u8 % 26); }
    for i in 0..64 { t64[i] = b'!' + (i as u8 % 64); }

    // Verify exactness
    {
        let o = make_test_buf(4096, 32);
        let (mut a, mut b) = (o.clone(), o.clone());
        probe_reglut32_u64(&mut a, &t32);
        probe_reglut32_u32(&mut b, &t32);
        assert_eq!(a, b);
        for (&src, &got) in o.iter().zip(a.iter()) {
            let want = if src >= 0x80 { t32[(src & 31) as usize] } else { src };
            assert_eq!(got, want);
        }
        let o64 = make_test_buf(4096, 64);
        let mut c = o64.clone();
        probe_reglut64_u64(&mut c, &t64);
        for (&src, &got) in o64.iter().zip(c.iter()) {
            let want = if src >= 0x80 { t64[(src & 63) as usize] } else { src };
            assert_eq!(got, want);
        }
    }

    match mode.as_str() {
        "cg_reg16_u32" => { let mut b = make_test_buf(n, 16); for _ in 0..4 { probe_reglut16_u32(black_box(&mut b), black_box(&t16)); } black_box(b[0]); }
        "cg_reg32_u32" => { let mut b = make_test_buf(n, 32); for _ in 0..4 { probe_reglut32_u32(black_box(&mut b), black_box(&t32)); } black_box(b[0]); }
        "cg_reg32_u64" => { let mut b = make_test_buf(n, 32); for _ in 0..4 { probe_reglut32_u64(black_box(&mut b), black_box(&t32)); } black_box(b[0]); }
        "cg_reg64_u64" => { let mut b = make_test_buf(n, 64); for _ in 0..4 { probe_reglut64_u64(black_box(&mut b), black_box(&t64)); } black_box(b[0]); }
        "cg_alive_flat" => { let w = [b'a'; 32768]; for _ in 0..200 { black_box(probe_alive_scan_flat(black_box(&w))); } }
        "cg_census_bin" => {
            // Simulate binary window: all 256 byte values + 20 markers
            let mut win = [0u16; 32768];
            let mut s = 1u32;
            for x in &mut win {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = (s >> 16) as u16;
                *x = if r % 10 == 0 { 0x8000 | (r % 20) } else { r & 0xFF };
            }
            let mut seen = [0u16; 32768];
            let mut dom = [0u16; 128];
            for g in 1u16..=200 { black_box(probe_census_binary_early_exit(black_box(&win), &mut seen, g, &mut dom)); }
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
            let mut b16 = make_test_buf(n, 16);
            bench!("reglut16_u32 (vpsrlvd)", probe_reglut16_u32(black_box(&mut b16), black_box(&t16)));
            let mut b32a = make_test_buf(n, 32);
            bench!("reglut32_u32 (vpsrlvd)", probe_reglut32_u32(black_box(&mut b32a), black_box(&t32)));
            let mut b32b = make_test_buf(n, 32);
            bench!("reglut32_u64 (vpsrlvq)", probe_reglut32_u64(black_box(&mut b32b), black_box(&t32)));
            let mut b64 = make_test_buf(n, 64);
            bench!("reglut64_u64 (vpsrlvq)", probe_reglut64_u64(black_box(&mut b64), black_box(&t64)));
        }
    }
}
