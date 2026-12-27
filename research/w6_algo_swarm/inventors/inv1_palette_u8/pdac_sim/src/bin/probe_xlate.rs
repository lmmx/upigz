#![forbid(unsafe_code)]
//! Isolated safe-Rust Cachegrind & native-throughput micro-probe for all novel PDAC primitives.
//! Compiled with `-C target-cpu=x86-64-v3` (exact i9-10900K AVX2+BMI2 target).

use std::env;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LIT_ENOUGH: usize = 2342;
const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const PAL_COLL: u32 = 1 << 12;
const L1_STRIPE: usize = 16_384; // 16 KiB fits strictly inside 32 KiB D1 cache!

#[inline(never)]
pub fn xlate_256_inplace_u1(buf: &mut [u8], xlate: &[u8; 256]) {
    for b in buf.iter_mut() {
        *b = xlate[*b as usize];
    }
}

#[inline(never)]
pub fn xlate_256_copy_u1(src: &[u8], dst: &mut [u8], xlate: &[u8; 256]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = xlate[s as usize];
    }
}

#[inline(never)]
pub fn xlate_256_inplace_u8(buf: &mut [u8], xlate: &[u8; 256]) {
    let mut chunks = buf.chunks_exact_mut(8);
    for ch in &mut chunks {
        let a: &mut [u8; 8] = ch.try_into().unwrap();
        a[0] = xlate[a[0] as usize];
        a[1] = xlate[a[1] as usize];
        a[2] = xlate[a[2] as usize];
        a[3] = xlate[a[3] as usize];
        a[4] = xlate[a[4] as usize];
        a[5] = xlate[a[5] as usize];
        a[6] = xlate[a[6] as usize];
        a[7] = xlate[a[7] as usize];
    }
    for b in chunks.into_remainder() {
        *b = xlate[*b as usize];
    }
}

#[inline(never)]
pub fn xlate_256_copy_u8(src: &[u8], dst: &mut [u8], xlate: &[u8; 256]) {
    let mut sc = src.chunks_exact(8);
    let mut dc = dst.chunks_exact_mut(8);
    for (s, d) in (&mut sc).zip(&mut dc) {
        let sa: &[u8; 8] = s.try_into().unwrap();
        let da: &mut [u8; 8] = d.try_into().unwrap();
        da[0] = xlate[sa[0] as usize];
        da[1] = xlate[sa[1] as usize];
        da[2] = xlate[sa[2] as usize];
        da[3] = xlate[sa[3] as usize];
        da[4] = xlate[sa[4] as usize];
        da[5] = xlate[sa[5] as usize];
        da[6] = xlate[sa[6] as usize];
        da[7] = xlate[sa[7] as usize];
    }
    for (s, d) in sc.remainder().iter().zip(dc.into_remainder().iter_mut()) {
        *d = xlate[*s as usize];
    }
}

/// Const-generic AVX2-auto-vectorizable equality-blend translation kernel for contiguous
/// high-bit palette `[0x80 .. 0x80 + K)`. Works for any K in {4, 8, 12, 16, 24, 32}.
#[inline(never)]
pub fn xlate_eqor_inplace<const K: usize>(buf: &mut [u8], pal: &[u8; K]) {
    let p = *pal;
    let mut chunks = buf.chunks_exact_mut(32);
    for ch in &mut chunks {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let v = *x;
            let mut r = v;
            for i in 0..K {
                if v == (0x80u8 | i as u8) {
                    r = p[i];
                }
            }
            *x = r;
        }
    }
    for x in chunks.into_remainder() {
        let v = *x;
        let mut r = v;
        for i in 0..K {
            if v == (0x80u8 | i as u8) {
                r = p[i];
            }
        }
        *x = r;
    }
}

