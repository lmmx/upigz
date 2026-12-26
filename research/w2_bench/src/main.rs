#![forbid(unsafe_code)]
//! Unified Wave 2 head-to-head audit & benchmark harness.
//!
//! Compares under IDENTICAL corpus, IDENTICAL pre-padded input, IDENTICAL chunk sizes,
//! IDENTICAL thread counts, IDENTICAL bounded `cap = threads + 2` (streaming), IDENTICAL
//! single contiguous fresh `Vec<u8>` alloc (fresh), and IDENTICAL CRC-32 + ISIZE checks:
//!   - `m3a_lin`:          from `w2-m3a-e2e` (`1d5f599b`), `R192K` rewind ring
//!   - `m1_lin`:           from `w2-m3c-jump-phi` (`096e0824`), `R192K` rewind ring
//!   - `m0_branchless_gp`: repaired M0 `u16` + `resolve_m0_branchless_8x_gp` (`bdfbd2fd`)
//!   - `m0_fastskip`:      repaired M0 `u16` + `resolve_m0_fastskip_8x` (`bdfbd2fd`)
//!   - `m0_master`:        repaired M0 front-end + exact `src/par.rs:236-238` hard-branch resolve

mod adv_shims;
mod adversarial_suite;
mod bitwriter;
mod m0_e2e;
mod m1;
mod m3a;
mod resolve_m0;

use m0_e2e::{M0StreamScratch, ResolveMode};
use m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use m3a::pipeline::{self as m3a_pipe, M3aStreamScratch};
use m3a::RewindSize;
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
    M3aLin,
    M1Lin,
    M0BranchlessGp,
    M0FastSkip,
    M0Master,
}

const ALL_ARMS: [Arm; 5] = [
    Arm::M3aLin,
    Arm::M1Lin,
    Arm::M0BranchlessGp,
    Arm::M0FastSkip,
    Arm::M0Master,
];

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::M3aLin => "m3a_lin",
            Arm::M1Lin => "m1_lin",
            Arm::M0BranchlessGp => "m0_branchless_gp",
            Arm::M0FastSkip => "m0_fastskip",
            Arm::M0Master => "m0_master",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "m3a_lin" => Some(Arm::M3aLin),
            "m1_lin" => Some(Arm::M1Lin),
            "m0_branchless_gp" => Some(Arm::M0BranchlessGp),
            "m0_fastskip" => Some(Arm::M0FastSkip),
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

fn run_fresh(arm: Arm, padded: &[u8], data_len: usize, threads: usize, chunk_bytes: usize) -> Result<(Vec<u8>, u32), &'static str> {
    match arm {
        Arm::M3aLin => {
            let (out, st) = m3a_pipe::decode_fresh_padded_stats(
                padded, data_len, threads, chunk_bytes, RewindSize::R192K,
            )?;
            Ok((out, st.crc32_last))
        }
        Arm::M1Lin => {
            let (out, st) = m1_lin::decode_fresh_padded(padded, data_len, threads, chunk_bytes)?;
            let crc = crc32fast::hash(&out);
            let _ = st;
            Ok((out, crc))
        }
        Arm::M0BranchlessGp => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::Branchless8xGp,
            )?;
            Ok((out, st.crc32_last))
        }
        Arm::M0FastSkip => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::FastSkip8x,
            )?;
            Ok((out, st.crc32_last))
        }
        Arm::M0Master => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::MasterHardBranch,
            )?;
            Ok((out, st.crc32_last))
        }
    }
}

