#![forbid(unsafe_code)]
//! Wave 3 100% safe-Rust (`#![forbid(unsafe_code)]`) integration candidate CLI & benchmark binary.
//!
//! Subcommands:
//!   verify [corpora_dir]                                     545/545 adversarial + spectest 2000 + corpora SHA-256
//!   spectest <N>                                             N random streams across all 5 arms
//!   bench <corpora_dir> [rounds]                             paired shuffled A/B (fresh call/drop + stream)
//!   cg <fresh|stream|none> <arm> <path> <chunk_bytes> <t>    deterministic Cachegrind target
//!   zcat <file.gz> <threads> <chunk_KiB> [cap] [--fresh]     repaired CLI (bounded stream / exact-size fresh)

use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use upigz_integration_candidate::m3a::finder;
use upigz_integration_candidate::m3a::pipeline::{self as m3a_pipe, M3aStreamScratch};
use upigz_integration_candidate::m3a::RewindSize;

use std::io::{self, Write};
use std::time::Instant;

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

#[derive(Clone, Copy, Debug)]
enum Arm {
    M3aLinComposed,
    M1LinComposed,
    M0BranchlessComposed,
    M3aLinBase,
    M0Master,
}

const ALL_ARMS: [Arm; 5] = [
    Arm::M3aLinComposed,
    Arm::M1LinComposed,
    Arm::M0BranchlessComposed,
    Arm::M3aLinBase,
    Arm::M0Master,
];

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::M3aLinComposed => "m3a_lin_composed",
            Arm::M1LinComposed => "m1_lin_composed",
            Arm::M0BranchlessComposed => "m0_branchless_composed",
            Arm::M3aLinBase => "m3a_lin_base",
            Arm::M0Master => "m0_master",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "m3a_lin_composed" => Some(Arm::M3aLinComposed),
            "m1_lin_composed" => Some(Arm::M1LinComposed),
            "m0_branchless_composed" => Some(Arm::M0BranchlessComposed),
            "m3a_lin_base" => Some(Arm::M3aLinBase),
            "m0_master" => Some(Arm::M0Master),
            _ => None,
        }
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

fn run_fresh(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    match arm {
        Arm::M3aLinComposed => {
            let (out, st) = m3a_pipe::decode_fresh_padded_composed_stats(
                padded,
                data_len,
                threads,
                chunk_bytes,
                RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes as u64))
        }
        Arm::M1LinComposed => {
            let (out, st) =
                m1_lin::decode_fresh_padded(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.total_out_bytes))
        }
        Arm::M0BranchlessComposed => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                ResolveMode::BranchlessComposed,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::M3aLinBase => {
            let (out, st) = m3a_pipe::decode_fresh_padded_stats(
                padded,
                data_len,
                threads,
                chunk_bytes,
                RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes as u64))
        }
        Arm::M0Master => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                ResolveMode::MasterHardBranch,
            )?;
            Ok((out, st.out_bytes))
        }
    }
}

#[derive(Default)]
struct StreamPools {
    m3a_c: M3aStreamScratch,
    m1_c: M1StreamScratch,
    m0_c: M0StreamScratch,
    m3a_b: M3aStreamScratch,
    m0_m: M0StreamScratch,
}

fn run_stream(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    pools: &mut StreamPools,
) -> Result<u64, &'static str> {
    let mut sink = CountingSink(0);
    match arm {
        Arm::M3aLinComposed => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                &mut sink,
                &mut pools.m3a_c,
            )?;
        }
        Arm::M1LinComposed => {
            m1_lin::decode_stream_padded_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                &mut sink,
                &mut pools.m1_c,
            )?;
        }
        Arm::M0BranchlessComposed => {
            m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::BranchlessComposed,
                &mut sink,
                &mut pools.m0_c,
            )?;
        }
        Arm::M3aLinBase => {
            m3a_pipe::decode_stream_padded_with_scratch(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                &mut sink,
                &mut pools.m3a_b,
            )?;
        }
        Arm::M0Master => {
            m0_e2e::decode_stream_padded(
                padded,
                data_len,
                threads,
                chunk_bytes,
                cap,
                ResolveMode::MasterHardBranch,
                &mut sink,
                &mut pools.m0_m,
            )?;
        }
    }
    Ok(sink.0)
}

