#![forbid(unsafe_code)]
//! Wave 4 Asymmetric `Split-Direct` Hybrid verification, benchmark, ablation & Cachegrind CLI.
//!
//! Subcommands:
//!   verify <corpora_dir>
//!   spectest <N>
//!   bench <corpora_dir> [rounds]
//!   sweep <corpora_dir> [rounds]
//!   cg <fresh|stream|none> <arm> <path> [chunk_bytes] [f_pct]

use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{wrap_gzip, GzipOpts};
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::pipeline::{self as m3a_pipe, M3aStreamScratch};
use upigz_integration_candidate::m3a::RewindSize;
use w4_asymmetric_split::sha256::{sha256_hex, Sha256};
use w4_asymmetric_split::split_direct::{
    decode_direct_1t_fresh_padded, decode_direct_1t_stream_padded, decode_fresh_padded_with_stats,
    decode_stream_padded_with_scratch, ExecMode, SplitConfig, SplitStreamScratch, F_DEFAULT,
};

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

struct HashSink {
    hasher: Sha256,
    len: u64,
}
impl HashSink {
    fn new() -> Self {
        Self {
            hasher: Sha256::new(),
            len: 0,
        }
    }
}
impl Write for HashSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.hasher.update(buf);
        self.len += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Deterministic Xorshift64 PRNG (zero external crate deps).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn shuffle<T>(&mut self, s: &mut [T]) {
        for i in (1..s.len()).rev() {
            let j = (self.next() as usize) % (i + 1);
            s.swap(i, j);
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Arm {
    DirectU8_1T,
    SplitDirect2T,
    SplitDirect2TBarrier,
    M3aLinComposed2T,
    M1LinComposed2T,
    M0BranchlessComposed2T,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::DirectU8_1T => "direct_u8_1t",
            Arm::SplitDirect2T => "split_direct_2t",
            Arm::SplitDirect2TBarrier => "split_direct_2t_barrier",
            Arm::M3aLinComposed2T => "m3a_lin_composed_2t",
            Arm::M1LinComposed2T => "m1_lin_composed_2t",
            Arm::M0BranchlessComposed2T => "m0_branchless_composed_2t",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "direct_u8_1t" => Some(Arm::DirectU8_1T),
            "split_direct_2t" => Some(Arm::SplitDirect2T),
            "split_direct_2t_barrier" => Some(Arm::SplitDirect2TBarrier),
            "m3a_lin_composed_2t" => Some(Arm::M3aLinComposed2T),
            "m1_lin_composed_2t" => Some(Arm::M1LinComposed2T),
            "m0_branchless_composed_2t" => Some(Arm::M0BranchlessComposed2T),
            _ => None,
        }
    }
}

struct BenchScratch {
    sd: SplitStreamScratch,
    m3a: M3aStreamScratch,
    m1: M1StreamScratch,
    m0: M0StreamScratch,
}
impl BenchScratch {
    fn new() -> Self {
        Self {
            sd: SplitStreamScratch::new(),
            m3a: M3aStreamScratch::default(),
            m1: M1StreamScratch::default(),
            m0: M0StreamScratch::default(),
        }
    }
}

fn run_fresh(arm: Arm, padded: &[u8], data_len: usize, chunk_bytes: usize, f_frac: f64) -> Vec<u8> {
    match arm {
        Arm::DirectU8_1T => decode_direct_1t_fresh_padded(padded, data_len).unwrap().0,
        Arm::SplitDirect2T => {
            let cfg = SplitConfig {
                split_frac: f_frac,
                exec_mode: ExecMode::Pipelined,
                ..SplitConfig::default()
            };
            decode_fresh_padded_with_stats(padded, data_len, &cfg).unwrap().0
        }
        Arm::SplitDirect2TBarrier => {
            let cfg = SplitConfig {
                split_frac: f_frac,
                exec_mode: ExecMode::Barrier,
                ..SplitConfig::default()
            };
            decode_fresh_padded_with_stats(padded, data_len, &cfg).unwrap().0
        }
        Arm::M3aLinComposed2T => m3a_pipe::decode_fresh_padded_composed_stats(
            padded,
            data_len,
            2,
            chunk_bytes,
            RewindSize::R192K,
        )
        .unwrap()
        .0,
        Arm::M1LinComposed2T => m1_lin::decode_fresh_padded(padded, data_len, 2, chunk_bytes)
            .unwrap()
            .0,
        Arm::M0BranchlessComposed2T => m0_e2e::decode_fresh_padded(
            padded,
            data_len,
            2,
            chunk_bytes,
            ResolveMode::BranchlessComposed,
        )
        .unwrap()
        .0,
    }
}

