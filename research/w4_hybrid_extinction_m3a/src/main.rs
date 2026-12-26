#![forbid(unsafe_code)]
//! Wave 4 Peer 6 CLI harness:
//!   census [corpora_dir]
//!   verify [corpora_dir]
//!   spectest <N>
//!   bench <corpora_dir> [rounds] [chunk_bytes]
//!   cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads>

use std::env;
use std::fs;
use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{self, GzipOpts};
use upigz_integration_candidate::m3a::finder;
use w4_hybrid_extinction_m3a::census::{run_census, CensusStats};
use w4_hybrid_extinction_m3a::pipeline::{
    decode_fresh_padded_w4, decode_stream_padded_w4, W4StreamScratch,
};
use w4_hybrid_extinction_m3a::sha256::{sha256_hex, Sha256};
use w4_hybrid_extinction_m3a::tokens::RewindSize;

struct HashSink {
    hasher: Sha256,
    bytes: u64,
}
impl HashSink {
    fn new() -> Self {
        Self {
            hasher: Sha256::default(),
            bytes: 0,
        }
    }
    fn finalize(self) -> (u64, String) {
        (self.bytes, self.hasher.finalize_hex())
    }
}
impl Write for HashSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.hasher.update(buf);
        self.bytes += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    M3aLinComposed,
    M3a6aOnly,
    M3a6bOnly,
    M3a6ab,
}

const ALL_ARMS: [Arm; 4] = [
    Arm::M3aLinComposed,
    Arm::M3a6aOnly,
    Arm::M3a6bOnly,
    Arm::M3a6ab,
];

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::M3aLinComposed => "m3a_lin_composed",
            Arm::M3a6aOnly => "m3a_6a_only",
            Arm::M3a6bOnly => "m3a_6b_only",
            Arm::M3a6ab => "m3a_6ab",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "m3a_lin_composed" => Some(Arm::M3aLinComposed),
            "m3a_6a_only" => Some(Arm::M3a6aOnly),
            "m3a_6b_only" => Some(Arm::M3a6bOnly),
            "m3a_6ab" => Some(Arm::M3a6ab),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Pools {
    base: W4StreamScratch,
    a6: W4StreamScratch,
    b6: W4StreamScratch,
    ab6: W4StreamScratch,
}

struct RunMeta {
    out_bytes: u64,
    extinct_chunks: usize,
    extinct_stored: usize,
    prefix_bytes: u64,
    tail_bytes: u64,
    tok_bytes: u64,
    fp_recoveries: usize,
}

fn run_fresh(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, RunMeta), &'static str> {
    let (out, st) = match arm {
        Arm::M3aLinComposed => {
            decode_fresh_padded_w4::<false, false>(padded, data_len, threads, chunk_bytes, RewindSize::R192K)?
        }
        Arm::M3a6aOnly => {
            decode_fresh_padded_w4::<true, false>(padded, data_len, threads, chunk_bytes, RewindSize::R192K)?
        }
        Arm::M3a6bOnly => {
            decode_fresh_padded_w4::<false, true>(padded, data_len, threads, chunk_bytes, RewindSize::R192K)?
        }
        Arm::M3a6ab => {
            decode_fresh_padded_w4::<true, true>(padded, data_len, threads, chunk_bytes, RewindSize::R192K)?
        }
    };
    Ok((
        out,
        RunMeta {
            out_bytes: st.out_bytes as u64,
            extinct_chunks: st.extinct_chunks,
            extinct_stored: st.extinct_by_stored,
            prefix_bytes: st.prefix_bytes as u64,
            tail_bytes: st.tail_bytes as u64,
            tok_bytes: st.tok_bytes as u64,
            fp_recoveries: st.fp_recoveries,
        },
    ))
}

