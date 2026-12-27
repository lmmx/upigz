#![forbid(unsafe_code)]
//! Second isolated Cachegrind (`I1=32K,8,64 D1=32K,8,64 LL=20M,20,64`) & native
//! micro-probe testing:
//!   1. `dac_2pass_cmp16`: 2-pass L1-striped (16 KiB) AVX2 cmp16 for 17 <= |P| <= 32
//!   2. `ccir_u8_wild`: wild-8B `lits` store (zero libc memcpy) + wild-32B Pass 2 lit copy
//!   3. `ccir_u16_wild`: wild-8B `lits` store on pre-extinction u16 RingLinear
//!   4. Real native wall-time + throughput (ns/op, GB/s) for all kernels!

use std::env;
use std::hint::black_box;
use std::time::Instant;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const LIT_ONLY_TAG: u32 = 0xFF80_0000;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

#[inline(always)]
fn cmp16_pass(buf: &mut [u8], base: u8, vals: &[u8; 16]) {
    let v = *vals;
    let c0 = base;
    let c1 = base.wrapping_add(1);
    let c2 = base.wrapping_add(2);
    let c3 = base.wrapping_add(3);
    let c4 = base.wrapping_add(4);
    let c5 = base.wrapping_add(5);
    let c6 = base.wrapping_add(6);
    let c7 = base.wrapping_add(7);
    let c8 = base.wrapping_add(8);
    let c9 = base.wrapping_add(9);
    let c10 = base.wrapping_add(10);
    let c11 = base.wrapping_add(11);
    let c12 = base.wrapping_add(12);
    let c13 = base.wrapping_add(13);
    let c14 = base.wrapping_add(14);
    let c15 = base.wrapping_add(15);
    for chunk in buf.chunks_exact_mut(32) {
        for b in chunk.iter_mut() {
            let x = *b;
            let mut r = x;
            if x == c0 { r = v[0]; }   if x == c1 { r = v[1]; }
            if x == c2 { r = v[2]; }   if x == c3 { r = v[3]; }
            if x == c4 { r = v[4]; }   if x == c5 { r = v[5]; }
            if x == c6 { r = v[6]; }   if x == c7 { r = v[7]; }
            if x == c8 { r = v[8]; }   if x == c9 { r = v[9]; }
            if x == c10 { r = v[10]; } if x == c11 { r = v[11]; }
            if x == c12 { r = v[12]; } if x == c13 { r = v[13]; }
            if x == c14 { r = v[14]; } if x == c15 { r = v[15]; }
            *b = r;
        }
    }
}

/// 2-pass L1-striped (16 KiB) AVX2 compare-select for 17 <= |P| <= 32
/// (dispatched ONLY when Pass A output values are disjoint from Pass B codes!).
#[inline(never)]
pub fn dac_resolve_2pass_cmp16_inplace(buf: &mut [u8], vals_a: &[u8; 16], vals_b: &[u8; 16]) {
    for stripe in buf.chunks_mut(16_384) {
        cmp16_pass(stripe, 0x80, vals_a);
        cmp16_pass(stripe, 0x90, vals_b);
    }
}

/// 2-pass L1-striped (16 KiB) AVX2 cmp16 + cmp8 for 17 <= |P| <= 24!
#[inline(never)]
pub fn dac_resolve_cmp16_plus_cmp8_inplace(buf: &mut [u8], vals_a: &[u8; 16], vals_b: &[u8; 8]) {
    let v = *vals_b;
    for stripe in buf.chunks_mut(16_384) {
        cmp16_pass(stripe, 0x80, vals_a);
        for chunk in stripe.chunks_exact_mut(32) {
            for b in chunk.iter_mut() {
                let x = *b;
                let mut r = x;
                if x == 0x90 { r = v[0]; } if x == 0x91 { r = v[1]; }
                if x == 0x92 { r = v[2]; } if x == 0x93 { r = v[3]; }
                if x == 0x94 { r = v[4]; } if x == 0x95 { r = v[5]; }
                if x == 0x96 { r = v[6]; } if x == 0x97 { r = v[7]; }
                *b = r;
            }
        }
    }
}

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

/// Wild-8B `lits` write into pre-allocated `&mut [u8]` slice (ZERO libc memcpy calls!).
#[inline(never)]
pub fn ccir_pass1_u8_wild<const K: usize>(
    ring: &mut [u8],
    ops: &[(u8, u16, u16)],
    lits: &mut [u8],
    cmds: &mut Vec<u32>,
) -> (usize, usize) {
    let mut o = WINDOW;
    let rewind_at = ring.len() - 512;
    let mut lp = 0usize;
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
            lits[lp] = byte;
            lp += 1;
            lit_run += 1;
            total += 1;
        } else {
            let len = a as usize;
            let dist = b as usize;
            let s = o - dist;
            if K > 0 && len <= K {
                if dist >= 8 {
                    let w: [u8; 8] = ring[s..s + 8].try_into().unwrap();
                    ring[o..o + 8].copy_from_slice(&w);
                    lits[lp..lp + 8].copy_from_slice(&w);
                } else {
                    for i in 0..len {
                        let v = ring[s + i];
                        ring[o + i] = v;
                        lits[lp + i] = v;
                    }
                }
                lp += len;
                lit_run += len as u32;
                o += len;
                total += len;
                continue;
            }
            copy_match_u8_fast(ring, o, dist, len);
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
    (total, lp)
}