fn run_stream<W: Write>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    chunk_bytes: usize,
    f_frac: f64,
    writer: &mut W,
    sc: &mut BenchScratch,
) {
    match arm {
        Arm::DirectU8_1T => {
            decode_direct_1t_stream_padded(padded, data_len, writer, &mut sc.sd).unwrap();
        }
        Arm::SplitDirect2T => {
            let cfg = SplitConfig {
                split_frac: f_frac,
                exec_mode: ExecMode::Pipelined,
                ..SplitConfig::default()
            };
            decode_stream_padded_with_scratch(padded, data_len, &cfg, writer, &mut sc.sd).unwrap();
        }
        Arm::SplitDirect2TBarrier => {
            let cfg = SplitConfig {
                split_frac: f_frac,
                exec_mode: ExecMode::Barrier,
                ..SplitConfig::default()
            };
            decode_stream_padded_with_scratch(padded, data_len, &cfg, writer, &mut sc.sd).unwrap();
        }
        Arm::M3aLinComposed2T => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                RewindSize::R192K,
                writer,
                &mut sc.m3a,
            )
            .unwrap();
        }
        Arm::M1LinComposed2T => {
            m1_lin::decode_stream_padded_with_scratch(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                writer,
                &mut sc.m1,
            )
            .unwrap();
        }
        Arm::M0BranchlessComposed2T => {
            m0_e2e::decode_stream_padded(
                padded,
                data_len,
                2,
                chunk_bytes,
                4,
                ResolveMode::BranchlessComposed,
                writer,
                &mut sc.m0,
            )
            .unwrap();
        }
    }
}

fn run_spectest(n_streams: usize) {
    let mut rng = Rng(0x2026_1226_CAFE_0001);
    let mut short_lt32k = 0usize;
    let mut checks = 0usize;
    let mut failures = 0usize;
    let mut sc = SplitStreamScratch::new();

    for i in 0..n_streams {
        let len = if i % 5 < 3 {
            short_lt32k += 1;
            (rng.next() as usize) % 32000
        } else {
            32768 + ((rng.next() as usize) % 131072)
        };
        let kind = i % 4;
        let mut raw = Vec::with_capacity(len);
        match kind {
            0 => {
                // High-entropy (stored/dynamic mix)
                for _ in 0..len {
                    raw.push((rng.next() & 0xFF) as u8);
                }
            }
            1 => {
                // Repetitive short-dist overlaps
                let pat_len = 1 + (rng.next() as usize % 12);
                let pat: Vec<u8> = (0..pat_len).map(|_| b'a' + (rng.next() % 26) as u8).collect();
                while raw.len() < len {
                    raw.push(pat[raw.len() % pat_len]);
                }
            }
            2 => {
                // Mixed structured text
                while raw.len() < len {
                    let s = b"{\"id\":123,\"ok\":true,\"val\":\"abcdef\"}\n";
                    let take = s.len().min(len - raw.len());
                    raw.extend_from_slice(&s[..take]);
                }
            }
            _ => {
                // Multi-symbol random runs
                while raw.len() < len {
                    let b = (rng.next() & 0xFF) as u8;
                    let r = 1 + (rng.next() as usize % 64);
                    for _ in 0..r.min(len - raw.len()) {
                        raw.push(b);
                    }
                }
            }
        }
        let level = (i % 11) as u8; // 0..=10 (stored, fixed, dynamic)
        let d = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let opts = GzipOpts {
            fhcrc: i % 3 == 0,
            fname: if i % 5 == 0 { Some(b"spec.bin") } else { None },
            ..GzipOpts::default()
        };
        let gz = wrap_gzip(&d, &raw, &opts);
        let padded = pad_input(&gz);

        // Test 1T direct, 2T Split-Direct (Pipelined + Barrier, forced split for coverage)
        let (a, _) = decode_direct_1t_fresh_padded(&padded, gz.len()).unwrap();
        let mut s_a = Vec::new();
        decode_direct_1t_stream_padded(&padded, gz.len(), &mut s_a, &mut sc).unwrap();
        let cfg_p = SplitConfig {
            force_split: i % 2 == 0,
            exec_mode: ExecMode::Pipelined,
            ..SplitConfig::default()
        };
        let (b, _) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg_p).unwrap();
        let mut s_b = Vec::new();
        decode_stream_padded_with_scratch(&padded, gz.len(), &cfg_p, &mut s_b, &mut sc).unwrap();
        let cfg_bar = SplitConfig {
            force_split: i % 2 == 0,
            exec_mode: ExecMode::Barrier,
            ..SplitConfig::default()
        };
        let (c, _) = decode_fresh_padded_with_stats(&padded, gz.len(), &cfg_bar).unwrap();
        for out in [&a, &s_a, &b, &s_b, &c] {
            checks += 1;
            if out != &raw {
                failures += 1;
                eprintln!("SPECTEST FAIL i={i} len={len} level={level} kind={kind}");
            }
        }
    }
    println!("SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_lt32k} checks={checks} failures={failures}");
    assert_eq!(failures, 0);
}