#[inline(never)]
pub fn xlate_eqor_copy<const K: usize>(src: &[u8], dst: &mut [u8], pal: &[u8; K]) {
    let p = *pal;
    let mut sc = src.chunks_exact(32);
    let mut dc = dst.chunks_exact_mut(32);
    for (s, d) in (&mut sc).zip(&mut dc) {
        let sa: &[u8; 32] = s.try_into().unwrap();
        let da: &mut [u8; 32] = d.try_into().unwrap();
        for j in 0..32 {
            let v = sa[j];
            let mut r = v;
            for i in 0..K {
                if v == (0x80u8 | i as u8) {
                    r = p[i];
                }
            }
            da[j] = r;
        }
    }
    for (&s, d) in sc.remainder().iter().zip(dc.into_remainder().iter_mut()) {
        let mut r = s;
        for i in 0..K {
            if s == (0x80u8 | i as u8) {
                r = p[i];
            }
        }
        *d = r;
    }
}

/// Fused L1-hot (16 KiB stripe) in-place translate + CRC-32 (`stream` mode).
#[inline(never)]
pub fn fused16k_crc_eqor_inplace<const K: usize>(buf: &mut [u8], pal: &[u8; K]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(L1_STRIPE) {
        xlate_eqor_inplace::<K>(stripe, pal);
        h.update(stripe);
    }
    h.finalize()
}

/// Fused L1-hot (16 KiB stripe) copy-translate + CRC-32 (`fresh` mode).
#[inline(never)]
pub fn fused16k_crc_eqor_copy<const K: usize>(src: &[u8], dst: &mut [u8], pal: &[u8; K]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for (s, d) in src.chunks(L1_STRIPE).zip(dst.chunks_mut(L1_STRIPE)) {
        xlate_eqor_copy::<K>(s, d, pal);
        h.update(d);
    }
    h.finalize()
}

#[inline(never)]
pub fn fused16k_crc_scalar256_u1(buf: &mut [u8], xlate: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for stripe in buf.chunks_mut(L1_STRIPE) {
        xlate_256_inplace_u1(stripe, xlate);
        h.update(stripe);
    }
    h.finalize()
}

#[inline(never)]
pub fn fused16k_crc_scalar256_copy_u1(src: &[u8], dst: &mut [u8], xlate: &[u8; 256]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    for (s, d) in src.chunks(L1_STRIPE).zip(dst.chunks_mut(L1_STRIPE)) {
        xlate_256_copy_u1(s, d, xlate);
        h.update(d);
    }
    h.finalize()
}

/// Single-pass fast window probe:
/// First checks if `K == 0` with early-exit 64-entry chunks (stops on FIRST marker chunk!);
/// if markers exist, scans with a 512-entry L1 hash table and aborts as soon as `count > k_max`.
#[inline(never)]
pub fn probe_window_u16_1pass(win: &[u16; WINDOW], k_max: usize) -> usize {
    let mut first_marker_chunk = usize::MAX;
    for (ci, ch) in win.chunks_exact(64).enumerate() {
        let mut acc = [0u16; 16];
        for lane in 0..16 {
            acc[lane] = ch[lane] | ch[lane + 16] | ch[lane + 32] | ch[lane + 48];
        }
        let mut o = 0u16;
        for lane in 0..16 {
            o |= acc[lane];
        }
        if o & SYM_BASE != 0 {
            first_marker_chunk = ci;
            break;
        }
    }
    if first_marker_chunk == usize::MAX {
        return 0;
    }
    // Single-pass hash scan (only needs marker check from first_marker_chunk onward; concrete before)
    let mut ht = [0u16; 512];
    let mut count = 0usize;
    let mut win_used = [0u64; 4];
    for &v in &win[..first_marker_chunk * 64] {
        let b = v as u8;
        win_used[(b >> 6) as usize] |= 1u64 << (b & 63);
    }
    for &v in &win[first_marker_chunk * 64..] {
        if v & SYM_BASE == 0 {
            let b = v as u8;
            win_used[(b >> 6) as usize] |= 1u64 << (b & 63);
        } else {
            let key = (v & 0x7FFF) + 1;
            let mut idx = ((key ^ (key >> 7)) as usize) & 511;
            loop {
                let slot = ht[idx];
                if slot == key {
                    break;
                }
                if slot == 0 {
                    if count >= k_max {
                        return usize::MAX;
                    }
                    ht[idx] = key;
                    count += 1;
                    break;
                }
                idx = (idx + 1) & 511;
            }
        }
    }
    count + ((win_used[0] & 0) as usize)
}

