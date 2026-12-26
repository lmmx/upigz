#![forbid(unsafe_code)]
//! CLI driver for Wave 4 safe-kernel BCE ablation, verification, Cachegrind, and indicative A/B.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate::adversarial_suite::{self, Outcome};
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use w4_safe_kernel_bce::ctrl;
use w4_safe_kernel_bce::safe_v2;
use w4_safe_kernel_bce::stats;

struct CountingSink(u64);
impl Write for CountingSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

const ARMS: &[&str] = &[
    "ctrl_as_shipped",
    "ctrl_prealloc",
    "l0_base",
    "l1_cursor",
    "l2_copy",
    "l3_tables",
    "safe_v2_composed",
    "l4_ring64_ctrl",
    "l4_ring128_ctrl",
    "l4_ring192_ctrl",
    "l4_ring256_ctrl",
    "safe_v2_ring64",
    "safe_v2_ring128",
    "safe_v2_ring192",
    "safe_v2_ring128_fusedcrc",
    "safe_v2_ring128_sepcrc",
];

fn run_arm(
    mode: &str,
    padded: &[u8],
    data_len: usize,
    out_buf: &mut [u8],
    ring_buf: &mut [u8],
    out_vec: &mut Vec<u8>,
) -> Result<(u64, u32), &'static str> {
    match mode {
        "ctrl_as_shipped" => {
            let (v, crc) = ctrl::decode_fast_bce_ctrl_as_shipped(padded, data_len)?;
            Ok((v.len() as u64, crc))
        }
        "ctrl_prealloc" => {
            let (n, crc) = ctrl::decode_fast_bce_ctrl_prealloc(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l0_base" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<false, false, false>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l1_cursor" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<true, false, false>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l2_copy" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<false, true, false>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l3_tables" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<false, false, true>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l12_composed" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<true, true, false>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l23_composed" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<false, true, true>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "safe_v2_composed" => {
            let (n, crc) =
                ctrl::decode_safe_v2_prealloc::<true, true, true>(padded, data_len, out_buf)?;
            Ok((n as u64, crc))
        }
        "l4_ring64_ctrl" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, false, false, _>(
                padded, data_len, 65536, ring_buf, &mut sink,
            )
        }
        "l4_ring128_ctrl" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, false, false, _>(
                padded, data_len, 131072, ring_buf, &mut sink,
            )
        }
        "l4_ring192_ctrl" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, false, false, _>(
                padded, data_len, 196608, ring_buf, &mut sink,
            )
        }
        "l4_ring256_ctrl" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, false, false, _>(
                padded, data_len, 262144, ring_buf, &mut sink,
            )
        }
        "safe_v2_ring64" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                padded, data_len, 65536, ring_buf, &mut sink,
            )
        }
        "safe_v2_ring128" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                padded, data_len, 131072, ring_buf, &mut sink,
            )
        }
        "safe_v2_ring192" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                padded, data_len, 196608, ring_buf, &mut sink,
            )
        }
        "l23_ring128" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, true, true, _>(
                padded, data_len, 131072, ring_buf, &mut sink,
            )
        }
        "l23_ring192" => {
            let mut sink = CountingSink(0);
            ctrl::decode_safe_v2_ring_stream::<false, true, true, _>(
                padded, data_len, 196608, ring_buf, &mut sink,
            )
        }
        "safe_v2_ring128_fusedcrc" => {
            let crc = ctrl::decode_safe_v2_ring_fresh_crc_ablation::<true, true, true>(
                padded, data_len, 131072, ring_buf, true, out_vec,
            )?;
            Ok((out_vec.len() as u64, crc))
        }
        "safe_v2_ring128_sepcrc" => {
            let crc = ctrl::decode_safe_v2_ring_fresh_crc_ablation::<true, true, true>(
                padded, data_len, 131072, ring_buf, false, out_vec,
            )?;
            Ok((out_vec.len() as u64, crc))
        }
        _ => Err("unknown mode"),
    }
}