fn run_stream_sink<W: Write>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    sink: W,
    pools: &mut Pools,
) -> Result<RunMeta, &'static str> {
    let st = match arm {
        Arm::M3aLinComposed => decode_stream_padded_w4::<false, false>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.base,
        )?,
        Arm::M3a6aOnly => decode_stream_padded_w4::<true, false>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.a6,
        )?,
        Arm::M3a6bOnly => decode_stream_padded_w4::<false, true>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.b6,
        )?,
        Arm::M3a6ab => decode_stream_padded_w4::<true, true>(
            padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.ab6,
        )?,
    };
    Ok(RunMeta {
        out_bytes: st.out_bytes,
        extinct_chunks: st.extinct_chunks,
        extinct_stored: st.extinct_by_stored,
        prefix_bytes: st.prefix_bytes,
        tail_bytes: st.tail_bytes,
        tok_bytes: st.tok_bytes,
        fp_recoveries: st.fp_recoveries,
    })
}

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn run_spectest(n_streams: usize) {
    let mut seed = 0x5EED_CAFE_9876_5432u64;
    let mut short_hist = 0usize;
    let mut checked = 0usize;
    for i in 0..n_streams {
        let len = match i % 5 {
            0 => (xorshift64(&mut seed) % 4096) as usize,
            1 => 32768 + (xorshift64(&mut seed) % 50000) as usize,
            2 => 65536 + (xorshift64(&mut seed) % 120000) as usize,
            3 => 1000 + (xorshift64(&mut seed) % 10000) as usize,
            _ => (xorshift64(&mut seed) % 20000) as usize,
        };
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
                        b'a' + ((j % 7) as u8)
                    }
                }
            };
            raw.push(b);
        }
        if raw.len() < 32768 {
            short_hist += 1;
        }
        let level = (i % 11) as u8;
        let gz = if i % 17 == 0 {
            // Multi-member stream: empty + tiny + main
            let mut m = Vec::new();
            for p in [b"".as_slice(), b"[\n".as_slice(), raw.as_slice()] {
                let d = miniz_oxide::deflate::compress_to_vec(p, level);
                m.extend_from_slice(&bitwriter::wrap_gzip(&d, p, &GzipOpts::default()));
            }
            m
        } else {
            let d = miniz_oxide::deflate::compress_to_vec(&raw, level);
            bitwriter::wrap_gzip(&d, &raw, &GzipOpts::default())
        };
        let want = if i % 17 == 0 {
            let mut w = b"[\n".to_vec();
            w.extend_from_slice(&raw);
            w
        } else {
            raw
        };
        let gz_pad = finder::pad_input(&gz);
        let chunk_bytes = 4096 + ((i % 4) * 16384);
        let t = [1usize, 2, 4][i % 3];
        let mut pools = Pools::default();
        for arm in ALL_ARMS {
            let (out, _) = run_fresh(arm, &gz_pad, gz.len(), t, chunk_bytes)
                .unwrap_or_else(|e| panic!("spectest {i} fresh {} t={t}: {e}", arm.name()));
            assert_eq!(out, want, "spectest {i} fresh {} mismatch", arm.name());
            checked += 1;

            let mut sout = Vec::with_capacity(want.len());
            run_stream_sink(arm, &gz_pad, gz.len(), t, chunk_bytes, t + 2, &mut sout, &mut pools)
                .unwrap_or_else(|e| panic!("spectest {i} stream {} t={t}: {e}", arm.name()));
            assert_eq!(sout, want, "spectest {i} stream {} mismatch", arm.name());
            checked += 1;
        }
    }
    println!(
        "SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_hist} checks={checked} failures=0"
    );
}

