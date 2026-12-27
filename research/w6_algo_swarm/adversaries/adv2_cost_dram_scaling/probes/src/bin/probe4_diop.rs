#![forbid(unsafe_code)]
//! Probe 4: Exact Cachegrind & native measurement of `DIOP-IBP` Pass-2 forward/reverse
//! shift-resolve + `copy_within` + `crc32fast` under realistic (`0%`, `±10%`, `±50%`) ratio skew!
//! Tests both `LUT256` (scalar 8-way vs LLVM vpinsrb) and `Tier16`/`Tier8` mux, PLUS
//! `copy_within` forward (left shift) and reverse (right shift) on 16 MiB buffers!

use std::env;
use std::hint::black_box;
use std::time::Instant;

const STRIPE: usize = 65_536;

/// Safe Rust 8-way scalar LUT shift: `dst[i] = lut[src[i]]`, handling arbitrary overlap
/// via direction (dst_off <= src_off forward; dst_off > src_off reverse by 64K stripe).
#[inline(never)]
fn diop_shift_lut256_scalar8(
    buf: &mut [u8],
    src_off: usize,
    dst_off: usize,
    len: usize,
    lut: &[u8; 256],
) -> u32 {
    let mut h = crc32fast::Hasher::new();
    if dst_off <= src_off {
        let mut done = 0usize;
        while done < len {
            let n = STRIPE.min(len - done);
            let s0 = src_off + done;
            let d0 = dst_off + done;
            let mut i = 0usize;
            while i + 8 <= n {
                let b0 = lut[buf[s0 + i] as usize];
                let b1 = lut[buf[s0 + i + 1] as usize];
                let b2 = lut[buf[s0 + i + 2] as usize];
                let b3 = lut[buf[s0 + i + 3] as usize];
                let b4 = lut[buf[s0 + i + 4] as usize];
                let b5 = lut[buf[s0 + i + 5] as usize];
                let b6 = lut[buf[s0 + i + 6] as usize];
                let b7 = lut[buf[s0 + i + 7] as usize];
                buf[d0 + i] = b0;
                buf[d0 + i + 1] = b1;
                buf[d0 + i + 2] = b2;
                buf[d0 + i + 3] = b3;
                buf[d0 + i + 4] = b4;
                buf[d0 + i + 5] = b5;
                buf[d0 + i + 6] = b6;
                buf[d0 + i + 7] = b7;
                i += 8;
            }
            while i < n {
                buf[d0 + i] = lut[buf[s0 + i] as usize];
                i += 1;
            }
            h.update(&buf[d0..d0 + n]);
            done += n;
        }
        h.finalize()
    } else {
        // Right shift: must process high-to-low!
        // Note: if shift = dst_off - src_off < STRIPE, stripe size MUST be clamped to `shift`
        // OR processed backward byte-by-byte / sub-stripe to avoid overwriting unread src!
        let shift = dst_off - src_off;
        let step_cap = STRIPE.min(shift).max(1);
        let mut rem = len;
        let mut combined: Option<(u32, u64)> = None;
        while rem > 0 {
            let n = step_cap.min(rem);
            let off = rem - n;
            let s0 = src_off + off;
            let d0 = dst_off + off;
            let mut i = 0usize;
            while i + 8 <= n {
                let b0 = lut[buf[s0 + i] as usize];
                let b1 = lut[buf[s0 + i + 1] as usize];
                let b2 = lut[buf[s0 + i + 2] as usize];
                let b3 = lut[buf[s0 + i + 3] as usize];
                let b4 = lut[buf[s0 + i + 4] as usize];
                let b5 = lut[buf[s0 + i + 5] as usize];
                let b6 = lut[buf[s0 + i + 6] as usize];
                let b7 = lut[buf[s0 + i + 7] as usize];
                buf[d0 + i] = b0;
                buf[d0 + i + 1] = b1;
                buf[d0 + i + 2] = b2;
                buf[d0 + i + 3] = b3;
                buf[d0 + i + 4] = b4;
                buf[d0 + i + 5] = b5;
                buf[d0 + i + 6] = b6;
                buf[d0 + i + 7] = b7;
                i += 8;
            }
            while i < n {
                buf[d0 + i] = lut[buf[s0 + i] as usize];
                i += 1;
            }
            let mut sh = crc32fast::Hasher::new();
            sh.update(&buf[d0..d0 + n]);
            let scrc = sh.finalize();
            combined = Some(match combined {
                None => (scrc, n as u64),
                Some((rcrc, rlen)) => {
                    let mut lh = crc32fast::Hasher::new_with_initial_len(scrc, n as u64);
                    let rh = crc32fast::Hasher::new_with_initial_len(rcrc, rlen);
                    lh.combine(&rh);
                    (lh.finalize(), rlen + n as u64)
                }
            });
            rem = off;
        }
        combined.map(|x| x.0).unwrap_or(0)
    }
}