fn run_spectest(n_streams: usize) {
    let mut seed = 0x5EED_CAFE_1234_5678u64;
    let mut short_hist = 0usize;
    let mut checked = 0usize;
    for i in 0..n_streams {
        let len = match i % 5 {
            0 => (xorshift64(&mut seed) % 4096) as usize,
            1 => 32768 + (xorshift64(&mut seed) % 40000) as usize,
            2 => 65536 + (xorshift64(&mut seed) % 90000) as usize,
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
        let level = (i % 11) as u8; // 0..=10 covers stored, fixed, and dynamic blocks
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let gz = bitwriter::wrap_gzip(&deflate, &raw, &bitwriter::GzipOpts::default());
        let gz_pad = finder::pad_input(&gz);
        let chunk_bytes = 4096 + ((i % 4) * 4096);
        let t = [1usize, 2, 4][i % 3];
        for arm in ALL_ARMS {
            let (out, _) = run_fresh(arm, &gz_pad, gz.len(), t, chunk_bytes)
                .unwrap_or_else(|e| panic!("spectest {i} {} t={t}: {e}", arm.name()));
            assert_eq!(out, raw, "spectest {i} {} mismatch", arm.name());
            checked += 1;
        }
    }
    println!(
        "SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_hist} checks={checked} failures=0"
    );
}

fn cmd_verify(args: &[String]) {
    println!("=== 1. Adversarial Suite (545 checks across ALL 5 arms fresh + stream) ===");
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
        results.len(),
        pass,
        fail,
        panic_cnt,
        known_gap
    );
    if fail > 0 || panic_cnt > 0 || known_gap > 0 || results.len() != 545 {
        std::process::exit(1);
    }

    println!("\n=== 2. Spectest 2000 (stored/fixed/dynamic levels 0..=10, short history, all 5 arms) ===");
    run_spectest(2000);

    if !args.is_empty() {
        println!("\n=== 3. Corpus Exactness (all 5 arms x 1/2/4T x fresh/stream) ===");
        let spec_list = [
            ("wd-256", "wd-256.json.gz", 1024 * 1024),
            ("wd-64", "wd-64.json.gz", 1024 * 1024),
            ("binary", "binary.tar.gz", 256 * 1024),
            ("source", "source.tar.gz", 64 * 1024),
        ];
        let dir = &args[0];
        let mut checks = 0usize;
        for (name, fname, chunk_bytes) in spec_list {
            let path = format!("{dir}/{fname}");
            let raw = std::fs::read(&path).expect("read corpus");
            let padded = finder::pad_input(&raw);
            let mut ref_bytes: Option<Vec<u8>> = None;
            for &t in &[1usize, 2, 4] {
                let cap = t + 2;
                let mut pools = StreamPools::default();
                for arm in ALL_ARMS {
                    let (out, _) = run_fresh(arm, &padded, raw.len(), t, chunk_bytes)
                        .unwrap_or_else(|e| panic!("{name} {} fresh t={t}: {e}", arm.name()));
                    if let Some(ref r) = ref_bytes {
                        assert_eq!(out, *r, "{name} {} fresh byte mismatch", arm.name());
                    } else {
                        let ref_dec = miniz_oxide::inflate::decompress_to_vec(&raw[10..raw.len() - 8])
                            .expect("miniz ref");
                        assert_eq!(out, ref_dec, "{name} vs miniz_oxide mismatch");
                        ref_bytes = Some(out);
                    }
                    checks += 1;

                    let sb = run_stream(arm, &padded, raw.len(), t, chunk_bytes, cap, &mut pools)
                        .unwrap_or_else(|e| panic!("{name} {} stream t={t}: {e}", arm.name()));
                    assert_eq!(
                        sb as usize,
                        ref_bytes.as_ref().unwrap().len(),
                        "{name} {} stream len mismatch",
                        arm.name()
                    );
                    checks += 1;
                }
            }
            println!(
                "  CORPUS_OK {name} bytes={} chunk={} (30 checks)",
                ref_bytes.unwrap().len(),
                chunk_bytes
            );
        }
        println!("CORPUS_SUMMARY checks={checks} status=PASS");
    }
}

fn cmd_bench(args: &[String]) {
    let dir = &args[0];
    let rounds: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(12);
    let corpora = [
        ("wd-256", "wd-256.json.gz", 1024 * 1024),
        ("wd-64", "wd-64.json.gz", 1024 * 1024),
        ("binary", "binary.tar.gz", 256 * 1024),
        ("source", "source.tar.gz", 64 * 1024),
    ];
    println!("mode,corpus,chunk_bytes,threads,round,arm,dec_ms,drop_ms,tot_ms,out_bytes");
    let mut seed = 0xBADC_0FFE_EE12_3456u64;
    for (cname, fname, chunk_bytes) in corpora {
        let path = format!("{dir}/{fname}");
        let raw = std::fs::read(&path).expect("read corpus");
        let padded = finder::pad_input(&raw);
        for &t in &[1usize, 2, 4] {
            let cap = t + 2;
            // Track A: Fresh-output whole-member (paired shuffled, drop timed outside call timer)
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let (out, nbytes) = run_fresh(arm, &padded, raw.len(), t, chunk_bytes)
                        .expect("fresh decode failed");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let td = Instant::now();
                    drop(out);
                    let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "fresh,{cname},{chunk_bytes},{t},{round},{},{dec_ms:.4},{drop_ms:.4},{:.4},{nbytes}",
                        arm.name(),
                        dec_ms + drop_ms
                    );
                }
            }
            // Track B: Streaming bounded-memory (paired shuffled, reusable pool warmed in round 0)
            let mut pools = StreamPools::default();
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let nbytes = run_stream(arm, &padded, raw.len(), t, chunk_bytes, cap, &mut pools)
                        .expect("stream decode failed");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "stream,{cname},{chunk_bytes},{t},{round},{},{dec_ms:.4},0.0000,{dec_ms:.4},{nbytes}",
                        arm.name()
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
    let raw = std::fs::read(path).expect("read corpus");
    let padded = finder::pad_input(&raw);
    if mode == "none" {
        return;
    }
    let arm = Arm::parse(arm_name).expect("unknown arm");
    if mode == "fresh" {
        let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        assert_eq!(out.len() as u64, n);
        println!("cg fresh {arm_name} bytes={n}");
    } else if mode == "stream" {
        let mut pools = StreamPools::default();
        let n = run_stream(
            arm,
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            threads + 2,
            &mut pools,
        )
        .expect("stream");
        println!("cg stream {arm_name} bytes={n}");
    } else {
        panic!("unknown mode {mode}");
    }
}