const CORPORA: [(&str, &str, &str, usize, usize); 12] = [
    ("wd-64", "wd-64.json.gz", "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3", 67098931, 1048576),
    ("wd-256", "wd-256.json.gz", "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868", 268385295, 1048576),
    ("source-small", "source-small.tar.gz", "5427964489fc9e529aeda9cba123ecbb476805d86e0e3ff7e3fb1e5d8edd2a37", 849920, 65536),
    ("source-32", "source-32.tar.gz", "0cdb8cf36a022aa666b163f685eb68d482fcbee71125feb54bd57c5d4660a0df", 35891200, 65536),
    ("binary-32", "binary-32.tar.gz", "39f344e8196dc3b4faf212f26831b1031c41efbfcabaa470145ab673aaf1f848", 33730560, 262144),
    ("heldout-wd-tail", "heldout-wd-tail.json.gz", "46b2513374f03c779ed03598e46b04697d8a419b575a75728e2ca3c3799b2c67", 67088724, 1048576),
    ("heldout-docs", "heldout-docs.tar.gz", "fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de", 33720320, 262144),
    ("heldout-elf-l9", "heldout-elf-l9.tar.gz", "05ee8d520b8ab63549ccadd0761d7f4b80c97946d01f9ea817b952a3e763cc59", 25538560, 262144),
    ("heldout-logs-l1", "heldout-logs-l1.tar.gz", "1e958f678d6cdcd1ee780351bec3aaa9c89af962a994a4f02458b6270fbed885", 33554432, 262144),
    ("heldout-small-1m", "heldout-small-1m.tar.gz", "3d9ebfdafa184b17fc7c9070b45edf504e35926bc9e73c512869a5aa6285d51e", 1048576, 65536),
    ("heldout-multimember", "heldout-multimember.gz", "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617", 2097154, 65536),
    ("heldout-stored", "heldout-stored.gz", "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77", 4194304, 262144),
];