/// Safe Rust Tier-16 AVX2 mux shift (contiguous `0x80..0x8F`) handling right-shift clamping!
#[inline(never)]
fn diop_shift_tier16_mux(
    buf: &mut [u8],
    src_off: usize,
    dst_off: usize,
    len: usize,
    vals: &[u8; 16],
) -> u32 {
    let mut h = crc32fast::Hasher::new();
    let v = *vals;
    if dst_off <= src_off {
        let mut done = 0usize;
        while done < len {
            let n = STRIPE.min(len - done);
            let s0 = src_off + done;
            let d0 = dst_off + done;
            // Disjoint or left-shift: split_at_mut if non-overlapping, else 32B block copy
            let mut i = 0usize;
            while i + 32 <= n {
                let mut tmp = [0u8; 32];
                tmp.copy_from_slice(&buf[s0 + i..s0 + i + 32]);
                for b in &mut tmp {
                    let x = *b;
                    let mut r = x;
                    for k in 0..16 {
                        if x == (0x80 + k as u8) {
                            r = v[k];
                        }
                    }
                    *b = r;
                }
                buf[d0 + i..d0 + i + 32].copy_from_slice(&tmp);
                i += 32;
            }
            while i < n {
                let x = buf[s0 + i];
                buf[d0 + i] = if x >= 0x80 && x < 0x90 { v[(x - 0x80) as usize] } else { x };
                i += 1;
            }
            h.update(&buf[d0..d0 + n]);
            done += n;
        }
        h.finalize()
    } else {
        let shift = dst_off - src_off;
        let step_cap = STRIPE.min(shift).max(32);
        let mut rem = len;
        let mut combined: Option<(u32, u64)> = None;
        while rem > 0 {
            let n = step_cap.min(rem);
            let off = rem - n;
            let s0 = src_off + off;
            let d0 = dst_off + off;
            // Process in reverse 32B chunks if shift < 32, else forward inside stripe!
            if shift >= n {
                let mut i = 0usize;
                while i + 32 <= n {
                    let mut tmp = [0u8; 32];
                    tmp.copy_from_slice(&buf[s0 + i..s0 + i + 32]);
                    for b in &mut tmp {
                        let x = *b;
                        let mut r = x;
                        for k in 0..16 {
                            if x == (0x80 + k as u8) {
                                r = v[k];
                            }
                        }
                        *b = r;
                    }
                    buf[d0 + i..d0 + i + 32].copy_from_slice(&tmp);
                    i += 32;
                }
                while i < n {
                    let x = buf[s0 + i];
                    buf[d0 + i] = if x >= 0x80 && x < 0x90 { v[(x - 0x80) as usize] } else { x };
                    i += 1;
                }
            } else {
                // shift < 32 (rare small right shift!): byte-by-byte reverse
                for i in (0..n).rev() {
                    let x = buf[s0 + i];
                    buf[d0 + i] = if x >= 0x80 && x < 0x90 { v[(x - 0x80) as usize] } else { x };
                }
            }
            let mut sh = crc32fast::Hasher::new();
            sh.update(&buf[d0..d0 + n]);
            let scrc = sh.finalize();
            combined = Some(match combined {
                None => (scrc, n as u64),
                Some((rcrc, rlen)) => {
                    let mut lh = crc32fast::Hasher::new_with_initial_len(scrc, n as u64);
                    let rh = crc32fast::Hasher::new_with_initial_len(rcrc, rlen);
                    lh.combine(&rh);
                    (lh.finalize(), rlen + n as u64)
                }
            });
            rem = off;
        }
        combined.map(|x| x.0).unwrap_or(0)
    }
}