fn cmd_verify(args: &[String]) {
    println!("=== 1. Adversarial Suite (545 checks via upigz_integration_candidate) ===");
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_cnt, mut known_gap) = (0usize, 0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => {
                fail += 1;
                eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::Panic => {
                panic_cnt += 1;
                eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::KnownGap => {
                known_gap += 1;
                eprintln!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
        results.len(), pass, fail, panic_cnt, known_gap
    );
    if fail > 0 || panic_cnt > 0 || known_gap > 0 || results.len() != 545 {
        std::process::exit(1);
    }

    println!("\n=== 2. Spectest 1000 (stored/fixed/dynamic, <32K, overlaps, multi-member, 4 W4 arms x fresh/stream) ===");
    run_spectest(1000);

    let dir = args
        .first()
        .cloned()
        .or_else(|| env::var("UPIGZ_CORPORA").ok());
    if let Some(dir) = dir {
        println!("\n=== 3. Exact SHA-256 + CRC-32 + ISIZE across ALL 12 calibration & held-out corpora ===");
        let specs: [(&str, &str, usize, &str); 12] = [
            ("wd-64", "wd-64.json.gz", 1024 * 1024, "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3"),
            ("wd-256", "wd-256.json.gz", 1024 * 1024, "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868"),
            ("source-small", "source-small.tar.gz", 64 * 1024, "5427964489fc9e529aeda9cba123ecbb476805d86e0e3ff7e3fb1e5d8edd2a37"),
            ("source-32", "source-32.tar.gz", 1024 * 1024, "0cdb8cf36a022aa666b163f685eb68d482fcbee71125feb54bd57c5d4660a0df"),
            ("binary-32", "binary-32.tar.gz", 1024 * 1024, "39f344e8196dc3b4faf212f26831b1031c41efbfcabaa470145ab673aaf1f848"),
            ("heldout-wd-tail", "heldout-wd-tail.json.gz", 1024 * 1024, "46b2513374f03c779ed03598e46b04697d8a419b575a75728e2ca3c3799b2c67"),
            ("heldout-docs", "heldout-docs.tar.gz", 256 * 1024, "fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de"),
            ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 1024 * 1024, "05ee8d520b8ab63549ccadd0761d7f4b80c97946d01f9ea817b952a3e763cc59"),
            ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1024 * 1024, "1e958f678d6cdcd1ee780351bec3aaa9c89af962a994a4f02458b6270fbed885"),
            ("heldout-small-1m", "heldout-small-1m.tar.gz", 256 * 1024, "3d9ebfdafa184b17fc7c9070b45edf504e35926bc9e73c512869a5aa6285d51e"),
            ("heldout-multimember", "heldout-multimember.gz", 256 * 1024, "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617"),
            ("heldout-stored", "heldout-stored.gz", 256 * 1024, "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77"),
        ];
        // Note: fix heldout-docs sha256 typo check below? Let's verify exact string from MANIFEST.json in next step!
        let mut checks = 0usize;
        for (name, fname, chunk_bytes, want_sha) in specs {
            let path = format!("{dir}/{fname}");
            let raw = fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            let padded = finder::pad_input(&raw);
            let mut ab_info = String::new();
            for &t in &[1usize, 2, 4] {
                let cap = t + 2;
                let mut pools = Pools::default();
                for arm in ALL_ARMS {
                    let (out, meta) = run_fresh(arm, &padded, raw.len(), t, chunk_bytes)
                        .unwrap_or_else(|e| panic!("{name} fresh {} t={t}: {e}", arm.name()));
                    let got_sha = sha256_hex(&out);
                    assert_eq!(got_sha, want_sha, "{name} fresh {} t={t} sha mismatch", arm.name());
                    checks += 1;

                    let mut hs = HashSink::new();
                    let smeta = run_stream_sink(
                        arm, &padded, raw.len(), t, chunk_bytes, cap, &mut hs, &mut pools,
                    )
                    .unwrap_or_else(|e| panic!("{name} stream {} t={t}: {e}", arm.name()));
                    let (sbytes, ssha) = hs.finalize();
                    assert_eq!(sbytes, out.len() as u64, "{name} stream {} t={t} len mismatch", arm.name());
                    assert_eq!(ssha, want_sha, "{name} stream {} t={t} sha mismatch", arm.name());
                    checks += 1;

                    if t == 4 && arm == Arm::M3a6ab {
                        ab_info = format!(
                            "ext_ch={} (stored={}) tail={:.1}% fp={} tok_B/B={:.3}",
                            meta.extinct_chunks,
                            meta.extinct_stored,
                            100.0 * meta.tail_bytes as f64 / meta.out_bytes.max(1) as f64,
                            smeta.fp_recoveries,
                            meta.tok_bytes as f64 / meta.out_bytes.max(1) as f64,
                        );
                    }
                }
            }
            println!("  CORPUS_OK {name:20} cb={:4}K (24 checks) {ab_info}", chunk_bytes / 1024);
        }
        println!("CORPUS_SUMMARY checks={checks} status=PASS");
    }
}

fn cmd_bench(args: &[String]) {
    let dir = args
        .first()
        .cloned()
        .or_else(|| env::var("UPIGZ_CORPORA").ok())
        .expect("corpora dir");
    let rounds: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(11);
    let cb_override: Option<usize> = args.get(2).and_then(|s| s.parse().ok());
    let corpora = [
        ("wd-64", "wd-64.json.gz", 1024 * 1024),
        ("source-32", "source-32.tar.gz", 1024 * 1024),
        ("binary-32", "binary-32.tar.gz", 1024 * 1024),
        ("heldout-docs", "heldout-docs.tar.gz", 1024 * 1024),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz", 1024 * 1024),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz", 1024 * 1024),
        ("heldout-stored", "heldout-stored.gz", 1024 * 1024),
    ];
    println!("mode,corpus,chunk_bytes,threads,round,arm,dec_ms,drop_ms,tot_ms,out_bytes");
    let mut seed = 0xBADC_0FFE_EE12_3456u64;
    for (cname, fname, default_cb) in corpora {
        let cb = cb_override.unwrap_or(default_cb);
        let path = format!("{dir}/{fname}");
        let raw = fs::read(&path).expect("read corpus");
        let padded = finder::pad_input(&raw);
        for &t in &[1usize, 2, 4] {
            let cap = t + 2;
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let (out, meta) =
                        run_fresh(arm, &padded, raw.len(), t, cb).expect("fresh failed");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let td = Instant::now();
                    drop(out);
                    let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "fresh,{cname},{cb},{t},{round},{},{dec_ms:.4},{drop_ms:.4},{:.4},{}",
                        arm.name(),
                        dec_ms + drop_ms,
                        meta.out_bytes
                    );
                }
            }
            let mut pools = Pools::default();
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let mut sink = CountingSink(0);
                    let t0 = Instant::now();
                    run_stream_sink(arm, &padded, raw.len(), t, cb, cap, &mut sink, &mut pools)
                        .expect("stream failed");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "stream,{cname},{cb},{t},{round},{},{dec_ms:.4},0.0000,{dec_ms:.4},{}",
                        arm.name(),
                        sink.0
                    );
                }
            }
        }
    }
}