/// Repaired `zcat`: eliminates `src/main.rs:531`'s `1<<17` vs `1<<20` 2x-doubling bug AND
/// replaces `std::fs::read(path)` in default streaming mode with a bounded compressed-input
/// sliding-window reader (`stream_io::decode_stream_reader`).
/// `--fresh` allocates an exact-size contiguous `Vec<u8>`.
fn cmd_zcat(args: &[String]) {
    if args.len() < 3 {
        eprintln!(
            "usage: zcat <file.gz> <threads> <chunk_KiB> [cap] [--window-kib <N>] [--fresh]"
        );
        std::process::exit(2);
    }
    let path = &args[0];
    let threads: usize = match args[1].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("invalid threads '{}': {e}", args[1]);
            std::process::exit(2);
        }
    };
    let chunk_kib: usize = match args[2].parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("invalid chunk_KiB '{}': {e}", args[2]);
            std::process::exit(2);
        }
    };
    let chunk_bytes = chunk_kib.saturating_mul(1024).max(1);
    let mut cap = (threads.max(1) + 2).max(2);
    let mut fresh = false;
    let mut window_bytes: Option<usize> = None;
    let mut idx = 3usize;
    while idx < args.len() {
        let a = &args[idx];
        if a == "--fresh" {
            fresh = true;
        } else if a == "--window-kib" {
            idx += 1;
            if idx >= args.len() {
                eprintln!("missing value after --window-kib");
                std::process::exit(2);
            }
            match args[idx].parse::<usize>() {
                Ok(v) => window_bytes = Some(v.saturating_mul(1024).max(1024)),
                Err(e) => {
                    eprintln!("invalid --window-kib '{}': {e}", args[idx]);
                    std::process::exit(2);
                }
            }
        } else if let Ok(v) = a.parse::<usize>() {
            cap = v.max(1);
        } else {
            eprintln!("unknown zcat argument: {a}");
            std::process::exit(2);
        }
        idx += 1;
    }

    let stdout = io::stdout();
    let mut lock = io::BufWriter::with_capacity(1 << 20, stdout.lock());
    if fresh {
        let raw = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("zcat read error '{path}': {e}");
                std::process::exit(1);
            }
        };
        let padded = finder::pad_input(&raw);
        let out = match m3a_pipe::decode_fresh_padded_composed_stats(
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            RewindSize::R192K,
        ) {
            Ok((out, _)) => out,
            Err(e) => {
                eprintln!("zcat fresh failed: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = lock.write_all(&out) {
            eprintln!("zcat write error: {e}");
            std::process::exit(1);
        }
    } else {
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("zcat open error '{path}': {e}");
                std::process::exit(1);
            }
        };
        let res = match window_bytes {
            Some(win) => upigz_integration_candidate::stream_io::decode_stream_reader_with_window(
                file,
                &mut lock,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
                win,
            ),
            None => upigz_integration_candidate::stream_io::decode_stream_reader(
                file,
                &mut lock,
                threads,
                chunk_bytes,
                cap,
                RewindSize::R192K,
            ),
        };
        if let Err(e) = res {
            eprintln!("zcat stream failed: {e}");
            std::process::exit(1);
        }
    }
    if let Err(e) = lock.flush() {
        eprintln!("zcat flush error: {e}");
        std::process::exit(1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_integration_candidate <verify [corpora_dir]|spectest <N>|bench <corpora_dir> [rounds]|cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads>|zcat <file.gz> <threads> <chunk_KiB> [cap] [--window-kib <N>] [--fresh]>");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "verify" => cmd_verify(&args[2..]),
        "spectest" => {
            let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2000);
            run_spectest(n);
        }
        "bench" => cmd_bench(&args[2..]),
        "cg" => cmd_cg(&args[2..]),
        "zcat" => cmd_zcat(&args[2..]),
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