fn run_spectest(n_streams: usize) -> Result<(), &'static str> {
    let mut seed = 0x5EED_CAFE_9876_5432u64;
    let mut short_hist = 0usize;
    let mut checks = 0usize;
    let mut ring = vec![0u8; 262144];
    for i in 0..n_streams {
        let len = match i % 5 {
            0 => (xorshift64(&mut seed) % 4096) as usize,
            1 => 32768 + (xorshift64(&mut seed) % 40000) as usize,
            2 => 65536 + (xorshift64(&mut seed) % 90000) as usize,
            3 => 1000 + (xorshift64(&mut seed) % 10000) as usize,
            _ => (xorshift64(&mut seed) % 20000) as usize,
        };
        if len < 32768 {
            short_hist += 1;
        }
        let mut raw = Vec::with_capacity(len);
        let mode = i % 4;
        for j in 0..len {
            let b = match mode {
                0 => (xorshift64(&mut seed) & 0xFF) as u8,
                1 => b"abcdefghijklmnopqrstuvwxyz0123456789\n"[j % 37],
                2 => {
                    if j % 50 < 25 {
                        b'A' + ((j / 50) % 26) as u8
                    } else {
                        (xorshift64(&mut seed) & 0x0F) as u8
                    }
                }
                _ => {
                    if xorshift64(&mut seed) % 4 == 0 {
                        (xorshift64(&mut seed) & 0xFF) as u8
                    } else {
                        b'a' + (xorshift64(&mut seed) % 6) as u8
                    }
                }
            };
            raw.push(b);
        }
        let level = (i % 11) as u8;
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let gz = wrap_gzip(&deflate, &raw, &GzipOpts::default());
        let padded = ctrl::pad_input(&gz);
        let mut out_buf = vec![0u8; len + 512];
        let blen = out_buf.len();
        let dstart = gz.len() - deflate.len() - 8;
        let mut dec0 = safe_v2::Decoder::<false, false, false>::default();
        let mut dec1 = safe_v2::Decoder::<true, false, false>::default();
        let mut dec2 = safe_v2::Decoder::<false, true, false>::default();
        let mut dec3 = safe_v2::Decoder::<false, false, true>::default();
        let mut decc = safe_v2::Decoder::<true, true, true>::default();
        for arm in 0..5 {
            let (n, _) = match arm {
                0 => dec0.decode(&padded, dstart, &mut out_buf, blen)?,
                1 => dec1.decode(&padded, dstart, &mut out_buf, blen)?,
                2 => dec2.decode(&padded, dstart, &mut out_buf, blen)?,
                3 => dec3.decode(&padded, dstart, &mut out_buf, blen)?,
                _ => decc.decode(&padded, dstart, &mut out_buf, blen)?,
            };
            if &out_buf[..n] != &raw[..] {
                eprintln!("SPECTEST FAIL stream={i} arm={arm} len={len} level={level}");
                return Err("spectest mismatch");
            }
            checks += 1;
        }
        for &cap in &[65536usize, 131072] {
            let mut sink = Vec::with_capacity(len);
            ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                &padded, gz.len(), cap, &mut ring, &mut sink,
            )?;
            if sink != raw {
                eprintln!("SPECTEST RING FAIL stream={i} cap={cap}");
                return Err("spectest ring mismatch");
            }
            checks += 1;
        }
    }
    println!(
        "SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_hist} checks={checks} failures=0"
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w4_safe_kernel_bce <telemetry|verify|spectest|cg|dump|bench> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "telemetry" => {
            for path in &args[2..] {
                let data = fs::read(path).expect("read");
                let t = stats::collect_telemetry(&data).expect("telemetry");
                let m = t.total_matches.max(1) as f64;
                let dynb = t.blocks_dynamic.max(1) as f64;
                println!(
                    "FILE={} raw={} gz={} blk(s={},f={},d={}) lits={} matches={} avg_len={:.2} \
                     dist[1={:.2}%,2-7={:.2}%,8-15={:.2}%,16-31={:.2}%,32+={:.2}%] \
                     ge_len={:.2}% ge_r8={:.2}% ge_r16={:.2}% ge_r32={:.2}%",
                    path.rsplit('/').next().unwrap_or(path),
                    t.raw_bytes,
                    t.gz_bytes,
                    t.blocks_stored,
                    t.blocks_fixed,
                    t.blocks_dynamic,
                    t.total_lits,
                    t.total_matches,
                    t.match_bytes as f64 / m,
                    100.0 * t.dist_1 as f64 / m,
                    100.0 * t.dist_2_7 as f64 / m,
                    100.0 * t.dist_8_15 as f64 / m,
                    100.0 * t.dist_16_31 as f64 / m,
                    100.0 * t.dist_32_plus as f64 / m,
                    100.0 * t.dist_ge_len as f64 / m,
                    100.0 * t.dist_ge_rounded8 as f64 / m,
                    100.0 * t.dist_ge_rounded16 as f64 / m,
                    100.0 * t.dist_ge_rounded32 as f64 / m,
                );
                let _ = dynb;
            }
        }
        "verify" => {
            let results = adversarial_suite::run_all();
            let (mut pass, mut fail, mut pan, mut gap) = (0, 0, 0, 0);
            for r in &results {
                match r.outcome {
                    Outcome::Pass => pass += 1,
                    Outcome::Fail => {
                        eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
                        fail += 1;
                    }
                    Outcome::Panic => {
                        eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
                        pan += 1;
                    }
                    Outcome::KnownGap => {
                        eprintln!("GAP [{}] {}: {}", r.category, r.id, r.detail);
                        gap += 1;
                    }
                }
            }
            println!(
                "ADV_SUMMARY total={} pass={pass} fail={fail} panic={pan} known_gap={gap}",
                results.len()
            );
            assert_eq!((fail, pan, gap), (0, 0, 0));
            let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            run_spectest(n).expect("spectest failed");
        }
        "spectest" => {
            let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            run_spectest(n).expect("spectest failed");
        }
        "cg" => {
            let mode = args[2].as_str();
            let path = &args[3];
            let raw_hint: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            let data = fs::read(path).expect("read");
            let padded = ctrl::pad_input(&data);
            let is_prealloc = matches!(
                mode,
                "ctrl_prealloc"
                    | "l0_base"
                    | "l1_cursor"
                    | "l2_copy"
                    | "l3_tables"
                    | "l12_composed"
                    | "l23_composed"
                    | "safe_v2_composed"
            );
            let is_fresh_ring = matches!(
                mode,
                "safe_v2_ring128_fusedcrc" | "safe_v2_ring128_sepcrc"
            );
            let mut out_buf = if is_prealloc {
                vec![0u8; raw_hint + 1024]
            } else {
                Vec::new()
            };
            let mut ring_buf = if mode.contains("ring") {
                vec![0u8; 262144]
            } else {
                Vec::new()
            };
            let mut out_vec = if is_fresh_ring {
                Vec::with_capacity(raw_hint + 1024)
            } else {
                Vec::new()
            };
            if mode == "none" {
                std::hint::black_box((&padded, &out_buf, &ring_buf, &out_vec));
                return;
            }
            let (n, crc) =
                run_arm(mode, &padded, data.len(), &mut out_buf, &mut ring_buf, &mut out_vec)
                    .expect("decode");
            std::hint::black_box((n, crc));
        }
        "dump" => {
            let mode = args[2].as_str();
            let path = &args[3];
            let raw_hint: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            let data = fs::read(path).expect("read");
            let padded = ctrl::pad_input(&data);
            let mut ring_buf = vec![0u8; 262144];
            let stdout = io::stdout();
            let mut lock = stdout.lock();
            if mode.starts_with("ring") {
                let cap = match mode {
                    "ring64" => 65536,
                    "ring128" => 131072,
                    "ring192" => 196608,
                    "ring256" => 262144,
                    _ => panic!("bad ring mode"),
                };
                ctrl::decode_safe_v2_ring_stream::<true, true, true, _>(
                    &padded,
                    data.len(),
                    cap,
                    &mut ring_buf,
                    &mut lock,
                )
                .expect("dump ring");
            } else if mode == "composed" {
                let mut out_buf = vec![0u8; raw_hint + 1024];
                let (n, _) =
                    ctrl::decode_safe_v2_prealloc::<true, true, true>(&padded, data.len(), &mut out_buf)
                        .expect("dump composed");
                lock.write_all(&out_buf[..n]).expect("write");
            } else if mode == "ctrl_prealloc" {
                let mut out_buf = vec![0u8; raw_hint + 1024];
                let (n, _) =
                    ctrl::decode_fast_bce_ctrl_prealloc(&padded, data.len(), &mut out_buf)
                        .expect("dump ctrl");
                lock.write_all(&out_buf[..n]).expect("write");
            } else if mode == "l1" {
                let mut out_buf = vec![0u8; raw_hint + 1024];
                let (n, _) =
                    ctrl::decode_safe_v2_prealloc::<true, false, false>(&padded, data.len(), &mut out_buf)
                        .expect("dump l1");
                lock.write_all(&out_buf[..n]).expect("write");
            } else if mode == "l2" {
                let mut out_buf = vec![0u8; raw_hint + 1024];
                let (n, _) =
                    ctrl::decode_safe_v2_prealloc::<false, true, false>(&padded, data.len(), &mut out_buf)
                        .expect("dump l2");
                lock.write_all(&out_buf[..n]).expect("write");
            } else if mode == "l3" {
                let mut out_buf = vec![0u8; raw_hint + 1024];
                let (n, _) =
                    ctrl::decode_safe_v2_prealloc::<false, false, true>(&padded, data.len(), &mut out_buf)
                        .expect("dump l3");
                lock.write_all(&out_buf[..n]).expect("write");
            } else {
                panic!("unknown dump mode {mode}");
            }
            lock.flush().expect("flush");
        }
        "bench" => {
            let path = &args[2];
            let raw_hint: usize = args[3].parse().expect("raw_hint");
            let rounds: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(11);
            let sel_arms: Vec<&str> = if args.len() > 5 {
                args[5].split(',').collect()
            } else {
                ARMS.to_vec()
            };
            let data = fs::read(path).expect("read");
            let padded = ctrl::pad_input(&data);
            let mut out_buf = vec![0u8; raw_hint + 1024];
            let mut ring_buf = vec![0u8; 262144];
            let mut out_vec = Vec::with_capacity(raw_hint + 1024);
            let mut seed = 0xBADC_0FFE_E0DD_F00Du64;
            println!("round,arm,ms,bytes,crc");
            for r in 0..rounds {
                let mut order = sel_arms.clone();
                // Fisher-Yates shuffle
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let (n, crc) =
                        run_arm(arm, &padded, data.len(), &mut out_buf, &mut ring_buf, &mut out_vec)
                            .expect("bench arm");
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    println!("{r},{arm},{ms:.4},{n},{crc:08x}");
                }
            }
        }
        other => {
            eprintln!("unknown cmd: {other}");
            std::process::exit(2);
        }
    }
}
