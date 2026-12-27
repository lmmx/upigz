#![forbid(unsafe_code)]
//! Isolated Cachegrind probe comparing L2 match-copy + linear-rewind cost in:
//!   - W5 u16 ring (384 KiB, stride 163,518)
//!   - L2 u16 ring (192 KiB, stride 65,536)
//!   - L2 u8 Palette-Ring (160 KiB, stride 131,072)
//! across realistic match length/distance distributions matching calibration census.

use std::env;
use std::hint::black_box;

const WINDOW: usize = 32_768;
const COPY_WIN: usize = 288;

#[inline(always)]
fn match_copy_u8_l2(buf: &mut [u8], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    let (hist, tail) = buf.split_at_mut(o);
    let dest: &mut [u8; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
    if dst >= 32 {
        let s0: &[u8; 32] = hist[s..s + 32].try_into().unwrap();
        let d0: &mut [u8; 32] = (&mut dest[..32]).try_into().unwrap();
        *d0 = *s0;
        if len > 32 && dst >= len {
            let (sc, _) = hist[s + 32..s + len].as_chunks::<32>();
            let (dc, _) = dest[32..len].as_chunks_mut::<32>();
            for (d, sr) in dc.iter_mut().zip(sc.iter()) { *d = *sr; }
            if (len - 32) & 31 != 0 {
                let sl: &[u8; 32] = hist[s + len - 32..s + len].try_into().unwrap();
                let dl: &mut [u8; 32] = (&mut dest[len - 32..len]).try_into().unwrap();
                *dl = *sl;
            }
            return;
        }
    }
    if dst >= len {
        dest[..len].copy_from_slice(&hist[s..s + len]);
    } else {
        let d_init = dst.min(len);
        dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
        let mut filled = d_init;
        while filled < len {
            let step = filled.min(len - filled);
            let (l, r) = dest.split_at_mut(filled);
            r[..step].copy_from_slice(&l[..step]);
            filled += step;
        }
    }
}

#[inline(always)]
fn match_copy_u16_l2(buf: &mut [u16], o: usize, dst: usize, len: usize) {
    let s = o - dst;
    let (hist, tail) = buf.split_at_mut(o);
    let dest: &mut [u16; COPY_WIN] = (&mut tail[..COPY_WIN]).try_into().unwrap();
    if dst >= 16 {
        let s0: &[u16; 16] = hist[s..s + 16].try_into().unwrap();
        let d0: &mut [u16; 16] = (&mut dest[..16]).try_into().unwrap();
        *d0 = *s0;
        if len > 16 && dst >= len {
            let (sc, _) = hist[s + 16..s + len].as_chunks::<16>();
            let (dc, _) = dest[16..len].as_chunks_mut::<16>();
            for (d, sr) in dc.iter_mut().zip(sc.iter()) { *d = *sr; }
            if (len - 16) & 15 != 0 {
                let sl: &[u16; 16] = hist[s + len - 16..s + len].try_into().unwrap();
                let dl: &mut [u16; 16] = (&mut dest[len - 16..len]).try_into().unwrap();
                *dl = *sl;
            }
            return;
        }
    }
    if dst >= len {
        dest[..len].copy_from_slice(&hist[s..s + len]);
    } else {
        let d_init = dst.min(len);
        dest[..d_init].copy_from_slice(&hist[s..s + d_init]);
        let mut filled = d_init;
        while filled < len {
            let step = filled.min(len - filled);
            let (l, r) = dest.split_at_mut(filled);
            r[..step].copy_from_slice(&l[..step]);
            filled += step;
        }
    }
}

fn gen_matches(n_bytes: usize, avg_len: usize) -> Vec<(u16, u16)> {
    let mut s = 0xCAFE_BABE_1234_5678u64;
    let mut out = Vec::new();
    let mut total = 0usize;
    while total < n_bytes {
        s ^= s << 13; s ^= s >> 7; s ^= s << 17;
        let len = (3 + ((s as usize) % (2 * avg_len).max(4))).min(258);
        let dist = 32 + (((s >> 16) as usize) % (WINDOW - 32));
        out.push((len as u16, dist as u16));
        total += len;
    }
    out
}

#[inline(never)]
fn run_u16_ring(matches: &[(u16, u16)], stride: usize) -> u64 {
    let rewind_at = WINDOW + stride;
    let mut buf = vec![0u16; rewind_at + COPY_WIN + 64];
    for i in 0..WINDOW { buf[i] = 0x8000 | (i as u16); }
    let mut o = WINDOW;
    let mut rw = 0u64;
    for &(len, dist) in matches {
        if o >= rewind_at {
            buf.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
            rw += 1;
        }
        match_copy_u16_l2(&mut buf, o, dist as usize, len as usize);
        o += len as usize;
    }
    black_box(buf[o - 1] as u64 + rw)
}

#[inline(never)]
fn run_u8_ring(matches: &[(u16, u16)], stride: usize) -> u64 {
    let rewind_at = WINDOW + stride;
    let mut buf = vec![0u8; rewind_at + COPY_WIN + 64];
    for i in 0..WINDOW { buf[i] = (i & 0xFF) as u8; }
    let mut o = WINDOW;
    let mut rw = 0u64;
    for &(len, dist) in matches {
        if o >= rewind_at {
            buf.copy_within(o - WINDOW..o, 0);
            o = WINDOW;
            rw += 1;
        }
        match_copy_u8_l2(&mut buf, o, dist as usize, len as usize);
        o += len as usize;
    }
    black_box(buf[o - 1] as u64 + rw)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let kind = args.get(1).map(|s| s.as_str()).unwrap_or("noop");
    let n_bytes: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4 * 1024 * 1024);
    let avg_len: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(25);
    let matches = gen_matches(n_bytes, avg_len);
    match kind {
        "noop" => { black_box(&matches); }
        "u16_384k" => { black_box(run_u16_ring(&matches, 163_518)); }
        "u16_192k" => { black_box(run_u16_ring(&matches, 65_536)); }
        "u8_160k" => { black_box(run_u8_ring(&matches, 131_072)); }
        other => panic!("unknown {other}"),
    }
}