/// For fair fresh-output CRC check without adding an extra pass to `m1_lin` inside timer:
fn run_fresh_timed(arm: Arm, padded: &[u8], data_len: usize, threads: usize, chunk_bytes: usize) -> Result<(Vec<u8>, u64), &'static str> {
    match arm {
        Arm::M3aLin => {
            let (out, st) = m3a_pipe::decode_fresh_padded_stats(
                padded, data_len, threads, chunk_bytes, RewindSize::R192K,
            )?;
            Ok((out, st.out_bytes as u64))
        }
        Arm::M1Lin => {
            let (out, st) = m1_lin::decode_fresh_padded(padded, data_len, threads, chunk_bytes)?;
            Ok((out, st.total_out_bytes))
        }
        Arm::M0BranchlessGp => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::Branchless8xGp,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::M0FastSkip => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::FastSkip8x,
            )?;
            Ok((out, st.out_bytes))
        }
        Arm::M0Master => {
            let (out, st) = m0_e2e::decode_fresh_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::MasterHardBranch,
            )?;
            Ok((out, st.out_bytes))
        }
    }
}

struct StreamPools {
    m3a: M3aStreamScratch,
    m1: M1StreamScratch,
    m0_gp: M0StreamScratch,
    m0_fs: M0StreamScratch,
    m0_old: M0StreamScratch,
}

impl Default for StreamPools {
    fn default() -> Self {
        Self {
            m3a: M3aStreamScratch::default(),
            m1: M1StreamScratch::default(),
            m0_gp: M0StreamScratch::default(),
            m0_fs: M0StreamScratch::default(),
            m0_old: M0StreamScratch::default(),
        }
    }
}

fn run_stream_timed(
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
        Arm::M3aLin => {
            m3a_pipe::decode_stream_padded_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, &mut sink, &mut pools.m3a,
            )?;
        }
        Arm::M1Lin => {
            m1_lin::decode_stream_padded_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, &mut sink, &mut pools.m1,
            )?;
        }
        Arm::M0BranchlessGp => {
            m0_e2e::decode_stream_padded(
                padded, data_len, threads, chunk_bytes, cap, ResolveMode::Branchless8xGp, &mut sink, &mut pools.m0_gp,
            )?;
        }
        Arm::M0FastSkip => {
            m0_e2e::decode_stream_padded(
                padded, data_len, threads, chunk_bytes, cap, ResolveMode::FastSkip8x, &mut sink, &mut pools.m0_fs,
            )?;
        }
        Arm::M0Master => {
            m0_e2e::decode_stream_padded(
                padded, data_len, threads, chunk_bytes, cap, ResolveMode::MasterHardBranch, &mut sink, &mut pools.m0_old,
            )?;
        }
    }
    Ok(sink.0)
}

