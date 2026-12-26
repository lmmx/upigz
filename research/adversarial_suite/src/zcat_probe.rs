//! Controlled Task A probes:
//!  1. `zcat_probe`: exact phase-by-phase breakdown of `zcat -P1` on `wd-256.json.gz`,
//!     isolating the `want_len + 128K` vs `1M + SLACK` doubling bug, zeroing (`calloc` vs
//!     `with_capacity`), `run::<u8>` vs `decode()` (exact buffer), CRC-32, and `write_all`
//!     (single 256 MiB vs 1 MiB chunked writes).
//!  2. `par_probe`: single-arm runnable entry points for `valgrind --tool=cachegrind` to
//!     attribute exact `Ir`, `D1mr`, `DLmr`, `DLmw` counts for `par -t1`, `u8_direct`,
//!     `u16_full`, and `pass2_resolve` (comparing `PW = 4` copy width, bounds checks,
//!     and `par.rs:236-238` resolution gather).

use crate::fast::{self, SLACK};
use crate::par;
use crate::{gz_body_checked, pad_input, WINDOW};
use std::io::Write;
use std::time::Instant;

fn read_minflt() -> u64 {
    // Field 10 of /proc/self/stat is minflt (minor page faults)
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after_comm = s.rsplit_once(')').map(|x| x.1).unwrap_or("");
    after_comm.split_whitespace().nth(7).and_then(|x| x.parse().ok()).unwrap_or(0)
}

fn read_rss_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: u64 = s.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    (pages * 4096) as f64 / (1024.0 * 1024.0)
}

/// Run a single `zcat -P1` variant and print exact per-phase timings + minflt + RSS.
pub fn run_zcat_variant(path: &str, variant: &str, write_to_devnull: bool) {
    let t_start = Instant::now();
    let f0 = read_minflt();

    let mut inp = std::fs::read(path).unwrap();
    let flen = inp.len();
    inp.resize(flen + crate::IN_PAD, 0);
    let body = gz_body_checked(&inp, 0).unwrap();
    let want_crc = u32::from_le_bytes(inp[flen - 8..flen - 4].try_into().unwrap());
    let want_len = u32::from_le_bytes(inp[flen - 4..flen].try_into().unwrap());
    let t_read = t_start.elapsed();
    let f_read = read_minflt();

    let mut d = fast::Decoder::default();
    let t_alloc0 = Instant::now();
    let f_alloc0 = read_minflt();

    let (buf, out_len, t_alloc, f_alloc, t_dec, f_dec, cap_after) = match variant {
        // Exact replica of src/main.rs:531-534 (triggers 2x resize doubling at last 896 KiB!)
        "unmod" => {
            let mut buf: Vec<u8> = vec![0; want_len as usize + (1 << 17)];
            let t_alloc = t_alloc0.elapsed();
            let f_alloc = read_minflt();
            let t_dec0 = Instant::now();
            let o = d.run::<u8>(&inp, body as u64 * 8, &mut buf, 0, u64::MAX).unwrap();
            assert!(o.finished);
            let t_dec = t_dec0.elapsed();
            let f_dec = read_minflt();
            let cap = buf.capacity();
            (buf, o.o, t_alloc, f_alloc, t_dec, f_dec, cap)
        }
        // Fix only the margin mismatch: want_len + (1 << 20) + SLACK so run::<u8> NEVER doubles
        "no_double_calloc" => {
            let mut buf: Vec<u8> = vec![0; want_len as usize + (1 << 20) + SLACK];
            let t_alloc = t_alloc0.elapsed();
            let f_alloc = read_minflt();
            let t_dec0 = Instant::now();
            let o = d.run::<u8>(&inp, body as u64 * 8, &mut buf, 0, u64::MAX).unwrap();
            assert!(o.finished);
            let t_dec = t_dec0.elapsed();
            let f_dec = read_minflt();
            let cap = buf.capacity();
            (buf, o.o, t_alloc, f_alloc, t_dec, f_dec, cap)
        }
        // Use fixed-buffer decode() (no grow logic, exact allocation) with calloc
        "decode_exact_calloc" => {
            let mut buf: Vec<u8> = vec![0; want_len as usize + SLACK];
            let t_alloc = t_alloc0.elapsed();
            let f_alloc = read_minflt();
            let t_dec0 = Instant::now();
            let (n, _end) = d.decode(&inp, body, &mut buf, want_len as usize).unwrap();
            let t_dec = t_dec0.elapsed();
            let f_dec = read_minflt();
            let cap = buf.capacity();
            (buf, n, t_alloc, f_alloc, t_dec, f_dec, cap)
        }
        // Exact buffer with uninitialized capacity (set_len after decode? Wait: safe Rust!)
        // Safe Rust with `reserve` only cannot pass `&mut [u8]` without initializing; instead
        // measure `Vec::with_capacity` + `run::<u8>` where `resize` runs inside — OR compare
        // `resize` in 1 MiB chunks vs `calloc`!
        "no_double_1m_zero_chunk" => {
            let mut buf: Vec<u8> = vec![0; want_len as usize + (1 << 20) + SLACK];
            let t_alloc = t_alloc0.elapsed();
            let f_alloc = read_minflt();
            let t_dec0 = Instant::now();
            let (n, _end) = d.decode(&inp, body, &mut buf, want_len as usize).unwrap();
            let t_dec = t_dec0.elapsed();
            let f_dec = read_minflt();
            let cap = buf.capacity();
            (buf, n, t_alloc, f_alloc, t_dec, f_dec, cap)
        }
        // Same as decode_exact_calloc, but explicitly chunked 1 MiB writes + fused-order CRC
        "decode_chunked_1m" => {
            let mut buf: Vec<u8> = vec![0; want_len as usize + SLACK];
            let t_alloc = t_alloc0.elapsed();
            let f_alloc = read_minflt();
            let t_dec0 = Instant::now();
            let (n, _end) = d.decode(&inp, body, &mut buf, want_len as usize).unwrap();
            let t_dec = t_dec0.elapsed();
            let f_dec = read_minflt();
            let t_crc0 = Instant::now();
            let mut h = crc32fast::Hasher::new();
            let mut sink = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
            for chunk in buf[..n].chunks(1 << 20) {
                h.update(chunk);
                if write_to_devnull {
                    sink.write_all(chunk).unwrap();
                }
            }
            assert_eq!(h.finalize(), want_crc);
            assert_eq!(n as u32, want_len);
            let t_crc_wr = t_crc0.elapsed();
            let f_end = read_minflt();
            let total = t_start.elapsed();
            println!(
                "{variant}: total={:.1}ms ({:.1} MB/s) read={:.1}ms alloc={:.1}ms dec={:.1}ms crc+wr={:.1}ms cap={:.1}MB rss={:.1}MB minflt={} (alloc_flt={}, dec_flt={}, end_flt={})",
                total.as_secs_f64() * 1000.0,
                n as f64 / total.as_secs_f64() / 1e6,
                t_read.as_secs_f64() * 1000.0,
                t_alloc.as_secs_f64() * 1000.0,
                t_dec.as_secs_f64() * 1000.0,
                t_crc_wr.as_secs_f64() * 1000.0,
                buf.capacity() as f64 / (1024.0 * 1024.0),
                read_rss_mb(),
                f_end - f0,
                f_alloc - f_alloc0,
                f_dec - f_alloc,
                f_end - f_dec,
            );
            return;
        }
        other => panic!("unknown zcat variant {other}"),
    };

    let t_crc0 = Instant::now();
    let mut h = crc32fast::Hasher::new();
    h.update(&buf[..out_len]);
    assert_eq!(h.finalize(), want_crc, "CRC-32 mismatch");
    assert_eq!(out_len as u32, want_len, "ISIZE mismatch");
    let t_crc = t_crc0.elapsed();
    let f_crc = read_minflt();

    let t_wr0 = Instant::now();
    if write_to_devnull {
        let mut sink = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
        sink.write_all(&buf[..out_len]).unwrap();
    }
    let t_wr = t_wr0.elapsed();
    let f_wr = read_minflt();
    let total = t_start.elapsed();
    println!(
        "{variant}: total={:.1}ms ({:.1} MB/s) read={:.1}ms alloc={:.1}ms dec={:.1}ms crc={:.1}ms wr={:.1}ms cap={:.1}MB rss={:.1}MB minflt={} (read_flt={}, alloc_flt={}, dec_flt={}, crc_flt={})",
        total.as_secs_f64() * 1000.0,
        out_len as f64 / total.as_secs_f64() / 1e6,
        t_read.as_secs_f64() * 1000.0,
        t_alloc.as_secs_f64() * 1000.0,
        t_dec.as_secs_f64() * 1000.0,
        t_crc.as_secs_f64() * 1000.0,
        t_wr.as_secs_f64() * 1000.0,
        cap_after as f64 / (1024.0 * 1024.0),
        read_rss_mb(),
        f_wr - f0,
        f_read - f0,
        f_alloc - f_alloc0,
        f_dec - f_alloc,
        f_crc - f_dec,
    );
}