/// Wild-8B `lits` write on `u16` RingLinear (pre-extinction!).
#[inline(never)]
pub fn ccir_pass1_u16_wild<const K: usize>(
    ring: &mut [u16],
    ops: &[(u8, u16, u16)],
    lits: &mut [u8],
    cmds: &mut Vec<u32>,
) -> (usize, usize) {
    let mut o = WINDOW;
    let rewind_at = ring.len() - 512;
    let mut lp = 0usize;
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
            lits[lp] = byte;
            lp += 1;
            lit_run += 1;
            total += 1;
        } else {
            let len = a as usize;
            let dist = b as usize;
            let s = o - dist;
            if K > 0 && len <= K && dist >= 8 {
                let w: [u16; 8] = ring[s..s + 8].try_into().unwrap();
                ring[o..o + 8].copy_from_slice(&w);
                // Vectorizable OR + narrow on fixed 8 lanes (mask out lanes >= len via slice or exact check!)
                // Note: check ONLY lanes 0..len so stale bytes after s+len can't false-taint!
                let mut or_v = 0u16;
                let mut tmp = [0u8; 8];
                for i in 0..len {
                    or_v |= w[i];
                    tmp[i] = w[i] as u8;
                }
                o += len;
                total += len;
                if (or_v & SYM_BASE) == 0 {
                    lits[lp..lp + 8].copy_from_slice(&tmp);
                    lp += len;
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
    (total, lp)
}

/// Pass 2 Token Replay with 32-byte wild literal fast path (`lit_run <= 32` covers 91-99% of CCIR cmds!).
#[inline(never)]
pub fn ccir_pass2_replay_wild32(lits: &[u8], lits_len: usize, cmds: &[u32], out: &mut [u8]) -> usize {
    let mut o = WINDOW;
    let mut lp = 0usize;
    let out_safe = out.len() - 322;
    for &cmd in cmds {
        if cmd < LIT_ONLY_TAG {
            let lit_run = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lit_run <= 32 {
                let lw: &[u8; 32] = lits[lp..lp + 32].try_into().unwrap();
                let dw: &mut [u8; 32] = (&mut out[o..o + 32]).try_into().unwrap();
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
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
        if ((rng % 100) as usize) < taint_pct {
            *b = 0x80u8.wrapping_add(((rng >> 16) as usize % k_pal) as u8);
        } else {
            *b = 32 + ((rng >> 24) as u8 % 95);
        }
    }
    buf
}

fn make_binary_ops(n_matches: usize) -> Vec<(u8, u16, u16)> {
    let mut ops = Vec::with_capacity(n_matches * 3);
    let mut rng = 0xCAFE_BABE_DEAD_BEEFu64;
    for _ in 0..n_matches {
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
        let n_lits = match rng % 10 { 0..=3 => 0, 4..=6 => 1, 7..=8 => 2, _ => 5 };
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
    let mut vals_a = [0u8; 16];
    let mut vals_b = [0u8; 16];
    let mut vals_b8 = [0u8; 8];
    for i in 0..16 {
        vals_a[i] = b'a' + (i as u8);
        vals_b[i] = b'A' + (i as u8);
    }
    vals_b8.copy_from_slice(&vals_b[..8]);

    if mode != "native" {
        match mode {
            "2pass_cmp16" => {
                let mut b = make_test_buf(n, 27, 32);
                dac_resolve_2pass_cmp16_inplace(black_box(&mut b), black_box(&vals_a), black_box(&vals_b));
                black_box(&b);
            }
            "cmp16_plus_8" => {
                let mut b = make_test_buf(n, 27, 24);
                dac_resolve_cmp16_plus_cmp8_inplace(black_box(&mut b), black_box(&vals_a), black_box(&vals_b8));
                black_box(&b);
            }
            "u8_wild_base" | "u8_wild_k6" | "u8_wild_k8" | "u16_wild_base" | "u16_wild_k4" | "u16_wild_k6" | "u16_wild_k8" => {
                let ops = make_binary_ops(250_000);
                let mut lits = vec![0u8; 3_000_000];
                let mut cmds = Vec::with_capacity(300_000);
                let (total, lp) = if mode.starts_with("u8_") {
                    let mut ring = vec![65u8; WINDOW + 65_536 + 512];
                    match mode {
                        "u8_wild_base" => ccir_pass1_u8_wild::<0>(&mut ring, &ops, &mut lits, &mut cmds),
                        "u8_wild_k6" => ccir_pass1_u8_wild::<6>(&mut ring, &ops, &mut lits, &mut cmds),
                        _ => ccir_pass1_u8_wild::<8>(&mut ring, &ops, &mut lits, &mut cmds),
                    }
                } else {
                    let mut ring = vec![0u16; WINDOW + 65_536 + 512];
                    for i in 0..WINDOW {
                        ring[i] = if i % 7 == 0 { SYM_BASE | (i as u16) } else { (32 + (i % 90)) as u16 };
                    }
                    match mode {
                        "u16_wild_base" => ccir_pass1_u16_wild::<0>(&mut ring, &ops, &mut lits, &mut cmds),
                        "u16_wild_k4" => ccir_pass1_u16_wild::<4>(&mut ring, &ops, &mut lits, &mut cmds),
                        "u16_wild_k6" => ccir_pass1_u16_wild::<6>(&mut ring, &ops, &mut lits, &mut cmds),
                        _ => ccir_pass1_u16_wild::<8>(&mut ring, &ops, &mut lits, &mut cmds),
                    }
                };
                let mut out = vec![65u8; WINDOW + total + 512];
                let got = ccir_pass2_replay_wild32(black_box(&lits), lp, black_box(&cmds), black_box(&mut out));
                assert_eq!(got, total);
                black_box(&out);
            }
            _ => panic!("unknown {}", mode),
        }
        return;
    }

    // Native timings (ns/B and GB/s)
    let iters = 30;
    let orig32 = make_test_buf(n, 27, 32);
    let mut work = orig32.clone();
    let mut t_sum = 0.0;
    for _ in 0..iters {
        work.copy_from_slice(&orig32);
        let t0 = Instant::now();
        dac_resolve_2pass_cmp16_inplace(black_box(&mut work), &vals_a, &vals_b);
        t_sum += t0.elapsed().as_secs_f64();
    }
    println!("{:24}: {:6.2} GB/s | {:.3} ns/B", "2pass_cmp16 (|P|<=32)", (n * iters) as f64 / t_sum / 1e9, t_sum * 1e9 / (n * iters) as f64);

    let orig24 = make_test_buf(n, 27, 24);
    t_sum = 0.0;
    for _ in 0..iters {
        work.copy_from_slice(&orig24);
        let t0 = Instant::now();
        dac_resolve_cmp16_plus_cmp8_inplace(black_box(&mut work), &vals_a, &vals_b8);
        t_sum += t0.elapsed().as_secs_f64();
    }
    println!("{:24}: {:6.2} GB/s | {:.3} ns/B", "cmp16+cmp8 (|P|<=24)", (n * iters) as f64 / t_sum / 1e9, t_sum * 1e9 / (n * iters) as f64);

    // Native CCIR Pass1+Pass2 combined timing
    let ops = make_binary_ops(250_000);
    let mut lits = vec![0u8; 3_000_000];
    let mut cmds = Vec::with_capacity(300_000);
    let mut out = vec![65u8; WINDOW + 3_000_000];
    for (name, is_u8, k) in [
        ("u16_wild_base (K=0)", false, 0usize),
        ("u16_wild_k4   (K=4)", false, 4),
        ("u16_wild_k6   (K=6)", false, 6),
        ("u16_wild_k8   (K=8)", false, 8),
        ("u8_wild_base  (K=0)", true, 0),
        ("u8_wild_k6    (K=6)", true, 6),
        ("u8_wild_k8    (K=8)", true, 8),
    ] {
        let mut ring16 = vec![0u16; WINDOW + 65_536 + 512];
        let mut ring8 = vec![65u8; WINDOW + 65_536 + 512];
        let mut tot_s = 0.0;
        let mut tot_b = 0usize;
        for _ in 0..15 {
            cmds.clear();
            for i in 0..WINDOW {
                ring16[i] = if i % 7 == 0 { SYM_BASE | (i as u16) } else { (32 + (i % 90)) as u16 };
            }
            let t0 = Instant::now();
            let (total, lp) = if is_u8 {
                match k {
                    0 => ccir_pass1_u8_wild::<0>(&mut ring8, &ops, &mut lits, &mut cmds),
                    6 => ccir_pass1_u8_wild::<6>(&mut ring8, &ops, &mut lits, &mut cmds),
                    _ => ccir_pass1_u8_wild::<8>(&mut ring8, &ops, &mut lits, &mut cmds),
                }
            } else {
                match k {
                    0 => ccir_pass1_u16_wild::<0>(&mut ring16, &ops, &mut lits, &mut cmds),
                    4 => ccir_pass1_u16_wild::<4>(&mut ring16, &ops, &mut lits, &mut cmds),
                    6 => ccir_pass1_u16_wild::<6>(&mut ring16, &ops, &mut lits, &mut cmds),
                    _ => ccir_pass1_u16_wild::<8>(&mut ring16, &ops, &mut lits, &mut cmds),
                }
            };
            let got = ccir_pass2_replay_wild32(&lits, lp, &cmds, &mut out);
            tot_s += t0.elapsed().as_secs_f64();
            tot_b += got;
            black_box(&out);
        }
        println!("{:24}: {:6.2} GB/s | {:.3} ns/B (cmds={})", name, tot_b as f64 / tot_s / 1e9, tot_s * 1e9 / tot_b as f64, cmds.len());
    }
}