fn cmd_cg(args: &[String]) {
    let mode = &args[0]; // fresh | stream | none
    let arm_name = &args[1];
    let path = &args[2];
    let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
    let threads: usize = args[4].parse().expect("threads");
    let raw = fs::read(path).expect("read corpus");
    let padded = finder::pad_input(&raw);
    if mode == "none" {
        return;
    }
    let arm = Arm::parse(arm_name).expect("unknown arm");
    if mode == "fresh" {
        let (out, meta) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        assert_eq!(out.len() as u64, meta.out_bytes);
        println!(
            "cg fresh {arm_name} bytes={} ext_ch={} tail={}",
            meta.out_bytes, meta.extinct_chunks, meta.tail_bytes
        );
    } else if mode == "stream" {
        let mut pools = Pools::default();
        let mut sink = CountingSink(0);
        let meta = run_stream_sink(
            arm,
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            threads + 2,
            &mut sink,
            &mut pools,
        )
        .expect("stream");
        println!(
            "cg stream {arm_name} bytes={} ext_ch={} tail={}",
            sink.0, meta.extinct_chunks, meta.tail_bytes
        );
    } else {
        panic!("unknown mode {mode}");
    }
}

fn print_json(all: &[CensusStats]) {
    println!("[");
    for (idx, s) in all.iter().enumerate() {
        let out_f = s.total_out.max(1) as f64;
        let ch_f = s.chunks_kept.max(1) as f64;
        println!("  {{");
        println!("    \"corpus\": \"{}\",", s.corpus);
        println!("    \"chunk_bytes\": {},", s.chunk_bytes);
        println!("    \"total_out\": {},", s.total_out);
        println!("    \"chunks_kept\": {},", s.chunks_kept);
        println!("    \"rw192_tail_frac\": {:.6},", s.rw192_tail_bytes as f64 / out_f);
        println!("    \"rw192_extinct_chunk_frac\": {:.6},", s.rw192_extinct_chunks as f64 / ch_f);
        println!("    \"rws192_tail_frac\": {:.6},", s.rws192_tail_bytes as f64 / out_f);
        println!("    \"oracle_tail_frac\": {:.6}", s.oracle_tail_bytes as f64 / out_f);
        println!("  }}{}", if idx + 1 < all.len() { "," } else { "" });
    }
    println!("]");
}

fn cmd_census(args: &[String]) {
    let dir = args
        .first()
        .cloned()
        .or_else(|| env::var("UPIGZ_CORPORA").ok())
        .expect("corpora dir");
    let corpora = [
        ("wd-64", "wd-64.json.gz"),
        ("source-32", "source-32.tar.gz"),
        ("binary-32", "binary-32.tar.gz"),
        ("heldout-docs", "heldout-docs.tar.gz"),
        ("heldout-elf-l9", "heldout-elf-l9.tar.gz"),
        ("heldout-logs-l1", "heldout-logs-l1.tar.gz"),
        ("heldout-stored", "heldout-stored.gz"),
    ];
    let mut results = Vec::new();
    for (cname, fname) in corpora {
        let raw = fs::read(format!("{dir}/{fname}")).expect("read");
        for &cb in &[64 * 1024usize, 256 * 1024usize, 1024 * 1024usize] {
            results.push(run_census(cname, &raw, cb, 4).expect("census"));
        }
    }
    print_json(&results);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("census") => cmd_census(&args[2..]),
        Some("verify") => cmd_verify(&args[2..]),
        Some("spectest") => {
            let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            run_spectest(n);
        }
        Some("bench") => cmd_bench(&args[2..]),
        Some("cg") => cmd_cg(&args[2..]),
        _ => {
            eprintln!("usage: w4_hybrid_extinction_m3a <census|verify|spectest|bench|cg> ...");
            std::process::exit(2);
        }
    }
}