fn run_verify(dir: &str) {
    // 1. Adversarial 545/545
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_cnt, mut gap) = (0, 0, 0, 0);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => fail += 1,
            adversarial_suite::Outcome::Panic => panic_cnt += 1,
            adversarial_suite::Outcome::KnownGap => gap += 1,
        }
    }
    println!("ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}", results.len(), pass, fail, panic_cnt, gap);
    assert_eq!((fail, panic_cnt, gap), (0, 0, 0));

    // 2. Spectest 600
    run_spectest(600);

    // 3. All 12 calibration + held-out corpora (1T/2T × fresh/stream + exact SHA-256)
    let mut checks = 0usize;
    let mut sc = SplitStreamScratch::new();
    let cfg_p = SplitConfig::default();
    let cfg_b = SplitConfig {
        exec_mode: ExecMode::Barrier,
        ..SplitConfig::default()
    };

    for (name, file, want_sha, want_len, _) in CORPORA {
        let path = format!("{dir}/{file}");
        let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let padded = pad_input(&raw);

        // Correct expected SHA-256 for heldout-multimember & heldout-stored (manifest raw_sha256):
        let exp_sha = match name {
            "heldout-multimember" => "c8e0ee0362b209efddc842e553434fc2d64ee51b77525e46d44f8461fb21b617",
            "heldout-stored" => "84905207df40dfdf63d542f62e51744c911193dc514574dc35b980d0b19c7e77",
            _ => want_sha,
        };

        let (out1, _) = decode_direct_1t_fresh_padded(&padded, raw.len()).unwrap();
        assert_eq!(out1.len(), want_len, "{name} 1T fresh len");
        assert_eq!(sha256_hex(&out1), exp_sha, "{name} 1T fresh sha256");
        checks += 1;

        let mut hs1 = HashSink::new();
        decode_direct_1t_stream_padded(&padded, raw.len(), &mut hs1, &mut sc).unwrap();
        assert_eq!(hs1.len as usize, want_len, "{name} 1T stream len");
        assert_eq!(hs1.hasher.finalize_hex(), exp_sha, "{name} 1T stream sha256");
        checks += 1;

        let (out2, st2) = decode_fresh_padded_with_stats(&padded, raw.len(), &cfg_p).unwrap();
        assert_eq!(out2.len(), want_len, "{name} 2T fresh len");
        assert_eq!(sha256_hex(&out2), exp_sha, "{name} 2T fresh sha256");
        checks += 1;

        let mut hs2 = HashSink::new();
        let ss2 = decode_stream_padded_with_scratch(&padded, raw.len(), &cfg_p, &mut hs2, &mut sc).unwrap();
        assert_eq!(hs2.len as usize, want_len, "{name} 2T stream len");
        assert_eq!(hs2.hasher.finalize_hex(), exp_sha, "{name} 2T stream sha256");
        checks += 1;

        let (out2b, _) = decode_fresh_padded_with_stats(&padded, raw.len(), &cfg_b).unwrap();
        assert_eq!(out2b.len(), want_len, "{name} 2T barrier fresh len");
        assert_eq!(sha256_hex(&out2b), exp_sha, "{name} 2T barrier fresh sha256");
        checks += 1;

        println!(
            "CORPUS_OK {name:20} raw={want_len:10} fresh_splits={}/{} fp_ret={} fp_fb={} c1_fb={} tok_BB={:.3} | stream_splits={}/{} fp_ret={} fp_fb={} c1_fb={}",
            st2.split_hits, st2.super_chunks, st2.fp_retries, st2.fp_fallbacks, st2.c1_fallbacks,
            st2.tok_bytes as f64 / want_len as f64,
            ss2.split_hits, ss2.super_chunks, ss2.fp_retries, ss2.fp_fallbacks, ss2.c1_fallbacks,
        );
    }
    println!("CORPUS_SUMMARY checks={checks} status=PASS");
}