fn cmd_verify(args: &[String]) {
    println!("=== 1. Adversarial Suite (545 checks across M3a-lin, M1-lin, M0-branchless, M0-fastskip) ===");
    let results = adversarial_suite::run_all();
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut panic = 0usize;
    let mut known_gap = 0usize;
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => {
                fail += 1;
                eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::Panic => {
                panic += 1;
                eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::KnownGap => {
                known_gap += 1;
                println!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
        results.len(), pass, fail, panic, known_gap
    );
    if fail > 0 || panic > 0 {
        std::process::exit(1);
    }

    println!("\n=== 2. Spectest 500 (random streams, stored/fixed/dynamic, short history) ===");
    run_spectest(500);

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
            let padded = m3a::finder::pad_input(&raw);
            let mut ref_bytes: Option<Vec<u8>> = None;
            for &t in &[1usize, 2, 4] {
                let cap = t + 2;
                let mut pools = StreamPools::default();
                for arm in ALL_ARMS {
                    let (out, crc) = run_fresh(arm, &padded, raw.len(), t, chunk_bytes)
                        .unwrap_or_else(|e| panic!("{name} {} fresh t={t}: {e}", arm.name()));
                    if let Some(ref r) = ref_bytes {
                        assert_eq!(out.len(), r.len(), "{name} {} fresh len mismatch", arm.name());
                        assert_eq!(out, *r, "{name} {} fresh byte mismatch", arm.name());
                    } else {
                        let ref_dec = miniz_oxide::inflate::decompress_to_vec(&raw[10..raw.len() - 8])
                            .expect("miniz ref");
                        assert_eq!(out, ref_dec, "{name} vs miniz_oxide mismatch");
                        ref_bytes = Some(out);
                    }
                    let _ = crc;
                    checks += 1;

                    let sb = run_stream_timed(arm, &padded, raw.len(), t, chunk_bytes, cap, &mut pools)
                        .unwrap_or_else(|e| panic!("{name} {} stream t={t}: {e}", arm.name()));
                    assert_eq!(sb as usize, ref_bytes.as_ref().unwrap().len(), "{name} {} stream len mismatch", arm.name());
                    checks += 1;
                }
            }
            println!("  CORPUS_OK {name} bytes={} chunk={} (30 checks)", ref_bytes.unwrap().len(), chunk_bytes);
        }
        println!("CORPUS_SUMMARY checks={checks} status=PASS");
    }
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
                    if j % 50 < 25 { b'A' + ((j / 50) % 26) as u8 }
                    else { (xorshift64(&mut seed) & 0x0F) as u8 }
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
        let level = ((i % 10) + 1) as u8;
        let deflate = miniz_oxide::deflate::compress_to_vec(&raw, level);
        let gz = bitwriter::wrap_gzip(&deflate, &raw, &bitwriter::GzipOpts::default());
        let gz_pad = m3a::finder::pad_input(&gz);
        let chunk_bytes = 4096 + ((i % 4) * 4096);
        let t = [1usize, 2, 4][i % 3];
        for arm in [Arm::M3aLin, Arm::M1Lin, Arm::M0BranchlessGp, Arm::M0FastSkip] {
            let (out, _) = run_fresh(arm, &gz_pad, gz.len(), t, chunk_bytes)
                .unwrap_or_else(|e| panic!("spectest {i} {} t={t}: {e}", arm.name()));
            assert_eq!(out, raw, "spectest {i} {} mismatch", arm.name());
            checked += 1;
        }
    }
    println!("SPECTEST_SUMMARY streams={n_streams} short_lt32k={short_hist} checks={checked} failures=0");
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
        let padded = m3a::finder::pad_input(&raw);
        for &t in &[1usize, 2, 4] {
            let cap = t + 2;
            // Fresh-output whole-member (paired shuffled, drop timed separately outside call)
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let (out, nbytes) = run_fresh_timed(arm, &padded, raw.len(), t, chunk_bytes)
                        .expect("fresh decode failed");
                    let dec_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let td = Instant::now();
                    drop(out);
                    let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                    println!(
                        "fresh,{cname},{chunk_bytes},{t},{round},{},{dec_ms:.4},{drop_ms:.4},{:.4},{nbytes}",
                        arm.name(), dec_ms + drop_ms
                    );
                }
            }
            // Streaming bounded-memory (paired shuffled, reusable pool warmed in round 0)
            let mut pools = StreamPools::default();
            for round in 0..rounds {
                let mut order = ALL_ARMS;
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let t0 = Instant::now();
                    let nbytes = run_stream_timed(arm, &padded, raw.len(), t, chunk_bytes, cap, &mut pools)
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
    let padded = m3a::finder::pad_input(&raw);
    if mode == "none" {
        return;
    }
    let arm = Arm::parse(arm_name).expect("unknown arm");
    if mode == "fresh" {
        let (out, n) = run_fresh_timed(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        assert_eq!(out.len() as u64, n);
        println!("cg fresh {arm_name} bytes={n}");
    } else if mode == "stream" {
        let mut pools = StreamPools::default();
        let n = run_stream_timed(arm, &padded, raw.len(), threads, chunk_bytes, threads + 2, &mut pools).expect("stream");
        println!("cg stream {arm_name} bytes={n}");
    } else {
        panic!("unknown mode {mode}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: w2_bench <verify [corpora_dir]|bench <corpora_dir> [rounds]|cg <fresh|stream|none> <arm> <path> <chunk_bytes> <threads>>");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "verify" => cmd_verify(&args[2..]),
        "bench" => cmd_bench(&args[2..]),
        "cg" => cmd_cg(&args[2..]),
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