/// Phase C / spill / bridge `copy_within` (tests Inv2's provisional `0.35 Ir/B` bound!)
#[inline(never)]
fn diop_copy_within(buf: &mut [u8], src_off: usize, dst_off: usize, len: usize) -> u8 {
    buf.copy_within(src_off..src_off + len, dst_off);
    buf[dst_off + len - 1]
}

fn make_buf(total: usize) -> (Vec<u8>, [u8; 256], [u8; 16]) {
    let mut buf = vec![0u8; total];
    let mut x = 0x1234_5678_9abc_def0u64;
    for b in &mut buf {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let r = (x & 255) as u8;
        *b = if r < 77 { 0x80 + (r & 15) } else { b'a' + (r % 26) };
    }
    let mut lut = [0u8; 256];
    for i in 0..256 {
        lut[i] = i as u8;
    }
    let mut vals = [0u8; 16];
    for k in 0..16 {
        let rep = b'A' + (k as u8);
        lut[0x80 + k] = rep;
        vals[k] = rep;
    }
    (buf, lut, vals)
}

/// Safe Rust `split_at_mut` (when |shift| >= STRIPE) + 64K scratch buffer (when 0 < |shift| < STRIPE)
/// — the ONLY way in safe Rust to achieve disjoint-slice LUT speed AND avoid right-shift corruption!
#[inline(never)]
fn diop_shift_lut256_split_or_scratch(
    buf: &mut [u8],
    src_off: usize,
    dst_off: usize,
    len: usize,
    lut: &[u8; 256],
) -> u32 {
    let mut h = crc32fast::Hasher::new();
    if dst_off <= src_off {
        let shift = src_off - dst_off;
        let mut scratch = [0u8; STRIPE];
        let mut done = 0usize;
        while done < len {
            let n = STRIPE.min(len - done);
            let s0 = src_off + done;
            let d0 = dst_off + done;
            if shift >= n {
                let (left, right) = buf.split_at_mut(s0);
                let dst = &mut left[d0..d0 + n];
                let src = &right[..n];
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
                for (s, d) in sr.iter().zip(dr.iter_mut()) {
                    *d = lut[*s as usize];
                }
            } else {
                scratch[..n].copy_from_slice(&buf[s0..s0 + n]);
                let dst = &mut buf[d0..d0 + n];
                let (sc, sr) = scratch[..n].as_chunks::<8>();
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
                for (s, d) in sr.iter().zip(dr.iter_mut()) {
                    *d = lut[*s as usize];
                }
            }
            h.update(&buf[d0..d0 + n]);
            done += n;
        }
        h.finalize()
    } else {
        let shift = dst_off - src_off;
        let mut scratch = [0u8; STRIPE];
        let mut rem = len;
        let mut combined: Option<(u32, u64)> = None;
        while rem > 0 {
            let n = STRIPE.min(rem);
            let off = rem - n;
            let s0 = src_off + off;
            let d0 = dst_off + off;
            if shift >= n {
                let (left, right) = buf.split_at_mut(d0);
                let src = &left[s0..s0 + n];
                let dst = &mut right[..n];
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
                for (s, d) in sr.iter().zip(dr.iter_mut()) {
                    *d = lut[*s as usize];
                }
            } else {
                scratch[..n].copy_from_slice(&buf[s0..s0 + n]);
                let dst = &mut buf[d0..d0 + n];
                let (sc, sr) = scratch[..n].as_chunks::<8>();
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
                for (s, d) in sr.iter().zip(dr.iter_mut()) {
                    *d = lut[*s as usize];
                }
            }
            let mut sh = crc32fast::Hasher::new();
            sh.update(&buf[d0..d0 + n]);
            let scrc = sh.finalize();
            combined = Some(match combined {
                None => (scrc, n as u64),
                Some((rcrc, rlen)) => {
                    let mut lh = crc32fast::Hasher::new_with_initial_len(scrc, n as u64);
                    let rh = crc32fast::Hasher::new_with_initial_len(rcrc, rlen);
                    lh.combine(&rh);
                    (lh.finalize(), rlen + n as u64)
                }
            });
            rem = off;
        }
        combined.map(|x| x.0).unwrap_or(0)
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("bench");
    let len: usize = 8 * 1024 * 1024; // 8 MiB chunk shift
    let margin: usize = 4 * 1024 * 1024;
    let (mut buf, lut, vals) = make_buf(len + margin);

    if mode == "noop" {
        black_box(&buf);
        println!("noop");
        return;
    }
    if mode == "bench" {
        let cases: &[(&str, usize, usize)] = &[
            ("copy_left_10pct", 800_000, 0),
            ("copy_right_10pct", 0, 800_000),
            ("copy_right_50pct", 0, 4_000_000),
            ("copy_right_16B", 0, 16),
            ("lut256_left_10pct", 800_000, 0),
            ("lut256_right_10pct", 0, 800_000),
            ("lut256_right_16B", 0, 16),
            ("lut256_split_left", 800_000, 0),
            ("lut256_scratch_16B", 0, 16),
            ("tier16_left_10pct", 800_000, 0),
            ("tier16_right_10pct", 0, 800_000),
            ("tier16_right_16B", 0, 16),
        ];
        for &(name, s, d) in cases {
            let mut ts = Vec::new();
            let mut acc = 0u32;
            for _ in 0..11 {
                let t0 = Instant::now();
                acc ^= match name {
                    n if n.starts_with("copy_") => diop_copy_within(&mut buf, s, d, len) as u32,
                    "lut256_split_left" | "lut256_scratch_16B" => {
                        diop_shift_lut256_split_or_scratch(&mut buf, s, d, len, &lut)
                    }
                    n if n.starts_with("lut256_") => diop_shift_lut256_scalar8(&mut buf, s, d, len, &lut),
                    _ => diop_shift_tier16_mux(&mut buf, s, d, len, &vals),
                };
                ts.push(t0.elapsed().as_secs_f64());
            }
            ts.sort_by(|a, b| a.total_cmp(b));
            let med = ts[5];
            println!("{name:<22} med_ms={:.3} gbs={:.3} acc={acc:#010x}", med * 1e3, (len as f64) / (med * 1e9));
        }
        return;
    }

    let out = match mode {
        "copy_left_10pct" => diop_copy_within(&mut buf, 800_000, 0, len) as u32,
        "copy_right_10pct" => diop_copy_within(&mut buf, 0, 800_000, len) as u32,
        "copy_right_50pct" => diop_copy_within(&mut buf, 0, 4_000_000, len) as u32,
        "copy_right_16B" => diop_copy_within(&mut buf, 0, 16, len) as u32,
        "lut256_left_10pct" => diop_shift_lut256_scalar8(&mut buf, 800_000, 0, len, &lut),
        "lut256_right_10pct" => diop_shift_lut256_scalar8(&mut buf, 0, 800_000, len, &lut),
        "lut256_right_16B" => diop_shift_lut256_scalar8(&mut buf, 0, 16, len, &lut),
        "lut256_split_left" => diop_shift_lut256_split_or_scratch(&mut buf, 800_000, 0, len, &lut),
        "lut256_scratch_16B" => diop_shift_lut256_split_or_scratch(&mut buf, 0, 16, len, &lut),
        "tier16_left_10pct" => diop_shift_tier16_mux(&mut buf, 800_000, 0, len, &vals),
        "tier16_right_10pct" => diop_shift_tier16_mux(&mut buf, 0, 800_000, len, &vals),
        "tier16_right_16B" => diop_shift_tier16_mux(&mut buf, 0, 16, len, &vals),
        other => panic!("unknown mode: {other}"),
    };
    println!("{mode} out={out:#010x}");
}