/// Run a single-thread chunked arm for cachegrind or timing:
///   arm in {"u8_direct", "u16_full", "par_t1"}
pub fn run_par_probe(path: &str, arm: &str, chunk_kib: usize) {
    let raw = std::fs::read(path).unwrap();
    let flen = raw.len();
    let body = gz_body_checked(&raw, 0).unwrap();
    let body_end = flen - 8;
    let want_len = u32::from_le_bytes(raw[flen - 4..flen].try_into().unwrap()) as usize;
    let inp = pad_input(&raw);
    let chunk_bytes = chunk_kib * 1024;

    let t0 = Instant::now();
    match arm {
        "u8_direct" => {
            let mut d = fast::Decoder::default();
            let mut out = vec![0u8; want_len + SLACK];
            let (n, _) = d.decode(&inp, body, &mut out, want_len).unwrap();
            assert_eq!(n, want_len);
            std::hint::black_box(&out[..n]);
        }
        "u16_full" => {
            let mut d = fast::Decoder::default();
            let mut sym: Vec<u16> = vec![0; WINDOW + want_len + (1 << 20) + SLACK];
            for (i, v) in sym[..WINDOW].iter_mut().enumerate() {
                *v = 256 + i as u16;
            }
            let o = d.run::<u16>(&inp, (body * 8) as u64, &mut sym, WINDOW, u64::MAX).unwrap();
            assert_eq!(o.o - WINDOW, want_len);
            std::hint::black_box(&sym[WINDOW..o.o]);
        }
        "par_t1" => {
            let mut pool = Vec::new();
            let st = par::decompress(&inp, body, body_end, 1, chunk_bytes, &mut pool).unwrap();
            let total: usize = pool.iter().map(|c| c.len).sum();
            assert_eq!(total, want_len);
            eprintln!("par_t1: {} chunks, marker_frac={:.4}", st.chunks, st.marker_frac);
            std::hint::black_box(&pool);
        }
        other => panic!("unknown par probe arm {other}"),
    }
    let dt = t0.elapsed();
    println!(
        "{arm}: {:.2} ms ({:.1} MB/s)",
        dt.as_secs_f64() * 1000.0,
        want_len as f64 / dt.as_secs_f64() / 1e6
    );
}