fn run_bench(dir: &str, rounds: usize) {
    let bench_corpora = [
        "wd-64", "source-32", "binary-32", "wd-256",
        "heldout-wd-tail", "heldout-docs", "heldout-elf-l9", "heldout-logs-l1",
    ];
    let arms = [
        Arm::DirectU8_1T,
        Arm::SplitDirect2T,
        Arm::SplitDirect2TBarrier,
        Arm::M3aLinComposed2T,
        Arm::M1LinComposed2T,
        Arm::M0BranchlessComposed2T,
    ];
    let mut rng = Rng(0xABCD_1234_5678_9EF0);
    let mut sc = BenchScratch::new();
    println!("mode,corpus,arm,round,wall_ms,gbs,raw_bytes");

    for cname in bench_corpora {
        let &(_, file, _, raw_bytes, cb) = CORPORA.iter().find(|c| c.0 == cname).unwrap();
        let raw = std::fs::read(format!("{dir}/{file}")).unwrap();
        let padded = pad_input(&raw);

        for mode in ["stream", "fresh"] {
            for r in 0..=rounds {
                let mut order = arms;
                rng.shuffle(&mut order);
                for arm in order {
                    let t0 = Instant::now();
                    if mode == "stream" {
                        let mut sink = CountingSink(0);
                        run_stream(arm, &padded, raw.len(), cb, F_DEFAULT, &mut sink, &mut sc);
                        assert_eq!(sink.0 as usize, raw_bytes);
                        let ms = t0.elapsed().as_secs_f64() * 1e3;
                        let gbs = (raw_bytes as f64 / 1e9) / (ms / 1e3);
                        println!("{mode},{cname},{},{r},{ms:.4},{gbs:.4},{raw_bytes}", arm.name());
                    } else {
                        let out = run_fresh(arm, &padded, raw.len(), cb, F_DEFAULT);
                        let ms = t0.elapsed().as_secs_f64() * 1e3;
                        assert_eq!(out.len(), raw_bytes);
                        drop(out);
                        let gbs = (raw_bytes as f64 / 1e9) / (ms / 1e3);
                        println!("{mode},{cname},{},{r},{ms:.4},{gbs:.4},{raw_bytes}", arm.name());
                    }
                }
            }
        }
    }
}

fn run_sweep(dir: &str, rounds: usize) {
    let sweep_corpora = ["wd-64", "source-32", "binary-32"];
    let fracs = [0.45f64, 0.50, 0.54, 0.57, 0.60, 0.64, 0.68];
    let mut sc = BenchScratch::new();
    println!("corpus,f,round,wall_ms,gbs");
    for cname in sweep_corpora {
        let &(_, file, _, raw_bytes, cb) = CORPORA.iter().find(|c| c.0 == cname).unwrap();
        let raw = std::fs::read(format!("{dir}/{file}")).unwrap();
        let padded = pad_input(&raw);
        for r in 0..=rounds {
            for &f in &fracs {
                let t0 = Instant::now();
                let mut sink = CountingSink(0);
                run_stream(Arm::SplitDirect2T, &padded, raw.len(), cb, f, &mut sink, &mut sc);
                let ms = t0.elapsed().as_secs_f64() * 1e3;
                assert_eq!(sink.0 as usize, raw_bytes);
                let gbs = (raw_bytes as f64 / 1e9) / (ms / 1e3);
                println!("{cname},{f:.2},{r},{ms:.4},{gbs:.4}");
            }
        }
    }
}

fn run_cg(mode: &str, arm_s: &str, path: &str, chunk_bytes: usize, f_pct: usize) {
    let raw = std::fs::read(path).expect("read");
    let padded = pad_input(&raw);
    if mode == "none" {
        std::hint::black_box(padded.len());
        return;
    }
    let arm = Arm::parse(arm_s).expect("unknown arm");
    let f = f_pct as f64 / 100.0;
    if mode == "fresh" {
        let out = run_fresh(arm, &padded, raw.len(), chunk_bytes, f);
        std::hint::black_box(out.len());
    } else if mode == "stream" {
        let mut sc = BenchScratch::new();
        let mut sink = CountingSink(0);
        run_stream(arm, &padded, raw.len(), chunk_bytes, f, &mut sink, &mut sc);
        std::hint::black_box(sink.0);
    } else {
        panic!("unknown mode {mode}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w4_asymmetric_split <verify|spectest|bench|sweep|cg> ...");
        std::process::exit(1);
    }
    match args[1].as_str() {
        "verify" => run_verify(args.get(2).map(|s| s.as_str()).unwrap_or(".")),
        "spectest" => {
            let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(600);
            run_spectest(n);
        }
        "bench" => {
            let dir = args.get(2).map(|s| s.as_str()).unwrap_or(".");
            let rounds: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(9);
            run_bench(dir, rounds);
        }
        "sweep" => {
            let dir = args.get(2).map(|s| s.as_str()).unwrap_or(".");
            let rounds: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5);
            run_sweep(dir, rounds);
        }
        "cg" => {
            let mode = &args[2];
            let arm = &args[3];
            let path = &args[4];
            let cb: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(262144);
            let fp: usize = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(57);
            run_cg(mode, arm, path, cb, fp);
        }
        _ => panic!("unknown subcommand"),
    }
}