/// Branchless AVX2-vectorized 32 KiB window byte remap (`old_b -> new_u`).
#[inline(never)]
pub fn remap_window_32k_vec(win: &mut [u8; WINDOW], old_b: u8, new_u: u8) {
    for ch in win.chunks_exact_mut(32) {
        let a: &mut [u8; 32] = ch.try_into().unwrap();
        for x in a.iter_mut() {
            let v = *x;
            *x = if v == old_b { new_u } else { v };
        }
    }
}

#[inline(never)]
pub fn patch_lit_table(lit: &mut [u32; LIT_ENOUGH], is_pal: &[bool; 256]) {
    for e in lit.iter_mut() {
        let v = *e;
        if (v as i32) < 0 {
            let sym = ((v >> 16) & 0xFF) as usize;
            if is_pal[sym] {
                *e = (v & !LIT) | EXC | PAL_COLL;
            }
        }
    }
}

#[inline(never)]
pub fn extract_phi_32k(win: &[u8; WINDOW], pal_sym: &[u16; 256], phi: &mut [u16; WINDOW]) {
    for i in 0..WINDOW {
        phi[i] = pal_sym[win[i] as usize];
    }
}

fn make_buf(n_bytes: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n_bytes];
    let mut x: u32 = 0x1234_5678;
    for (i, b) in buf.iter_mut().enumerate() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        if (i >> 5) % 10 == 0 {
            *b = 32 + (x as u8 % 90);
        } else if (x & 7) < 2 {
            *b = 0x80 | ((x >> 8) as u8 & 15);
        } else {
            *b = 32 + (x as u8 % 90);
        }
    }
    buf
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("noop");
    let n_bytes: usize = args
        .get(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(4 * 1024 * 1024);

    let mut buf = make_buf(n_bytes);
    let mut dst = vec![0u8; n_bytes];
    let mut xlate = [0u8; 256];
    for i in 0..256 {
        xlate[i] = i as u8;
    }
    let mut pal4 = [0u8; 4];
    let mut pal8 = [0u8; 8];
    let mut pal16 = [0u8; 16];
    let mut pal24 = [0u8; 24];
    let mut pal32 = [0u8; 32];
    for i in 0..32 {
        let v = b'a' + (i as u8 % 26);
        xlate[0x80 + i] = v;
        pal32[i] = v;
        if i < 24 { pal24[i] = v; }
        if i < 16 { pal16[i] = v; }
        if i < 8 { pal8[i] = v; }
        if i < 4 { pal4[i] = v; }
    }

    if mode == "bench" {
        // Native wall-clock throughput benchmark (GB/s per core & ns/op)
        let iters = 64usize;
        let orig = buf.clone();
        macro_rules! bench_bytes {
            ($name:expr, $body:expr) => {{
                // warmup
                buf.copy_from_slice(&orig);
                $body;
                let t0 = Instant::now();
                let mut acc = 0u64;
                for _ in 0..iters {
                    acc ^= ($body) as u64;
                }
                let dt = t0.elapsed().as_secs_f64();
                let gb_s = (n_bytes * iters) as f64 / dt / 1e9;
                let ns_b = dt * 1e9 / (n_bytes * iters) as f64;
                println!("NATIVE {:26} | {:6.2} GB/s | {:5.3} ns/B | acc={}", $name, gb_s, ns_b, acc & 0xff);
            }};
        }
        bench_bytes!("crc_only", crc32fast::hash(black_box(&orig)));
        bench_bytes!("k4_eqor_inplace", { xlate_eqor_inplace::<4>(black_box(&mut buf), black_box(&pal4)); buf[0] as u32 });
        bench_bytes!("k8_eqor_inplace", { xlate_eqor_inplace::<8>(black_box(&mut buf), black_box(&pal8)); buf[0] as u32 });
        bench_bytes!("k16_eqor_inplace", { xlate_eqor_inplace::<16>(black_box(&mut buf), black_box(&pal16)); buf[0] as u32 });
        bench_bytes!("k16_eqor_copy", { xlate_eqor_copy::<16>(black_box(&orig), black_box(&mut dst), black_box(&pal16)); dst[0] as u32 });
        bench_bytes!("k24_eqor_inplace", { xlate_eqor_inplace::<24>(black_box(&mut buf), black_box(&pal24)); buf[0] as u32 });
        bench_bytes!("k32_eqor_inplace", { xlate_eqor_inplace::<32>(black_box(&mut buf), black_box(&pal32)); buf[0] as u32 });
        bench_bytes!("scalar256_u1_inplace", { xlate_256_inplace_u1(black_box(&mut buf), black_box(&xlate)); buf[0] as u32 });
        bench_bytes!("scalar256_copy_u1", { xlate_256_copy_u1(black_box(&orig), black_box(&mut dst), black_box(&xlate)); dst[0] as u32 });
        bench_bytes!("scalar256_u8_inplace", { xlate_256_inplace_u8(black_box(&mut buf), black_box(&xlate)); buf[0] as u32 });
        bench_bytes!("scalar256_copy_u8", { xlate_256_copy_u8(black_box(&orig), black_box(&mut dst), black_box(&xlate)); dst[0] as u32 });
        bench_bytes!("fused16k_crc_k8_inplace", fused16k_crc_eqor_inplace::<8>(black_box(&mut buf), black_box(&pal8)));
        bench_bytes!("fused16k_crc_k16_inplace", fused16k_crc_eqor_inplace::<16>(black_box(&mut buf), black_box(&pal16)));
        bench_bytes!("fused16k_crc_k16_copy", fused16k_crc_eqor_copy::<16>(black_box(&orig), black_box(&mut dst), black_box(&pal16)));
        bench_bytes!("fused16k_crc_s256_u1", fused16k_crc_scalar256_u1(black_box(&mut buf), black_box(&xlate)));
        bench_bytes!("fused16k_crc_s256_copy_u1", fused16k_crc_scalar256_copy_u1(black_box(&orig), black_box(&mut dst), black_box(&xlate)));
        return;
    }

    let mut acc = 0u64;
    match mode {
        "noop" => acc = black_box(buf[0] as u64),
        "scalar256_u1" => {
            xlate_256_inplace_u1(black_box(&mut buf), black_box(&xlate));
            acc = buf[0] as u64;
        }
        "scalar256_copy_u1" => {
            xlate_256_copy_u1(black_box(&buf), black_box(&mut dst), black_box(&xlate));
            acc = dst[0] as u64;
        }
        "scalar256_u8" => {
            xlate_256_inplace_u8(black_box(&mut buf), black_box(&xlate));
            acc = buf[0] as u64;
        }
        "scalar256_copy_u8" => {
            xlate_256_copy_u8(black_box(&buf), black_box(&mut dst), black_box(&xlate));
            acc = dst[0] as u64;
        }
        "k4_eqor" => {
            xlate_eqor_inplace::<4>(black_box(&mut buf), black_box(&pal4));
            acc = buf[0] as u64;
        }
        "k8_eqor" => {
            xlate_eqor_inplace::<8>(black_box(&mut buf), black_box(&pal8));
            acc = buf[0] as u64;
        }
        "k16_eqor" => {
            xlate_eqor_inplace::<16>(black_box(&mut buf), black_box(&pal16));
            acc = buf[0] as u64;
        }
        "k16_eqor_copy" => {
            xlate_eqor_copy::<16>(black_box(&buf), black_box(&mut dst), black_box(&pal16));
            acc = dst[0] as u64;
        }
        "k24_eqor" => {
            xlate_eqor_inplace::<24>(black_box(&mut buf), black_box(&pal24));
            acc = buf[0] as u64;
        }
        "k32_eqor" => {
            xlate_eqor_inplace::<32>(black_box(&mut buf), black_box(&pal32));
            acc = buf[0] as u64;
        }
        "crc_only" => {
            acc = crc32fast::hash(black_box(&buf)) as u64;
        }
        "fused16k_crc_k8" => {
            acc = fused16k_crc_eqor_inplace::<8>(black_box(&mut buf), black_box(&pal8)) as u64;
        }
        "fused16k_crc_k16" => {
            acc = fused16k_crc_eqor_inplace::<16>(black_box(&mut buf), black_box(&pal16)) as u64;
        }
        "fused16k_crc_k16_copy" => {
            acc = fused16k_crc_eqor_copy::<16>(black_box(&buf), black_box(&mut dst), black_box(&pal16)) as u64;
        }
        "fused16k_crc_s256_u1" => {
            acc = fused16k_crc_scalar256_u1(black_box(&mut buf), black_box(&xlate)) as u64;
        }
        "fused16k_crc_s256_copy_u1" => {
            acc = fused16k_crc_scalar256_copy_u1(black_box(&buf), black_box(&mut dst), black_box(&xlate)) as u64;
        }
        "probe_win_fail" => {
            let mut win = Box::new([0u16; WINDOW]);
            for i in 0..WINDOW {
                win[i] = if i % 3 == 0 { SYM_BASE | ((i as u16) % 4000) } else { 65 };
            }
            for _ in 0..100 {
                acc ^= probe_window_u16_1pass(black_box(&win), 128) as u64;
            }
        }
        "probe_win_hit64" => {
            let mut win = Box::new([0u16; WINDOW]);
            for i in 0..WINDOW {
                win[i] = if i % 3 == 0 { SYM_BASE | ((i as u16) % 64) } else { (32 + (i % 90)) as u16 };
            }
            for _ in 0..100 {
                acc ^= probe_window_u16_1pass(black_box(&win), 128) as u64;
            }
        }
        "probe_win_k0" => {
            let win = Box::new([65u16; WINDOW]);
            for _ in 0..100 {
                acc ^= probe_window_u16_1pass(black_box(&win), 128) as u64;
            }
        }
        "patch_lit" => {
            let mut lit = [0u32; LIT_ENOUGH];
            for i in 0..LIT_ENOUGH {
                lit[i] = LIT | (((i & 255) as u32) << 16) | 0x0808;
            }
            let mut is_pal = [false; 256];
            for i in 128..192 {
                is_pal[i] = true;
            }
            for _ in 0..1000 {
                patch_lit_table(black_box(&mut lit), black_box(&is_pal));
                for e in lit.iter_mut() {
                    *e |= LIT;
                }
            }
            acc = lit[0] as u64;
        }
        "remap_32k_vec" => {
            let mut win = Box::new([65u8; WINDOW]);
            for i in 0..WINDOW {
                if i % 10 == 0 {
                    win[i] = 0x85;
                }
            }
            for _ in 0..100 {
                remap_window_32k_vec(black_box(&mut win), 0x85, 0x99);
                remap_window_32k_vec(black_box(&mut win), 0x99, 0x85);
            }
            acc = win[0] as u64;
        }
        "extract_phi" => {
            let win = Box::new([0x85u8; WINDOW]);
            let mut pal_sym = [0u16; 256];
            for i in 0..256 {
                pal_sym[i] = if i >= 128 { SYM_BASE | i as u16 } else { i as u16 };
            }
            let mut phi = Box::new([0u16; WINDOW]);
            for _ in 0..100 {
                extract_phi_32k(black_box(&win), black_box(&pal_sym), black_box(&mut phi));
            }
            acc = phi[0] as u64;
        }
        _ => panic!("unknown mode {}", mode),
    }
    black_box(acc);
}
